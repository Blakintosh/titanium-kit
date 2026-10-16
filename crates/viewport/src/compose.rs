//! DirectComposition: one non-topmost target per window, a backstop, and a visual with a swap chain per viewport.

use std::ffi::c_void;

use anyhow::{Context as _, Result};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct3D11::{ID3D11RenderTargetView, ID3D11Texture2D};
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, DCompositionCreateDevice,
    IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGISwapChain1, IDXGISwapChain2,
};
use windows::Win32::System::Threading::WaitForSingleObjectEx;
use windows::core::Interface;
use windows_numerics::Matrix3x2;

use crate::device::Gpu;
use crate::host::{Placement, Rect};

pub(crate) const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const BUFFERS: u32 = 2;

/// The DirectComposition device of one D3D device.
pub(crate) struct Compositor {
    pub dcomp: IDCompositionDevice,
}

impl Compositor {
    pub fn new(gpu: &Gpu) -> Result<Compositor> {
        let dxgi: IDXGIDevice = gpu.device().cast()?;
        // SAFETY: a live DXGI device.
        let dcomp: IDCompositionDevice =
            unsafe { DCompositionCreateDevice(&dxgi) }.context("DCompositionCreateDevice")?;
        Ok(Compositor { dcomp })
    }

    pub fn commit(&self) -> windows::core::Result<()> {
        // SAFETY: a live device.
        unsafe { self.dcomp.Commit() }
    }
}

/// A swap chain for composition and the view of its back buffer.
pub(crate) struct Chain {
    pub swap: IDXGISwapChain2,
    waitable: HANDLE,
    pub rtv: Option<ID3D11RenderTargetView>,
    pub back: Option<ID3D11Texture2D>,
    pub size: (u32, u32),
}

impl Chain {
    fn new(gpu: &Gpu, size: (u32, u32), waitable: bool) -> Result<Chain> {
        let flags = if waitable {
            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32
        } else {
            0
        };
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0.max(1),
            Height: size.1.max(1),
            Format: FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: BUFFERS,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: flags,
            ..Default::default()
        };
        // SAFETY: a valid descriptor; the device is live.
        let swap: IDXGISwapChain1 = unsafe {
            gpu.factory()
                .CreateSwapChainForComposition(gpu.device(), &desc, None)
        }
        .context("CreateSwapChainForComposition")?;
        let swap: IDXGISwapChain2 = swap.cast()?;
        let mut handle = HANDLE::default();
        if waitable {
            // SAFETY: a live swap chain made with the waitable flag.
            unsafe { swap.SetMaximumFrameLatency(1) }?;
            // SAFETY: as above; the handle is ours to close (Drop).
            handle = unsafe { swap.GetFrameLatencyWaitableObject() };
        }
        let mut chain = Chain {
            swap,
            waitable: handle,
            rtv: None,
            back: None,
            size: (desc.Width, desc.Height),
        };
        chain.views(gpu)?;
        Ok(chain)
    }

    fn views(&mut self, gpu: &Gpu) -> Result<()> {
        // SAFETY: buffer 0 of a live swap chain.
        let back: ID3D11Texture2D = unsafe { self.swap.GetBuffer(0) }?;
        let mut rtv = None;
        // SAFETY: a live texture with render-target binding; the out-parameter is valid.
        unsafe {
            gpu.device()
                .CreateRenderTargetView(&back, None, Some(&mut rtv))
        }?;
        self.rtv = rtv;
        self.back = Some(back);
        Ok(())
    }

    /// Resizes the buffers (dropping the views first, as ResizeBuffers requires).
    pub fn resize(&mut self, gpu: &Gpu, size: (u32, u32)) -> windows::core::Result<()> {
        let size = (size.0.max(1), size.1.max(1));
        if size == self.size && self.rtv.is_some() {
            return Ok(());
        }
        self.rtv = None;
        self.back = None;
        // A renderer may still have the old back buffer bound.
        // SAFETY: the context is live; unbinding targets before ResizeBuffers is required.
        unsafe {
            gpu.context().OMSetRenderTargets(None, None);
            gpu.context().Flush();
        }
        let flags = if self.waitable.is_invalid() {
            0
        } else {
            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0
        };
        // SAFETY: no views of the buffers remain.
        unsafe {
            self.swap.ResizeBuffers(
                BUFFERS,
                size.0,
                size.1,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG(flags),
            )
        }?;
        self.size = size;
        self.views(gpu).map_err(|e| {
            windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string())
        })?;
        Ok(())
    }

    /// Waits until the swap chain can take a frame (at most 100 ms; a timeout just draws anyway).
    pub fn wait(&self) {
        if !self.waitable.is_invalid() {
            // SAFETY: the waitable belongs to this swap chain and is open.
            unsafe { WaitForSingleObjectEx(self.waitable, 100, true) };
        }
    }

    pub fn present(&self) -> windows::core::Result<()> {
        // SAFETY: a live swap chain. Sync interval 1: at most one frame per vsync.
        unsafe { self.swap.Present(1, DXGI_PRESENT(0)) }.ok()
    }
}

