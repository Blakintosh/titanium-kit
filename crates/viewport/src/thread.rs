//! The render thread: owns the device, the compositor, every renderer and swap chain.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::compose::{Compositor, HDR_FORMAT, ViewChain, WindowTarget, hdr_display, refresh_hz};
use crate::renderer::{HdrDisplay, Output};
use crate::device::{Gpu, GpuOptions};
use crate::host::{AnyRenderer, Factory, Job, Placement, Shared, Update};
use crate::renderer::Frame;

/// The longest the thread sleeps without a request (it re-checks the device then).
const IDLE: Duration = Duration::from_millis(250);

struct Device {
    gpu: Gpu,
    comp: Compositor,
}

struct Slot {
    renderer: Box<dyn AnyRenderer>,
    /// `device_created` succeeded on the current device.
    created: bool,
    view: Option<ViewChain>,
    /// The size the viewport has been asking for, and since when (resize settling).
    settling: Option<((u32, u32), Instant)>,
    next_due: Option<Instant>,
    frames_since: u32,
    since: Instant,
    /// What the renderer asked for in its last frame.
    continuous: bool,
    /// When `Renderer::poll` is due (asked for by a frame, or by the last poll).
    poll_at: Option<Instant>,
    /// The window's display as last asked (for a renderer that wants HDR), and when: asked again after
    /// [`HDR_CHECK`], so turning HDR on or off in Windows, or moving the window to another display, is followed.
    display: Option<(isize, Instant, Option<HdrDisplay>)>,
}

/// How long a display's HDR answer is kept.
const HDR_CHECK: Duration = Duration::from_secs(1);

/// What one pass of the loop works on, taken from the shared state under the lock.
struct Work {
    new: Vec<(u64, Factory)>,
    removed: Vec<u64>,
    jobs: Vec<Job>,
    loss: Option<String>,
    views: Vec<ViewWork>,
    windows: Vec<(isize, crate::host::WindowInfo)>,
}

struct ViewWork {
    id: u64,
    placement: Option<Placement>,
    updates: Vec<Update>,
    dirty: bool,
    continuous: bool,
    max_fps: f64,
    asked: Option<Instant>,
    failed: bool,
}

/// What became of one view this pass, reported back under the lock.
#[derive(Default)]
struct Outcome {
    presented: bool,
    /// The view still wants a frame (not drawn: not due, settling, no device).
    still_dirty: bool,
    cpu_ms: f32,
    size: (u32, u32),
    asked: Option<Instant>,
    error: Option<String>,
    continuous: Option<bool>,
}

pub(crate) fn run(shared: &Arc<Shared>) {
    let mut t = RenderThread {
        shared: shared.clone(),
        device: None,
        targets: HashMap::new(),
        slots: HashMap::new(),
        start: Instant::now(),
        generation: 0,
        released: false,
        idle_since: None,
    };
    t.main();
}

struct RenderThread {
    shared: Arc<Shared>,
    device: Option<Device>,
    targets: HashMap<isize, WindowTarget>,
    slots: HashMap<u64, Slot>,
    start: Instant,
    generation: u64,
    /// The device was dropped for being idle; nothing remakes it until a viewport or job needs one.
    released: bool,
    /// Since when no viewport has existed (idle release).
    idle_since: Option<Instant>,
}

impl RenderThread {
    fn main(&mut self) {
        self.ensure_device();
        let mut wake_at: Option<Instant> = None;
        while let Some(work) = self.wait(wake_at) {
            wake_at = self.pass(work);
        }
        self.teardown();
    }

