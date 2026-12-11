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
    DXGI_ALPHA_MODE_IGNORE, DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709,
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIOutput6, IDXGISwapChain1, IDXGISwapChain2,
    IDXGISwapChain3,
};
use windows::Win32::System::Threading::WaitForSingleObjectEx;
use windows::core::Interface;
use windows_numerics::Matrix3x2;

use crate::device::Gpu;
use crate::host::{Placement, Rect};

pub(crate) const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
/// An HDR viewport's buffers: scRGB (linear Rec. 709, 1.0 = 80 nits), which the compositor maps to the display.
pub(crate) const HDR_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const BUFFERS: u32 = 2;

/// The HDR display the window `hwnd` is (mostly) on, when that display has HDR on: the output whose desktop
/// rectangle holds the middle of the window's frame. `None` for an SDR display, or when anything can't be asked.
pub(crate) fn hdr_display(gpu: &Gpu, hwnd: isize) -> Option<crate::renderer::HdrDisplay> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    let mut frame = RECT::default();
    // SAFETY: a valid out-parameter of the size given; a window that is gone fails.
    unsafe {
        DwmGetWindowAttribute(
            HWND(hwnd as *mut c_void),
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut frame).cast(),
            size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    let (x, y) = ((frame.left + frame.right) / 2, (frame.top + frame.bottom) / 2);
    // Every adapter's outputs: the display may hang off another one than the device's (a laptop's panel).
    for a in 0.. {
        // SAFETY: a live factory; the loop ends at DXGI_ERROR_NOT_FOUND.
        let Ok(adapter) = (unsafe { gpu.factory().EnumAdapters1(a) }) else {
            break;
        };
        for o in 0.. {
            // SAFETY: a live adapter; as above.
            let Ok(output) = (unsafe { adapter.EnumOutputs(o) }) else {
                break;
            };
            let Ok(output) = output.cast::<IDXGIOutput6>() else {
                continue;
            };
            // SAFETY: a live output.
            let Ok(desc) = (unsafe { output.GetDesc1() }) else {
                continue;
            };
            let r = desc.DesktopCoordinates;
            if x >= r.left && x < r.right && y >= r.top && y < r.bottom {
                let on = desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                return on.then(|| crate::renderer::HdrDisplay {
                    max_nits: desc.MaxLuminance,
                    sdr_white_nits: sdr_white::of_display(&desc.DeviceName),
                });
            }
        }
    }
    None
}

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

/// Windows' "SDR content brightness" of a display, through the display configuration API. Called straight from
/// user32 rather than through the `windows` crate: its `Win32_Devices_Display` feature would be one more for every
/// crate that shares the `windows` build.
mod sdr_white {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Luid {
        low: u32,
        high: i32,
    }