impl Drop for Chain {
    fn drop(&mut self) {
        if !self.waitable.is_invalid() {
            // SAFETY: the handle came from GetFrameLatencyWaitableObject and is closed once.
            unsafe { CloseHandle(self.waitable) }.ok();
        }
    }
}

/// One window's target: a root visual holding the backstop at the bottom and the viewports above it.
pub(crate) struct WindowTarget {
    _target: IDCompositionTarget,
    root: IDCompositionVisual,
    backstop: IDCompositionVisual,
    backstop_chain: Chain,
    color: [f32; 4],
    size: (u32, u32),
}

/// The backstop's swap chain is this small and stretched over the window.
const BACKSTOP: u32 = 8;

impl WindowTarget {
    pub fn new(gpu: &Gpu, comp: &Compositor, hwnd: isize) -> Result<WindowTarget> {
        let hwnd = HWND(hwnd as *mut c_void);
        // SAFETY: `hwnd` is the GPUI window that showed a viewport. `false`: under GPUI's own, topmost target.
        let target = unsafe { comp.dcomp.CreateTargetForHwnd(hwnd, false) }
            .context("CreateTargetForHwnd")?;
        // SAFETY: plain object creation on a live device; the visuals are ours.
        let (root, backstop) = unsafe { (comp.dcomp.CreateVisual()?, comp.dcomp.CreateVisual()?) };
        let backstop_chain = Chain::new(gpu, (BACKSTOP, BACKSTOP), false)?;
        // SAFETY: live visuals and swap chain of this device.
        unsafe {
            target.SetRoot(&root)?;
            backstop.SetContent(&backstop_chain.swap)?;
            backstop.SetBitmapInterpolationMode(
                DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            )?;
            root.AddVisual(&backstop, false, None::<&IDCompositionVisual>)?;
        }
        Ok(WindowTarget {
            _target: target,
            root,
            backstop,
            backstop_chain,
            color: [-1.0; 4],
            size: (0, 0),
        })
    }

    /// Fills the backstop with `color` and stretches it over `size` (physical pixels). Returns true when anything
    /// changed (a commit is due).
    pub fn backstop(
        &mut self,
        gpu: &Gpu,
        color: [f32; 4],
        size: (u32, u32),
    ) -> windows::core::Result<bool> {
        let mut changed = false;
        if color != self.color {
            if let Some(rtv) = &self.backstop_chain.rtv {
                // SAFETY: the backstop's own back buffer view; the context is live.
                unsafe {
                    gpu.context()
                        .ClearRenderTargetView(rtv, &[color[0], color[1], color[2], 1.0])
                };
            }
            self.backstop_chain.present()?;
            self.color = color;
            changed = true;
        }
        // Oversized: a window that grows faster than the UI reports it still shows the backstop.
        let size = (size.0.max(1) + 256, size.1.max(1) + 256);
        if size != self.size {
            let m = Matrix3x2 {
                M11: size.0 as f32 / BACKSTOP as f32,
                M12: 0.0,
                M21: 0.0,
                M22: size.1 as f32 / BACKSTOP as f32,
                M31: 0.0,
                M32: 0.0,
            };
            // SAFETY: a live visual; the matrix outlives the call.
            unsafe { self.backstop.SetTransform2(&m) }?;
            self.size = size;
            changed = true;
        }
        Ok(changed)
    }