    /// Sleeps until there's something to do (or `wake_at`), then takes it. `None` = quit.
    fn wait(&self, wake_at: Option<Instant>) -> Option<Work> {
        let mut s = self.shared.lock();
        let mut seen = s.serial;
        let mut first = true;
        loop {
            if s.quit {
                return None;
            }
            let now = Instant::now();
            let busy = first && wake_at.is_some_and(|w| w <= now)
                || !s.new.is_empty()
                || !s.removed.is_empty()
                || !s.jobs.is_empty()
                || s.simulate_loss.is_some()
                || s.views.iter().any(|(id, v)| {
                    let slot = self.slots.get(id);
                    let continuous = v.continuous || slot.is_some_and(|sl| sl.continuous);
                    v.placement.is_some() && (v.dirty || continuous) && v.stats.error.is_none()
                });
            if busy || (!first && s.serial != seen) {
                break;
            }
            first = false;
            seen = s.serial;
            let timeout = wake_at.map_or(IDLE, |w| w.saturating_duration_since(now).min(IDLE));
            if timeout.is_zero() {
                break;
            }
            s = self
                .shared
                .wake
                .wait_timeout(s, timeout)
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
        let host_fps = self.shared.options.max_fps;
        let views = s
            .views
            .iter_mut()
            .map(|(id, v)| {
                let dirty = std::mem::take(&mut v.dirty);
                ViewWork {
                    id: *id,
                    placement: v.placement,
                    updates: std::mem::take(&mut v.updates),
                    dirty,
                    continuous: v.continuous,
                    max_fps: v.max_fps.unwrap_or(host_fps),
                    asked: v.asked.take(),
                    failed: v.stats.error.is_some(),
                }
            })
            .collect();
        Some(Work {
            new: std::mem::take(&mut s.new),
            removed: std::mem::take(&mut s.removed),
            jobs: std::mem::take(&mut s.jobs),
            loss: s.simulate_loss.take(),
            views,
            windows: s.windows.iter().map(|(h, w)| (*h, *w)).collect(),
        })
    }

    /// One pass: renderers made and dropped, updates applied, views placed and drawn. Returns when to wake next.
    fn pass(&mut self, work: Work) -> Option<Instant> {
        for id in &work.removed {
            self.drop_slot(*id);
        }
        for (id, factory) in work.new {
            let renderer = factory();
            self.slots.insert(
                id,
                Slot {
                    renderer,
                    created: false,
                    view: None,
                    settling: None,
                    next_due: None,
                    frames_since: 0,
                    since: Instant::now(),
                    continuous: false,
                    poll_at: None,
                    display: None,
                },
            );
        }
        if let Some(reason) = work.loss {
            self.recover(&reason);
        }
        if self.device.is_none() && (!self.released || !self.slots.is_empty() || !work.jobs.is_empty()) {
            self.ensure_device();
        }

        let mut outcomes: Vec<(u64, Outcome)> = Vec::new();
        let mut commit = false;
        let mut wake_at: Option<Instant> = None;
        let mut lost: Option<String> = None;

        // Updates first: a job or a frame may depend on them.
        let mut views = work.views;
        for v in &mut views {
            let Some(slot) = self.slots.get_mut(&v.id) else {
                continue;
            };
            for u in v.updates.drain(..) {
                u(slot.renderer.any());
            }
        }
        if let Some(dev) = &self.device {
            for job in work.jobs {
                job(&dev.gpu);
            }
        }

        // Targets for the windows that show something; backstops follow each window's size and base colour.
        if let Some(dev) = &self.device {
            let wanted: Vec<isize> = views
                .iter()
                .filter_map(|v| v.placement.map(|p| p.hwnd))
                .collect();
            self.targets
                .retain(|h, _| wanted.contains(h) || work.windows.iter().any(|(w, _)| w == h));
            for (hwnd, info) in &work.windows {
                if !wanted.contains(hwnd) {
                    continue;
                }
                if !self.targets.contains_key(hwnd) {
                    match WindowTarget::new(&dev.gpu, &dev.comp, *hwnd) {
                        Ok(t) => {
                            self.targets.insert(*hwnd, t);
                        }
                        Err(e) => {
                            if dev.gpu.removed_reason().is_some() {
                                lost = Some(format!("{e:#}"));
                            }
                            continue;
                        }
                    }
                }
                if let Some(t) = self.targets.get_mut(hwnd) {
                    match t.backstop(&dev.gpu, info.base, info.size) {
                        Ok(changed) => commit |= changed,
                        Err(e) => {
                            if dev.gpu.is_loss(&e) {
                                lost = Some(e.message());
                            }
                        }
                    }
                }
            }
        }

        let now = Instant::now();
        if let Some(dev) = &self.device {
            run_polls(&mut self.slots, &dev.gpu, now, &mut wake_at);
        }
        for v in &views {
            let mut out = Outcome {
                asked: v.asked,
                ..Outcome::default()
            };
            match self.view_pass(v, now, &mut commit, &mut wake_at, &mut out) {
                Ok(()) => {}
                Err(e) => {
                    let gpu_lost = self
                        .device
                        .as_ref()
                        .is_some_and(|d| d.gpu.removed_reason().is_some());
                    if gpu_lost {
                        lost = Some(format!("{e:#}"));
                        out.still_dirty = true;
                    } else {
                        out.error = Some(format!("{e:#}"));
                    }
                }
            }
            outcomes.push((v.id, out));
        }

        if commit && let Some(dev) = &self.device {
            // After Present, so a moved or resized viewport shows its new frame in its new place together.
            if let Err(e) = dev.comp.commit()
                && dev.gpu.is_loss(&e)
            {
                lost = Some(e.message());
            }
        }

        self.report(outcomes);
        if let Some(reason) = lost {
            self.recover(&reason);
            return Some(Instant::now());
        }
        self.idle_check(wake_at)
    }

    /// Idle release: drops the device once no viewport has existed for `device_idle`. Returns when to wake next.
    fn idle_check(&mut self, wake_at: Option<Instant>) -> Option<Instant> {
        let Some(idle) = self.shared.options.device_idle else {
            return wake_at;
        };
        if !self.slots.is_empty() || self.device.is_none() {
            self.idle_since = None;
            return wake_at;
        }
        let now = Instant::now();
        let since = *self.idle_since.get_or_insert(now);
        let due = since + idle;
        if now < due {
            return Some(wake_at.map_or(due, |w| w.min(due)));
        }
        self.targets.clear();
        self.device = None;
        self.released = true;
        self.idle_since = None;
        self.shared.with(|s| {
            s.status.device_live = false;
            s.status.idle_releases += 1;
        });
        wake_at
    }

    /// Places and maybe draws one view.
    fn view_pass(
        &mut self,
        v: &ViewWork,
        now: Instant,
        commit: &mut bool,
        wake_at: &mut Option<Instant>,
        out: &mut Outcome,
    ) -> Result<()> {
        let settle = self.shared.options.resize_settle;
        let Some(dev) = &self.device else {
            out.still_dirty = v.dirty;
            return Ok(());
        };
        let Some(slot) = self.slots.get_mut(&v.id) else {
            return Ok(());
        };
        if !slot.created && !v.failed {
            slot.renderer.renderer().device_created(&dev.gpu)?;
            slot.created = true;
        }
        let Some(p) = v.placement else {
            // Parked: off the window, and nothing drawn.
            if let Some(view) = &mut slot.view
                && let Some(hwnd) = view.attached.take()
            {
                if let Some(t) = self.targets.get(&hwnd) {
                    t.detach(&view.visual);
                }
                view.shown = None;
                *commit = true;
            }
            out.still_dirty = v.dirty;
            return Ok(());
        };
        let wanted = (p.rect.w.max(1), p.rect.h.max(1));
        // HDR buffers only for a renderer that asks, on a display that has HDR on.
        let hdr = if slot.renderer.renderer().output() == Output::Hdr {
            let fresh = slot
                .display
                .is_some_and(|(hwnd, at, _)| hwnd == p.hwnd && now.duration_since(at) < HDR_CHECK);
            if !fresh {
                slot.display = Some((p.hwnd, now, hdr_display(&dev.gpu, p.hwnd)));
            }
            slot.display.and_then(|(_, _, d)| d)
        } else {
            None
        };
        // The other kind of buffers: the view is made again (its visual with it).
        if let Some(view) = &mut slot.view
            && (view.chain.format == HDR_FORMAT) != hdr.is_some()
        {
            if let Some(hwnd) = view.attached.take()
                && let Some(t) = self.targets.get(&hwnd)
            {
                t.detach(&view.visual);
            }
            slot.view = None;
            *commit = true;
        }
        if slot.view.is_none() {
            slot.view = Some(ViewChain::new(&dev.gpu, &dev.comp, wanted, hdr.is_some())?);
            slot.settling = None;
        }
        let Some(view) = slot.view.as_mut() else {
            return Ok(());
        };
        if view.attached != Some(p.hwnd) {
            if let Some(old) = view.attached.take()
                && let Some(t) = self.targets.get(&old)
            {
                t.detach(&view.visual);
            }
            if let Some(t) = self.targets.get(&p.hwnd) {
                t.attach(&view.visual)?;
                view.attached = Some(p.hwnd);
                view.shown = None;
                *commit = true;
            }
        }

        // A new size: stretch the last frame until the size has held for `settle`, then resize and draw.
        let resize_now = wanted != view.chain.size
            && settled(
                &mut slot.settling,
                wanted,
                !view.drawn || settle.is_zero(),
                settle,
                now,
                wake_at,
            );
        if resize_now {
            view.chain.resize(&dev.gpu, wanted)?;
            view.drawn = false;
            slot.settling = None;
        }
        *commit |= view.show(p)?;

        let continuous = v.continuous || slot.continuous;
        let settling = wanted != view.chain.size;
        let wants = (v.dirty || continuous || !view.drawn) && !v.failed && !settling;
        if !wants {
            out.still_dirty = v.dirty && !v.failed;
            out.size = view.chain.size;
            return Ok(());
        }
        // Frame-rate cap.
        if v.max_fps > 0.0
            && let Some(due) = slot.next_due
            && due > now
        {
            out.still_dirty = v.dirty || !view.drawn;
            *wake_at = Some(wake_at.map_or(due, |w| w.min(due)));
            out.size = view.chain.size;
            return Ok(());
        }

        view.chain.wait();
        let (Some(rtv), Some(back)) = (view.chain.rtv.clone(), view.chain.back.clone()) else {
            return Ok(());
        };
        let t0 = Instant::now();
        let mut frame = Frame::new(
            &rtv,
            &back,
            view.chain.format,
            view.chain.size,
            p.scale,
            self.start.elapsed(),
        );
        frame.hdr = hdr;
        slot.renderer.renderer().render(&dev.gpu, &mut frame)?;
        out.cpu_ms = t0.elapsed().as_secs_f32() * 1000.0;
        let (asked_continuous, redraw) = frame.requests();
        if let Some(c) = asked_continuous {
            slot.continuous = c;
            out.continuous = Some(c);
        }
        out.still_dirty = redraw;
        if let Some(d) = frame.poll {
            let at = Instant::now() + d;
            slot.poll_at = Some(at);
            *wake_at = Some(wake_at.map_or(at, |w| w.min(at)));
        }
        if let Err(e) = view.chain.present() {
            if dev.gpu.is_loss(&e) {
                return Err(e.into());
            }
            return Err(anyhow::anyhow!("Present failed: {}", e.message()));
        }
        view.drawn = true;
        out.presented = true;
        out.size = view.chain.size;
        if v.max_fps > 0.0 {
            slot.next_due = Some(next_due(slot.next_due, Instant::now(), v.max_fps));
        }
        slot.frames_since += 1;
        Ok(())
    }

    /// Writes the pass's outcomes into the shared stats.
    fn report(&mut self, outcomes: Vec<(u64, Outcome)>) {
        let mut s = self.shared.lock();
        for (id, out) in outcomes {
            let Some(v) = s.views.get_mut(&id) else {
                continue;
            };
            if out.still_dirty {
                v.dirty = true;
                if v.asked.is_none() {
                    v.asked = out.asked;
                }
            }
            if let Some(e) = out.error {
                v.stats.error = Some(e);
            }
            if let Some(c) = out.continuous
                && let Some(slot) = self.slots.get_mut(&id)
            {
                slot.continuous = c;
            }
            v.stats.size = out.size;
            if out.presented {
                v.stats.frames += 1;
                v.stats.cpu_ms = out.cpu_ms;
                if let Some(at) = out.asked {
                    v.stats.latency_ms =
                        Instant::now().saturating_duration_since(at).as_secs_f32() * 1000.0;
                }
            }
            if let Some(slot) = self.slots.get_mut(&id) {
                let elapsed = slot.since.elapsed().as_secs_f32();
                if elapsed >= 0.5 {
                    v.stats.fps = slot.frames_since as f32 / elapsed;
                    slot.frames_since = 0;
                    slot.since = Instant::now();
                }
            }
        }
    }

    fn drop_slot(&mut self, id: u64) {
        if let Some(mut slot) = self.slots.remove(&id) {
            if let Some(view) = slot.view.take()
                && let Some(hwnd) = view.attached
                && let Some(t) = self.targets.get(&hwnd)
            {
                t.detach(&view.visual);
                if let Some(dev) = &self.device {
                    dev.comp.commit().ok();
                }
            }
            if slot.created {
                slot.renderer.renderer().device_destroyed();
            }
        }
    }

    /// Makes the device and compositor (retrying a few times, as GPUI does after a loss).
    fn ensure_device(&mut self) {
        if self.device.is_some() {
            return;
        }
        let options = GpuOptions {
            allow_warp_fallback: self.shared.options.allow_warp,
            force_warp: self.shared.options.force_warp,
            ..GpuOptions::default()
        };
        self.released = false;
        let mut last = String::new();
        for attempt in 0..5u64 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(100 + attempt * 10));
            }
            match Gpu::create(options).and_then(|gpu| Ok((Compositor::new(&gpu)?, gpu))) {
                Ok((comp, gpu)) => {
                    self.generation += 1;
                    gpu.set_generation(self.generation);
                    let (adapter, warp, info) = (gpu.adapter_name().to_owned(), gpu.is_warp(), gpu.adapter_info().clone());
                    self.device = Some(Device { gpu, comp });
                    let generation = self.generation;
                    self.shared.with(|s| {
                        s.status.adapter = adapter;
                        s.status.adapter_info = info;
                        s.status.warp = warp;
                        s.status.refresh_hz = refresh_hz();
                        s.status.device_generation = generation;
                        s.status.device_live = true;
                        s.status.recovering = None;
                        s.status.error = None;
                        for v in s.views.values_mut() {
                            v.dirty = true;
                        }
                    });
                    return;
                }
                Err(e) => last = format!("{e:#}"),
            }
        }
        self.shared.with(|s| s.status.error = Some(last));
    }

    /// Device loss: every renderer's device objects, every swap chain and target, then the device itself, go; a new
    /// device is made and every renderer gets `device_created` again (on its next frame).
    fn recover(&mut self, reason: &str) {
        self.shared.with(|s| {
            s.status.recovering = Some(format!("recovering: {reason}"));
            s.status.losses += 1;
        });
        for slot in self.slots.values_mut() {
            slot.view = None;
            slot.settling = None;
            if slot.created {
                slot.renderer.renderer().device_destroyed();
                slot.created = false;
            }
        }
        self.targets.clear();
        self.device = None;
        self.ensure_device();
    }

    fn teardown(&mut self) {
        let ids: Vec<u64> = self.slots.keys().copied().collect();
        for id in ids {
            self.drop_slot(id);
        }
        self.targets.clear();
        self.device = None;
    }
}

