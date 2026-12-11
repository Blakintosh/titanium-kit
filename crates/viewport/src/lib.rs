//! Native D3D11 viewports inside GPUI windows, drawn *under* the UI: menus, popovers, tooltips and dialogs composite
//! over the 3D for free, and nothing is copied (the swap chains' buffers are what DWM composes). Proven by Apex's
//! `rust/spikes/viewport`; this is that spike made into a host.
//!
//! How it fits together:
//!
//! - **One render thread per host** ([`ViewportHost::start`], a GPUI global) owns a D3D11 device on the same adapter
//!   GPUI picks, and a DirectComposition device. The UI never touches either: it sends requests.
//! - **One composition target per window**, *not* topmost, so it sits under GPUI's own. Its root holds a solid
//!   backstop in the theme's base colour (a resize that outruns the 3D shows the base colour, never the desktop) and
//!   one visual per viewport, each with its own flip-sequential, frame-latency-waitable composition swap chain.
//! - **A hole in the UI.** The window is opened with Titanium's [`titanium::holes::open_hole_window`]; the
//!   [`viewport`] element punches a hole where it is laid out, carries the input, and reports its placement (physical
//!   pixels, clipped to GPUI's content mask). A viewport not painted in a frame (scrolled away, tab hidden) is parked.
//! - **The app draws** through a [`Renderer`] that lives on the render thread: it gets the device, then a frame's
//!   render target to draw into, on demand or continuously, with an optional frame-rate cap.
//! - **Device loss** (TDR, driver update, adapter removed): the host destroys every renderer's device objects, the
//!   swap chains and targets, makes a new device and calls [`Renderer::device_created`] again.
//! - **Offscreen**: [`render_offscreen`] draws a renderer into a texture and reads it back ([`Image`]), for
//!   thumbnails and tests, with or without a host ([`Gpu::create`]).
//!
//! The crate knows nothing about what is drawn.

// allow: this crate is the D3D11/DirectComposition boundary. Every call into the `windows` crate is `unsafe`; each
// block carries a `// SAFETY:` comment and nothing unsafe leaks through the public API.
#![allow(unsafe_code)]
#![cfg(windows)]

mod compose;
mod device;
mod element;
mod host;
mod image;
mod renderer;
mod thread;

pub use device::{AdapterInfo, Gpu, GpuOptions};
pub use element::{Viewport, ViewportInput, ViewportInputKind, viewport, window_hwnd};
pub use host::{HostOptions, HostStatus, ViewStats, ViewportHandle, ViewportHost};
pub use image::{Image, read_texture, render_offscreen};
pub use renderer::{Frame, HdrDisplay, Output, Renderer};

/// The `windows` crate this one is built on, so a renderer uses the same D3D11 types.
pub use windows;