    pub fn attach(&self, visual: &IDCompositionVisual) -> windows::core::Result<()> {
        // SAFETY: live visuals of this device; above the backstop.
        unsafe { self.root.AddVisual(visual, true, &self.backstop) }
    }

    pub fn detach(&self, visual: &IDCompositionVisual) {
        // SAFETY: live visuals; removing one that isn't a child just fails, which is ignored.
        unsafe { self.root.RemoveVisual(visual) }.ok();
    }
}

/// A viewport's visual and swap chain, and where it is shown.
pub(crate) struct ViewChain {
    pub visual: IDCompositionVisual,
    pub chain: Chain,
    /// The window it's attached to (`None` = parked).
    pub attached: Option<isize>,
    /// Where it was last placed and how its content is stretched.
    pub shown: Option<(Placement, (u32, u32))>,
    /// Drawn at least once at its current size.
    pub drawn: bool,
}

impl ViewChain {
    pub fn new(gpu: &Gpu, comp: &Compositor, size: (u32, u32)) -> Result<ViewChain> {
        let chain = Chain::new(gpu, size, true)?;
        // SAFETY: plain creation; the content is our live swap chain.
        let visual = unsafe { comp.dcomp.CreateVisual()? };
        // SAFETY: as above.
        unsafe { visual.SetContent(&chain.swap) }?;
        Ok(ViewChain {
            visual,
            chain,
            attached: None,
            shown: None,
            drawn: false,
        })
    }

    /// Moves the visual to `p` with its content (of `content` size) stretched over `p.rect` and clipped to `p.clip`.
    pub fn show(&mut self, p: Placement) -> windows::core::Result<bool> {
        let content = self.chain.size;
        if self.shown == Some((p, content)) {
            return Ok(false);
        }
        let (sx, sy) = (
            p.rect.w.max(1) as f32 / content.0 as f32,
            p.rect.h.max(1) as f32 / content.1 as f32,
        );
        let m = Matrix3x2 {
            M11: sx,
            M12: 0.0,
            M21: 0.0,
            M22: sy,
            M31: p.rect.x as f32,
            M32: p.rect.y as f32,
        };
        let clip = local_clip(p.rect, p.clip, sx, sy);
        // SAFETY: a live visual; the matrix and rect outlive the calls.
        unsafe {
            self.visual.SetOffsetX2(0.0)?;
            self.visual.SetOffsetY2(0.0)?;
            self.visual.SetTransform2(&m)?;
            self.visual.SetClip2(&clip)?;
        }
        self.shown = Some((p, content));
        Ok(true)
    }
}

/// `clip` (window space) in the visual's own space, before its transform (offset `rect`, scale `sx`, `sy`).
fn local_clip(rect: Rect, clip: Rect, sx: f32, sy: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: (clip.x - rect.x) as f32 / sx,
        top: (clip.y - rect.y) as f32 / sy,
        right: (clip.x - rect.x + clip.w as i32) as f32 / sx,
        bottom: (clip.y - rect.y + clip.h as i32) as f32 / sy,
    }
}

/// The compositor's refresh rate, or 0 when DWM doesn't say.
pub(crate) fn refresh_hz() -> f32 {
    use windows::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
    let mut info = DWM_TIMING_INFO {
        cbSize: size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a valid out-parameter with its size set; a null HWND means the whole desktop.
    if unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut info) }.is_err()
        || info.rateRefresh.uiDenominator == 0
    {
        return 0.0;
    }
    info.rateRefresh.uiNumerator as f32 / info.rateRefresh.uiDenominator as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_is_in_the_visuals_own_space() {
        let rect = Rect {
            x: 100,
            y: 50,
            w: 400,
            h: 300,
        };
        let clip = Rect {
            x: 120,
            y: 50,
            w: 380,
            h: 200,
        };
        let c = local_clip(rect, clip, 2.0, 1.0);
        assert_eq!(
            (c.left, c.top, c.right, c.bottom),
            (10.0, 0.0, 200.0, 200.0)
        );
    }
}
