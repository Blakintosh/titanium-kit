//! The UI side: the host global, viewport handles, and the state shared with the render thread.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use gpui_kit::{App, Global, MouseButton, Pixels, Point};

use crate::device::Gpu;
use crate::renderer::Renderer;

/// How a host runs.
#[derive(Clone, Debug)]
pub struct HostOptions {
    /// Frames per second at most, for continuous frames and requested ones alike (a drag asks for one per move).
    /// 0 = as fast as the compositor takes them (one per vsync).
    pub max_fps: f64,
    /// While a viewport's size keeps changing, its last frame is stretched over the new size and the swap chain is
    /// resized (and the frame drawn at the new size) once the size has held this long. Zero resizes at once.
    pub resize_settle: Duration,
    /// Draw with WARP when no hardware adapter works.
    pub allow_warp: bool,
    /// Draw with WARP whatever hardware there is (to see a machine without a D3D11 adapter).
    pub force_warp: bool,
    /// The render thread's name.
    pub thread_name: String,
    /// Opt-in idle release: once no viewport has existed for this long, the render thread drops the device and
    /// everything built on it (compositor, targets, the [`Gpu::shared`] caches); the next viewport (or job) makes a
    /// new one. `None` keeps the device until the host shuts down.
    pub device_idle: Option<Duration>,
}

impl Default for HostOptions {
    fn default() -> Self {
        HostOptions {
            max_fps: 0.0,
            resize_settle: Duration::from_millis(100),
            allow_warp: true,
            force_warp: false,
            thread_name: "viewport-render".into(),
            device_idle: None,
        }
    }
}

/// Where a viewport is, in physical pixels of its window's client area.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub hwnd: isize,
    /// The whole viewport.
    pub rect: Rect,
    /// The part that shows (the hole, clipped by GPUI's content mask), in the same space.
    pub clip: Rect,
    pub scale: f32,
}

/// What the render thread reports for one viewport.
#[derive(Clone, Debug, Default)]
pub struct ViewStats {
    /// Frames presented.
    pub frames: u64,
    /// Over the last half second.
    pub fps: f32,
    /// CPU time of the renderer's last `render`, ms.
    pub cpu_ms: f32,
    /// From the oldest request a frame answered (an update, a move) to its Present, ms.
    pub latency_ms: f32,
    /// The swap chain's size, physical pixels.
    pub size: (u32, u32),
    /// Shown (placed in the last UI frame) or parked.
    pub visible: bool,
    /// Why the viewport stopped drawing (its renderer failed), until the next update.
    pub error: Option<String>,
}

/// The host as a whole.
#[derive(Clone, Debug, Default)]
pub struct HostStatus {
    pub adapter: String,
    /// The adapter's vendor, memory and driver version (default until the first device exists).
    pub adapter_info: crate::device::AdapterInfo,
    pub warp: bool,
    /// The compositor's refresh rate.
    pub refresh_hz: f32,
    /// Devices made so far (1 after start; each recovery from a loss adds one).
    pub device_generation: u64,
    /// "recovering: <reason>" while a lost device is being replaced.
    pub recovering: Option<String>,
    /// Device losses recovered from.
    pub losses: u64,
    /// A device exists right now (false after an idle release, until the next viewport).
    pub device_live: bool,
    /// Devices dropped for being idle ([`HostOptions::device_idle`]).
    pub idle_releases: u64,
    /// Why there's no device at all (no adapter, every attempt failed).
    pub error: Option<String>,
}

pub(crate) type Update = Box<dyn FnOnce(&mut dyn Any) + Send>;
pub(crate) type Factory = Box<dyn FnOnce() -> Box<dyn AnyRenderer> + Send>;
pub(crate) type Job = Box<dyn FnOnce(&Gpu) + Send>;

/// A renderer behind `dyn`, reachable as `Any` for typed updates.
pub(crate) trait AnyRenderer {
    fn renderer(&mut self) -> &mut dyn Renderer;
    fn any(&mut self) -> &mut dyn Any;
}

struct Typed<R: Renderer>(R);

impl<R: Renderer> AnyRenderer for Typed<R> {
    fn renderer(&mut self) -> &mut dyn Renderer {
        &mut self.0
    }
    fn any(&mut self) -> &mut dyn Any {
        &mut self.0
    }
}

