//! What the app implements: a renderer living on the render thread.

use std::time::Duration;

use windows::Win32::Graphics::Direct3D11::{ID3D11RenderTargetView, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use crate::device::Gpu;

/// Draws one viewport. It is made on the render thread (by the factory given to [`crate::ViewportHost::add`]) and
/// lives there; the UI changes it with [`crate::ViewportHandle::update`].
///
/// Device objects are made in [`Renderer::device_created`] and dropped in [`Renderer::device_destroyed`]: after a
/// device loss the host calls both again with a new device. An error from `render` that isn't a device loss stops the
/// viewport (its stats carry the error) until the next update.
pub trait Renderer: 'static {
    fn device_created(&mut self, gpu: &Gpu) -> anyhow::Result<()>;

    fn device_destroyed(&mut self);

    /// Draws the frame into `frame.target`. Without HDR (`frame.hdr` is `None`) that is 8-bit UNORM, B8G8R8A8 on
    /// screen, not an sRGB view: write display values. With it (see [`Renderer::output`]) the target is 16-bit float
    /// scRGB: write linear Rec. 709 values, 1.0 being 80 nits.
    fn render(&mut self, gpu: &Gpu, frame: &mut Frame<'_>) -> anyhow::Result<()>;

    /// What the renderer wants to draw into, asked before each frame. [`Output::Hdr`] is given only while the
    /// viewport's display has HDR on; otherwise the frame is an SDR one, whatever this says.
    fn output(&self) -> Output {
        Output::Sdr
    }

    /// Called on the render thread once the delay a frame asked for with [`Frame::poll_after`] has passed, without
    /// drawing: something the last frame started (a GPU timing query) may have finished. Returns when to be called
    /// again (`None` = not needed).
    fn poll(&mut self, _gpu: &Gpu) -> Option<Duration> {
        None
    }
}

/// The kind of target a renderer draws into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Output {
    /// 8-bit, display values (sRGB).
    #[default]
    Sdr,
    /// 16-bit float scRGB, on a display with HDR on.
    Hdr,
}

/// The HDR display an HDR frame is shown on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HdrDisplay {
    /// The brightest the display says it can show, in nits.
    pub max_nits: f32,
    /// What Windows shows SDR white at on this display (Settings, "SDR content brightness"), in nits; `None` when
    /// Windows doesn't say.
    pub sdr_white_nits: Option<f32>,
}

/// One frame to draw.
pub struct Frame<'a> {
    pub target: &'a ID3D11RenderTargetView,
    pub texture: &'a ID3D11Texture2D,
    pub format: DXGI_FORMAT,
    /// `Some`: the target is 16-bit float scRGB on this display (the renderer asked for [`Output::Hdr`]).
    pub hdr: Option<HdrDisplay>,
    /// Physical pixels.
    pub width: u32,
    pub height: u32,
    /// The window's scale factor (physical pixels per logical pixel).
    pub scale: f32,
    /// Time since the host started (or what an offscreen caller passes).
    pub time: Duration,
    pub(crate) continuous: Option<bool>,
    pub(crate) redraw: bool,
    pub(crate) poll: Option<Duration>,
}

impl<'a> Frame<'a> {
    /// A frame for an offscreen target (see [`crate::render_offscreen`]).
    pub fn new(
        target: &'a ID3D11RenderTargetView,
        texture: &'a ID3D11Texture2D,
        format: DXGI_FORMAT,
        size: (u32, u32),
        scale: f32,
        time: Duration,
    ) -> Frame<'a> {
        Frame {
            target,
            texture,
            format,
            hdr: None,
            width: size.0,
            height: size.1,
            scale,
            time,
            continuous: None,
            redraw: false,
            poll: None,
        }
    }

    /// Draw every frame from now on (what's drawn changes with time), or only when asked again.
    pub fn set_continuous(&mut self, on: bool) {
        self.continuous = Some(on);
    }

    /// Draw once more as soon as possible (something the frame waited for has arrived).
    pub fn request_redraw(&mut self) {
        self.redraw = true;
    }

    /// Have [`Renderer::poll`] called after `delay` (without a frame), for a result that lands after the frame.
    pub fn poll_after(&mut self, delay: Duration) {
        self.poll = Some(delay);
    }

    /// What the renderer asked for: (continuous, redraw).
    pub fn requests(&self) -> (Option<bool>, bool) {
        (self.continuous, self.redraw)
    }
}