    /// `DISPLAYCONFIG_PATH_INFO` (72 bytes): only the source's adapter and id, and the target's, are read.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Path {
        source_adapter: Luid,
        source_id: u32,
        source_mode: u32,
        source_status: u32,
        target_adapter: Luid,
        target_id: u32,
        target_rest: [u32; 9],
        flags: u32,
    }

    /// `DISPLAYCONFIG_MODE_INFO` (64 bytes, 8-byte aligned): never read, only made room for.
    #[repr(C, align(8))]
    #[derive(Clone, Copy)]
    struct Mode([u8; 64]);

    /// `DISPLAYCONFIG_DEVICE_INFO_HEADER`.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Header {
        kind: u32,
        size: u32,
        adapter: Luid,
        id: u32,
    }

    /// `DISPLAYCONFIG_SOURCE_DEVICE_NAME`.
    #[repr(C)]
    struct SourceName {
        header: Header,
        gdi_name: [u16; 32],
    }

    /// `DISPLAYCONFIG_SDR_WHITE_LEVEL`: the level is in thousandths of 80 nits.
    #[repr(C)]
    struct WhiteLevel {
        header: Header,
        level: u32,
    }

    const QDC_ONLY_ACTIVE_PATHS: u32 = 2;
    const GET_SOURCE_NAME: u32 = 1;
    const GET_SDR_WHITE_LEVEL: u32 = 11;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDisplayConfigBufferSizes(flags: u32, paths: *mut u32, modes: *mut u32) -> i32;
        fn QueryDisplayConfig(flags: u32, paths: *mut u32, path: *mut Path, modes: *mut u32, mode: *mut Mode, topology: *mut c_void) -> i32;
        fn DisplayConfigGetDeviceInfo(packet: *mut Header) -> i32;
    }

    /// The SDR white level, in nits, of the display GDI calls `gdi_name` (`\\.\DISPLAY1`, as DXGI names an output).
    pub(super) fn of_display(gdi_name: &[u16; 32]) -> Option<f32> {
        const _: () = assert!(size_of::<Path>() == 72 && size_of::<Mode>() == 64 && size_of::<Header>() == 20);
        let (mut paths, mut modes) = (0u32, 0u32);
        // SAFETY: valid out-parameters.
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) } != 0 {
            return None;
        }
        let mut path = vec![Path::default(); paths as usize];
        let mut mode = vec![Mode([0; 64]); modes as usize];
        // SAFETY: the buffers hold the counts passed, of the layouts the call writes.
        if unsafe { QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path.as_mut_ptr(), &mut modes, mode.as_mut_ptr(), std::ptr::null_mut()) } != 0 {
            return None;
        }
        let name_of = |n: &[u16; 32]| n.iter().take_while(|c| **c != 0).copied().collect::<Vec<u16>>();
        let wanted = name_of(gdi_name);
        for p in path.iter().take(paths as usize) {
            let header = Header { kind: GET_SOURCE_NAME, size: size_of::<SourceName>() as u32, adapter: p.source_adapter, id: p.source_id };
            let mut source = SourceName { header, gdi_name: [0; 32] };
            // SAFETY: a packet of the size and kind its header says.
            if unsafe { DisplayConfigGetDeviceInfo(&mut source.header) } != 0 || name_of(&source.gdi_name) != wanted {
                continue;
            }
            let header = Header { kind: GET_SDR_WHITE_LEVEL, size: size_of::<WhiteLevel>() as u32, adapter: p.target_adapter, id: p.target_id };
            let mut white = WhiteLevel { header, level: 0 };
            // SAFETY: as above.
            if unsafe { DisplayConfigGetDeviceInfo(&mut white.header) } != 0 || white.level == 0 {
                return None;
            }
            return Some(white.level as f32 / 1000.0 * 80.0);
        }
        None
    }
}

/// A swap chain for composition and the view of its back buffer.
pub(crate) struct Chain {
    pub swap: IDXGISwapChain2,
    waitable: HANDLE,
    pub rtv: Option<ID3D11RenderTargetView>,
    pub back: Option<ID3D11Texture2D>,
    pub size: (u32, u32),
    /// [`FORMAT`], or [`HDR_FORMAT`] for an HDR viewport.
    pub format: DXGI_FORMAT,
}

impl Chain {
    fn new(gpu: &Gpu, size: (u32, u32), waitable: bool, hdr: bool) -> Result<Chain> {
        let format = if hdr { HDR_FORMAT } else { FORMAT };
        let flags = if waitable {
            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32
        } else {
            0
        };
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0.max(1),
            Height: size.1.max(1),
            Format: format,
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
        if hdr {
            // SAFETY: a live swap chain of a float format, which takes scRGB.
            unsafe {
                swap.cast::<IDXGISwapChain3>()?
                    .SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709)
            }
            .context("SetColorSpace1 (scRGB)")?;
        }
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
            format,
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
        let backstop_chain = Chain::new(gpu, (BACKSTOP, BACKSTOP), false, false)?;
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
    /// `hdr`: 16-bit float scRGB buffers ([`HDR_FORMAT`]) rather than 8-bit ones.
    pub fn new(gpu: &Gpu, comp: &Compositor, size: (u32, u32), hdr: bool) -> Result<ViewChain> {
        let chain = Chain::new(gpu, size, true, hdr)?;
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
