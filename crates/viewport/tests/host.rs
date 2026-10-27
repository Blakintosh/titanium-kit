//! The host without a window: offscreen frames, shared device objects, and the device-loss path.

#![cfg(windows)]
#![allow(unsafe_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use viewport::{Frame, Gpu, GpuOptions, HostOptions, Renderer, ViewportHost, render_offscreen};

struct Clear {
    color: [f32; 4],
    created: Arc<AtomicUsize>,
    destroyed: Arc<AtomicUsize>,
}

impl Renderer for Clear {
    fn device_created(&mut self, _: &Gpu) -> anyhow::Result<()> {
        self.created.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn device_destroyed(&mut self) {
        self.destroyed.fetch_add(1, Ordering::SeqCst);
    }

    fn render(&mut self, gpu: &Gpu, frame: &mut Frame<'_>) -> anyhow::Result<()> {
        // SAFETY: the frame's target belongs to this device.
        unsafe {
            gpu.context()
                .ClearRenderTargetView(frame.target, &self.color)
        };
        Ok(())
    }
}

fn clear(color: [f32; 4]) -> Clear {
    Clear {
        color,
        created: Arc::default(),
        destroyed: Arc::default(),
    }
}

fn gpu() -> Gpu {
    Gpu::create(GpuOptions {
        allow_warp_fallback: true,
        ..GpuOptions::default()
    })
    .expect("a D3D11 device (hardware or WARP)")
}

#[test]
fn an_offscreen_frame_reads_back_as_rgba() {
    let gpu = gpu();
    let mut r = clear([1.0, 0.5, 0.0, 1.0]);
    r.device_created(&gpu).unwrap();
    let img = render_offscreen(&gpu, &mut r, (16, 8), 1.0, Duration::ZERO).unwrap();
    assert_eq!((img.width, img.height), (16, 8));
    let p = img.pixel(3, 5);
    assert_eq!(p[0], 255);
    assert!((127..=128).contains(&p[1]), "{p:?}");
    assert_eq!((p[2], p[3]), (0, 255));
}

#[test]
fn shared_objects_are_made_once_per_device() {
    struct Cache(u32);
    let gpu = gpu();
    let made = std::cell::Cell::new(0);
    let a: Rc<Cache> = gpu.shared(|_| {
        made.set(made.get() + 1);
        Cache(7)
    });
    let b: Rc<Cache> = gpu.shared(|_| {
        made.set(made.get() + 1);
        Cache(8)
    });
    assert!(Rc::ptr_eq(&a, &b));
    assert_eq!((made.get(), b.0), (1, 7));
}

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_device_loss_destroys_and_recreates_every_renderer() {
    let host = ViewportHost::start(HostOptions::default());
    let r = clear([0.0; 4]);
    let (created, destroyed) = (r.created.clone(), r.destroyed.clone());
    let view = host.add(move || r);
    wait_for("the first device", || host.status().device_generation == 1);
    wait_for("device_created", || created.load(Ordering::SeqCst) == 1);

    host.simulate_device_loss("test");
    wait_for("recovery", || {
        host.status().device_generation == 2 && created.load(Ordering::SeqCst) == 2
    });
    assert_eq!(destroyed.load(Ordering::SeqCst), 1);
    let status = host.status();
    assert_eq!(status.losses, 1);
    assert!(status.recovering.is_none(), "{status:?}");

    // Jobs run on the current device.
    let ran = Arc::new(AtomicUsize::new(0));
    let seen = ran.clone();
    host.run_on_device(move |gpu| {
        seen.store(gpu.generation() as usize, Ordering::SeqCst);
    });
    wait_for("the job", || ran.load(Ordering::SeqCst) == 2);

    // Updates reach the renderer on the render thread.
    let hit = Arc::new(AtomicUsize::new(0));
    let h = hit.clone();
    view.update(move |r: &mut Clear| {
        r.color = [1.0; 4];
        h.store(1, Ordering::SeqCst);
    });
    wait_for("the update", || hit.load(Ordering::SeqCst) == 1);

    drop(view);
    wait_for("the renderer's teardown", || {
        destroyed.load(Ordering::SeqCst) == 2
    });
    host.shutdown();
}

#[test]
fn ap_rnd_01_a_forced_warp_device_reports_itself() {
    let gpu = Gpu::create(GpuOptions { force_warp: true, ..GpuOptions::default() }).unwrap();
    assert!(gpu.is_warp());
    assert!(!gpu.adapter_name().is_empty());
    assert!(matches!(gpu.feature_level(), 0xb000 | 0xb100), "{:#x}", gpu.feature_level());
    assert_eq!(gpu.adapter_luid().len(), 8);
    assert_eq!(gpu.removed_reason(), None);
    // The adapter's details: WARP is Microsoft's (0x1414) and has no video memory of its own.
    let info = gpu.adapter_info();
    assert_eq!(info.name, gpu.adapter_name());
    assert_eq!(info.vendor_id, 0x1414, "{info:?}");
    assert_eq!(info.dedicated_video_memory, 0, "{info:?}");
}

#[test]
fn a_hardware_device_reports_memory_and_a_driver_version() {
    let Ok(gpu) = Gpu::create(GpuOptions::default()) else { return };
    let info = gpu.adapter_info();
    assert!(info.dedicated_video_memory + info.shared_system_memory > 0, "{info:?}");
    assert!(info.driver_version.as_deref().is_some_and(|v| v.split('.').count() == 4), "{info:?}");
}

#[test]
fn ap_rnd_01_without_a_fallback_a_device_is_hardware_or_an_error() {
    // Whatever this machine has: hardware, or (no WARP fallback allowed) an error; never a silent WARP.
    match Gpu::create(GpuOptions::default()) {
        Ok(gpu) => assert!(!gpu.is_warp()),
        Err(e) => assert!(!format!("{e:#}").is_empty()),
    }
    // With the fallback, a device is always made.
    let gpu = Gpu::create(GpuOptions { allow_warp_fallback: true, ..GpuOptions::default() }).unwrap();
    assert!(!gpu.adapter_name().is_empty());
}

#[test]
fn ap_rnd_01_a_host_reports_its_adapter_and_forced_warp() {
    let host = ViewportHost::start(HostOptions { force_warp: true, ..HostOptions::default() });
    wait_for("the device", || host.status().device_generation == 1);
    let status = host.status();
    assert!(status.warp, "{status:?}");
    assert!(!status.adapter.is_empty());
    assert_eq!(status.adapter_info.name, status.adapter);
    assert_eq!(status.error, None);
    host.shutdown();
}

#[test]
fn ap_rnd_03_a_lost_device_is_recovered_with_a_reason_and_counted_once() {
    let host = ViewportHost::start(HostOptions { force_warp: true, ..HostOptions::default() });
    wait_for("the device", || host.status().device_generation == 1);
    host.simulate_device_loss("the adapter was removed");
    wait_for("the new device", || host.status().device_generation == 2);
    let status = host.status();
    assert_eq!(status.losses, 1);
    assert_eq!(status.recovering, None, "recovery done: {status:?}");
    host.shutdown();
}

#[test]
fn ap_rnd_02_an_idle_host_drops_its_device_and_the_next_viewport_remakes_it() {
    let host = ViewportHost::start(HostOptions {
        force_warp: true,
        device_idle: Some(Duration::from_millis(300)),
        ..HostOptions::default()
    });
    wait_for("the device", || host.status().device_generation == 1);
    // A viewport alive keeps the device, however long.
    let r = clear([0.0; 4]);
    let (created, destroyed) = (r.created.clone(), r.destroyed.clone());
    let view = host.add(move || r);
    wait_for("device_created", || created.load(Ordering::SeqCst) == 1);
    std::thread::sleep(Duration::from_millis(700));
    assert!(host.status().device_live);
    assert_eq!(host.status().idle_releases, 0);

    // No viewport for the idle window: the device goes.
    drop(view);
    wait_for("the renderer's teardown", || destroyed.load(Ordering::SeqCst) == 1);
    wait_for("the idle release", || !host.status().device_live);
    assert_eq!(host.status().idle_releases, 1);

    // The next viewport makes a new device, and draws on it.
    let r = clear([1.0, 0.0, 0.0, 1.0]);
    let created2 = r.created.clone();
    let _view = host.add(move || r);
    wait_for("the new device", || host.status().device_generation == 2 && host.status().device_live);
    wait_for("device_created on it", || created2.load(Ordering::SeqCst) == 1);
    let drawn = Arc::new(AtomicUsize::new(0));
    let seen = drawn.clone();
    host.run_on_device(move |gpu| {
        let mut r = clear([1.0, 0.0, 0.0, 1.0]);
        r.device_created(gpu).unwrap();
        let img = render_offscreen(gpu, &mut r, (4, 4), 1.0, Duration::ZERO).unwrap();
        seen.store(img.pixel(1, 1)[0] as usize + 1, Ordering::SeqCst);
    });
    wait_for("a frame on the new device", || drawn.load(Ordering::SeqCst) == 256);
    host.shutdown();
}