pub(crate) struct ViewState {
    pub placement: Option<Placement>,
    pub continuous: bool,
    pub max_fps: Option<f64>,
    pub dirty: bool,
    pub asked: Option<Instant>,
    pub updates: Vec<Update>,
    pub stats: ViewStats,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WindowInfo {
    /// The base colour, linear-ish sRGB 0..1 (what GPUI paints around the holes).
    pub base: [f32; 4],
    /// Client size, physical pixels.
    pub size: (u32, u32),
}

#[derive(Default)]
pub(crate) struct State {
    pub views: HashMap<u64, ViewState>,
    pub windows: HashMap<isize, WindowInfo>,
    pub new: Vec<(u64, Factory)>,
    pub removed: Vec<u64>,
    pub jobs: Vec<Job>,
    pub next_id: u64,
    pub quit: bool,
    pub simulate_loss: Option<String>,
    pub status: HostStatus,
    /// Bumped by every change; the render thread sleeps until it moves (or a continuous frame is due).
    pub serial: u64,
}

pub(crate) struct Shared {
    pub state: Mutex<State>,
    pub wake: Condvar,
    pub options: HostOptions,
    /// Windows whose frame listener is installed (UI side).
    pub listening: Mutex<HashSet<gpui_kit::WindowId>>,
}

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `f` on the state and wakes the render thread.
    pub fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let out = {
            let mut s = self.lock();
            let out = f(&mut s);
            s.serial += 1;
            out
        };
        self.wake.notify_all();
        out
    }
}

/// The render thread and everything it draws: one per app (a GPUI global, [`ViewportHost::set_global`]). Cheap to
/// clone.
#[derive(Clone)]
pub struct ViewportHost {
    pub(crate) shared: Arc<Shared>,
}

impl Global for ViewportHost {}

impl ViewportHost {
    /// Starts the render thread. It makes its device at once; [`ViewportHost::status`] says which adapter, or why
    /// there is none.
    pub fn start(options: HostOptions) -> ViewportHost {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            options: options.clone(),
            listening: Mutex::new(HashSet::new()),
        });
        let thread_shared = shared.clone();
        let spawned = std::thread::Builder::new()
            .name(options.thread_name.clone())
            .spawn(move || crate::thread::run(&thread_shared));
        if let Err(e) = spawned {
            shared.with(|s| s.status.error = Some(format!("the render thread didn't start: {e}")));
        }
        ViewportHost { shared }
    }

    /// Makes this host the app's (what [`ViewportHost::global`] returns).
    pub fn set_global(&self, cx: &mut App) {
        cx.set_global(self.clone());
    }

    pub fn global(cx: &App) -> Option<ViewportHost> {
        cx.try_global::<ViewportHost>().cloned()
    }

    /// Adds a viewport whose renderer `factory` makes (on the render thread). The viewport lives while any clone of
    /// the returned handle does. It draws once an element shows it ([`crate::viewport`]).
    pub fn add<R: Renderer>(
        &self,
        factory: impl FnOnce() -> R + Send + 'static,
    ) -> ViewportHandle<R> {
        let id = self.shared.with(|s| {
            s.next_id += 1;
            let id = s.next_id;
            s.views.insert(
                id,
                ViewState {
                    placement: None,
                    continuous: false,
                    max_fps: None,
                    dirty: true,
                    asked: None,
                    updates: Vec::new(),
                    stats: ViewStats::default(),
                },
            );
            let make: Factory =
                Box::new(move || Box::new(Typed(factory())) as Box<dyn AnyRenderer>);
            s.new.push((id, make));
            id
        });
        ViewportHandle {
            inner: Arc::new(HandleInner {
                shared: self.shared.clone(),
                id,
                drag: Mutex::new(None),
            }),
            _renderer: PhantomData,
        }
    }

    pub fn status(&self) -> HostStatus {
        self.shared.lock().status.clone()
    }

    /// Runs `job` on the render thread with the current device, before the next frames: offscreen renders for
    /// thumbnails, uploads shared by every viewport. Dropped when there is no device.
    pub fn run_on_device(&self, job: impl FnOnce(&Gpu) + Send + 'static) {
        self.shared.with(|s| s.jobs.push(Box::new(job)));
    }

    /// Takes the recovery path as if the device were lost (verification of device-loss handling).
    pub fn simulate_device_loss(&self, reason: &str) {
        let reason = reason.to_owned();
        self.shared.with(|s| s.simulate_loss = Some(reason));
    }

    /// Stops the render thread (destroying every renderer's device objects). The host draws nothing after this.
    pub fn shutdown(&self) {
        self.shared.with(|s| s.quit = true);
    }

    /// The UI's frame for one window (from the hole backdrop): the viewports shown in it, the window's size and
    /// base colour. Viewports of that window not in `shown` are parked.
    pub(crate) fn window_frame(&self, hwnd: isize, shown: &[u64], info: WindowInfo) {
        self.shared.with(|s| {
            if s.windows.get(&hwnd) != Some(&info) {
                s.windows.insert(hwnd, info);
            }
            for (id, v) in s.views.iter_mut() {
                if v.placement.is_some_and(|p| p.hwnd == hwnd) && !shown.contains(id) {
                    v.placement = None;
                    v.stats.visible = false;
                }
            }
        });
    }

    /// The window closed: its target goes.
    pub(crate) fn window_closed(&self, hwnd: isize) {
        self.shared.with(|s| {
            s.windows.remove(&hwnd);
            for v in s.views.values_mut() {
                if v.placement.is_some_and(|p| p.hwnd == hwnd) {
                    v.placement = None;
                    v.stats.visible = false;
                }
            }
        });
    }
}