/// When the next frame may be drawn, after one finished at `after` under a cap of `fps`: one budget on from the last
/// due time while drawing keeps up (a steady cadence, not drift), else one budget on from now.
fn next_due(previous: Option<Instant>, after: Instant, fps: f64) -> Instant {
    let budget = Duration::from_secs_f64(1.0 / fps);
    match previous {
        Some(d) if after.saturating_duration_since(d) < budget => d + budget,
        _ => after + budget,
    }
}

/// Calls `Renderer::poll` for every slot whose poll is due, and keeps `wake_at` at the earliest poll still to come.
fn run_polls(slots: &mut HashMap<u64, Slot>, gpu: &Gpu, now: Instant, wake_at: &mut Option<Instant>) {
    for slot in slots.values_mut() {
        let Some(at) = slot.poll_at else { continue };
        if !slot.created {
            slot.poll_at = None;
            continue;
        }
        if at <= now {
            slot.poll_at = slot.renderer.renderer().poll(gpu).map(|d| now + d);
        }
        if let Some(at) = slot.poll_at {
            *wake_at = Some(wake_at.map_or(at, |w| w.min(at)));
        }
    }
}

/// Whether a view asking for `wanted` should be resized now: at once when `immediate`, else once the same size has
/// been asked for `settle` (until then `wake_at` holds when that will be).
fn settled(
    settling: &mut Option<((u32, u32), Instant)>,
    wanted: (u32, u32),
    immediate: bool,
    settle: Duration,
    now: Instant,
    wake_at: &mut Option<Instant>,
) -> bool {
    if immediate {
        return true;
    }
    let since = match *settling {
        Some((size, at)) if size == wanted => at,
        _ => {
            *settling = Some((wanted, now));
            now
        }
    };
    let due = since + settle;
    if now >= due {
        return true;
    }
    *wake_at = Some(wake_at.map_or(due, |w| w.min(due)));
    false
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;
    use crate::device::GpuOptions;
    use crate::host::HostOptions;
    use crate::renderer::Renderer;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn ap_rnd_04_a_cap_of_120_fps_spaces_frames_by_one_budget() {
        let t0 = Instant::now();
        let budget = Duration::from_secs_f64(1.0 / 120.0);
        // The first frame: the next is due one budget after it.
        assert_eq!(next_due(None, t0, 120.0), t0 + budget);
        // Drawing keeps up: a steady cadence from the last due time.
        let due = t0 + budget;
        assert_eq!(next_due(Some(due), due + Duration::from_millis(1), 120.0), due + budget);
        // Drawing fell behind by more than a budget: restart from now, never a burst to catch up.
        let late = due + Duration::from_millis(50);
        assert_eq!(next_due(Some(due), late, 120.0), late + budget);
        // 60 fps spaces them twice as far.
        assert_eq!(next_due(None, t0, 60.0), t0 + Duration::from_secs_f64(1.0 / 60.0));
    }

    #[test]
    fn ap_rnd_04_a_resize_waits_until_the_size_has_held_for_the_settle_time() {
        let t0 = Instant::now();
        let settle = HostOptions::default().resize_settle;
        assert_eq!(settle, Duration::from_millis(100));
        let (mut settling, mut wake) = (None, None);
        // First sight of a size: not yet, and the thread is told when to look again.
        assert!(!settled(&mut settling, (800, 600), false, settle, t0, &mut wake));
        assert_eq!(wake, Some(at(t0, 100)));
        // Still the same size 60 ms on: still waiting, the clock not restarted.
        assert!(!settled(&mut settling, (800, 600), false, settle, at(t0, 60), &mut wake));
        // The size changes again (a drag): the 100 ms start over from the new size.
        assert!(!settled(&mut settling, (810, 600), false, settle, at(t0, 90), &mut wake));
        assert!(!settled(&mut settling, (810, 600), false, settle, at(t0, 180), &mut wake));
        assert!(settled(&mut settling, (810, 600), false, settle, at(t0, 190), &mut wake));
        // The first frame, and a zero settle time, resize at once.
        let mut none = None;
        assert!(settled(&mut none, (1, 1), true, settle, t0, &mut wake));
        assert!(settled(&mut none, (1, 1), false, Duration::ZERO, t0, &mut wake));
    }

    struct Polled {
        calls: Rc<Cell<u32>>,
        again: Option<Duration>,
    }

    impl Renderer for Polled {
        fn device_created(&mut self, _: &Gpu) -> anyhow::Result<()> {
            Ok(())
        }
        fn device_destroyed(&mut self) {}
        fn render(&mut self, _: &Gpu, _: &mut crate::renderer::Frame<'_>) -> anyhow::Result<()> {
            Ok(())
        }
        fn poll(&mut self, _: &Gpu) -> Option<Duration> {
            self.calls.set(self.calls.get() + 1);
            self.again
        }
    }

    impl AnyRenderer for Polled {
        fn renderer(&mut self) -> &mut dyn Renderer {
            self
        }
        fn any(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    fn slot(renderer: Polled, poll_at: Option<Instant>) -> Slot {
        Slot {
            renderer: Box::new(renderer),
            created: true,
            view: None,
            settling: None,
            next_due: None,
            frames_since: 0,
            since: Instant::now(),
            continuous: false,
            poll_at,
            display: None,
        }
    }

    #[test]
    fn ap_prev_47_a_late_gpu_time_is_polled_again_until_it_lands() {
        let gpu = Gpu::create(GpuOptions { allow_warp_fallback: true, ..GpuOptions::default() }).expect("a device");
        let calls = Rc::new(Cell::new(0));
        let t0 = Instant::now();
        let mut slots = HashMap::new();
        slots.insert(1, slot(Polled { calls: calls.clone(), again: Some(Duration::from_millis(30)) }, Some(at(t0, 30))));
        // Not due at 10 ms: not called, but the thread is woken for 30 ms.
        let mut wake = None;
        run_polls(&mut slots, &gpu, at(t0, 10), &mut wake);
        assert_eq!((calls.get(), wake), (0, Some(at(t0, 30))));
        // Due: called, and asked again 30 ms on (a result still pending).
        let mut wake = None;
        run_polls(&mut slots, &gpu, at(t0, 31), &mut wake);
        assert_eq!((calls.get(), wake), (1, Some(at(t0, 61))));
        // Nothing pending any more: no further polls and no wake-up.
        if let Some(s) = slots.get_mut(&1) {
            s.renderer = Box::new(Polled { calls: calls.clone(), again: None });
        }
        let mut wake = None;
        run_polls(&mut slots, &gpu, at(t0, 62), &mut wake);
        assert_eq!((calls.get(), wake), (2, None));
        run_polls(&mut slots, &gpu, at(t0, 500), &mut wake);
        assert_eq!(calls.get(), 2);
    }
}