pub(crate) struct HandleInner {
    pub shared: Arc<Shared>,
    pub id: u64,
    /// The drag in progress over this viewport (UI thread).
    pub drag: Mutex<Option<(MouseButton, Point<Pixels>)>>,
}

impl HandleInner {
    pub fn place(&self, placement: Placement) {
        let id = self.id;
        let changed = {
            let s = self.shared.lock();
            s.views
                .get(&id)
                .is_some_and(|v| v.placement != Some(placement))
        };
        if changed {
            self.shared.with(|s| {
                if let Some(v) = s.views.get_mut(&id) {
                    v.placement = Some(placement);
                    v.stats.visible = true;
                    v.dirty = true;
                    v.asked.get_or_insert_with(Instant::now);
                }
            });
        }
    }
}

impl Drop for HandleInner {
    fn drop(&mut self) {
        let id = self.id;
        self.shared.with(|s| {
            s.views.remove(&id);
            s.removed.push(id);
        });
    }
}

/// One viewport. Clone it freely (it is `Send`); the viewport goes when the last clone does.
pub struct ViewportHandle<R> {
    pub(crate) inner: Arc<HandleInner>,
    _renderer: PhantomData<fn() -> R>,
}

impl<R> Clone for ViewportHandle<R> {
    fn clone(&self) -> Self {
        ViewportHandle {
            inner: self.inner.clone(),
            _renderer: PhantomData,
        }
    }
}

impl<R: Renderer> ViewportHandle<R> {
    pub fn id(&self) -> u64 {
        self.inner.id
    }

    /// Changes the renderer on the render thread, then draws a frame. Updates run in order, before the next frame.
    /// Clears a failed viewport's error, so it tries again.
    pub fn update(&self, f: impl FnOnce(&mut R) + Send + 'static) {
        let id = self.inner.id;
        let update: Update = Box::new(move |any: &mut dyn Any| {
            if let Some(r) = any.downcast_mut::<R>() {
                f(r);
            }
        });
        self.inner.shared.with(|s| {
            if let Some(v) = s.views.get_mut(&id) {
                v.updates.push(update);
                v.dirty = true;
                v.stats.error = None;
                v.asked.get_or_insert_with(Instant::now);
            }
        });
    }

    /// Draws one more frame (from any thread: a worker that finished loading something the frame shows).
    pub fn request_redraw(&self) {
        let id = self.inner.id;
        self.inner.shared.with(|s| {
            if let Some(v) = s.views.get_mut(&id) {
                v.dirty = true;
                v.asked.get_or_insert_with(Instant::now);
            }
        });
    }

    /// [`ViewportHandle::request_redraw`] as a function that doesn't keep the viewport alive: a renderer can hold it
    /// (to draw again when a load it started finishes) without a cycle. A no-op once the viewport is gone.
    pub fn redraw_waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let weak = Arc::downgrade(&self.inner);
        Arc::new(move || {
            if let Some(inner) = weak.upgrade() {
                let id = inner.id;
                inner.shared.with(|s| {
                    if let Some(v) = s.views.get_mut(&id) {
                        v.dirty = true;
                        v.asked.get_or_insert_with(Instant::now);
                    }
                });
            }
        })
    }

    /// Draws every frame (true) or only when asked (false). A renderer can also set this per frame.
    pub fn set_continuous(&self, on: bool) {
        let id = self.inner.id;
        self.inner.shared.with(|s| {
            if let Some(v) = s.views.get_mut(&id) {
                v.continuous = on;
            }
        });
    }

    /// This viewport's frame-rate cap (`None` = the host's).
    pub fn set_max_fps(&self, fps: Option<f64>) {
        let id = self.inner.id;
        self.inner.shared.with(|s| {
            if let Some(v) = s.views.get_mut(&id) {
                v.max_fps = fps;
            }
        });
    }

    pub fn stats(&self) -> ViewStats {
        self.inner
            .shared
            .lock()
            .views
            .get(&self.inner.id)
            .map(|v| v.stats.clone())
            .unwrap_or_default()
    }

    /// The host this viewport belongs to.
    pub fn host(&self) -> ViewportHost {
        ViewportHost {
            shared: self.inner.shared.clone(),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    struct Idle;

    impl Renderer for Idle {
        fn device_created(&mut self, _: &Gpu) -> anyhow::Result<()> {
            Ok(())
        }
        fn device_destroyed(&mut self) {}
        fn render(&mut self, _: &Gpu, _: &mut crate::renderer::Frame<'_>) -> anyhow::Result<()> {
            Ok(())
        }
    }

    /// A host with no render thread: the shared state is all there is to look at.
    fn bare() -> ViewportHost {
        ViewportHost {
            shared: Arc::new(Shared {
                state: Mutex::new(State::default()),
                wake: Condvar::new(),
                options: HostOptions::default(),
                listening: Mutex::new(HashSet::new()),
            }),
        }
    }

    #[test]
    fn ap_rnd_04_requests_for_a_frame_coalesce_into_one() {
        let host = bare();
        let view = host.add(|| Idle);
        host.shared.with(|s| {
            let v = s.views.get_mut(&view.id()).unwrap();
            v.dirty = false;
            v.asked = None;
        });
        let before = host.shared.lock().serial;
        view.request_redraw();
        let first = host.shared.lock().views[&view.id()].asked;
        view.request_redraw();
        view.redraw_waker()();
        view.update(|_: &mut Idle| {});
        view.update(|_: &mut Idle| {});
        let s = host.shared.lock();
        let v = &s.views[&view.id()];
        // Five requests, one pending frame, and its latency counts from the first request.
        assert!(v.dirty);
        assert!(first.is_some());
        assert_eq!(v.asked, first);
        assert_eq!(v.updates.len(), 2, "updates are kept in order, not folded");
        assert!(s.serial >= before + 5);
    }

    #[test]
    fn ap_rnd_04_the_host_cap_is_off_by_default_and_a_view_can_have_its_own() {
        let host = bare();
        assert_eq!(host.shared.options.max_fps, 0.0);
        let view = host.add(|| Idle);
        assert_eq!(host.shared.lock().views[&view.id()].max_fps, None);
        view.set_max_fps(Some(120.0));
        assert_eq!(host.shared.lock().views[&view.id()].max_fps, Some(120.0));
    }

    #[test]
    fn ap_rnd_03_an_update_clears_a_failed_viewports_error() {
        let host = bare();
        let view = host.add(|| Idle);
        host.shared.with(|s| s.views.get_mut(&view.id()).unwrap().stats.error = Some("boom".into()));
        assert_eq!(view.stats().error.as_deref(), Some("boom"));
        view.update(|_: &mut Idle| {});
        assert_eq!(view.stats().error, None);
    }
}
