//! Another process's exe path, its top-level window, and stopping it: what a test harness needs to manage the app
//! under test from outside (Chase's `check`, `hot` and `window`).

use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
    TerminateProcess,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, IsZoomed, SWP_NOACTIVATE, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowPos,
};
use windows::core::{BOOL, PWSTR};

/// The full path of `pid`'s executable, or `None` when it can't be read (gone, or not ours to query).
pub fn exe_path(pid: u32) -> Option<PathBuf> {
    // SAFETY: a plain query; the handle is closed below whatever happens.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = vec![0u16; 32_768];
    let mut len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    // SAFETY: `buffer` holds `len` UTF-16 units and outlives the call.
    let ok = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &raw mut len) };
    // SAFETY: `process` came from OpenProcess above and isn't used again.
    unsafe { CloseHandle(process).ok() };
    ok.ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize])))
}

/// Ends `pid` at once, as Task Manager's End task does. False when it couldn't (already gone, or not allowed).
pub fn terminate(pid: u32) -> bool {
    // SAFETY: the handle is used for one call and closed.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }) else { return false };
    // SAFETY: as above.
    let ended = unsafe { TerminateProcess(process, 1) }.is_ok();
    // SAFETY: `process` came from OpenProcess above and isn't used again.
    unsafe { CloseHandle(process).ok() };
    ended
}

/// A window's visible frame in logical (96 dpi) pixels, and whether it's maximized.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

/// A picture of `pid`'s window as the screen shows it, in physical pixels: what GPUI draws *and* any
/// DirectComposition layers under or over it (a 3D viewport), cropped to the visible frame. Covered or off-screen
/// windows capture fine (`PrintWindow` with full-content rendering asks DWM, not the screen). Width, height and
/// RGBA rows, top down.
pub fn capture(pid: u32) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
        SelectObject,
    };
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
    const PW_RENDERFULLCONTENT: u32 = 2;

    let hwnd = main_window(pid)?;
    let mut outer = RECT::default();
    // SAFETY: `hwnd` is live and `outer` is a valid out-parameter.
    unsafe { GetWindowRect(hwnd, &raw mut outer) }.ok()?;
    let frame = frame_bounds(hwnd).unwrap_or(outer);
    let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).ok()?,
            biWidth: w,
            biHeight: -h, // top down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: a memory DC and a DIB section we own and free below; `bits` receives the DIB's pixel pointer.
    let (dc, dib) = unsafe {
        let dc = CreateCompatibleDC(None);
        let Ok(dib) = CreateDIBSection(Some(dc), &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        (dc, dib)
    };
    // SAFETY: `dib` is selected into `dc` for the PrintWindow call, then both are released.
    let printed = unsafe {
        let old = SelectObject(dc, dib.into());
        let ok = PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
        SelectObject(dc, old);
        ok
    };
    let out = printed.then(|| {
        let (fx, fy) = ((frame.left - outer.left).max(0), (frame.top - outer.top).max(0));
        let (fw, fh) = ((frame.right - frame.left).min(w - fx), (frame.bottom - frame.top).min(h - fy));
        // SAFETY: the DIB holds w × h BGRA pixels at `bits` until it's deleted below.
        let src = unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize) };
        let mut rgba = Vec::with_capacity((fw * fh * 4) as usize);
        for y in fy..fy + fh {
            let row = &src[((y * w + fx) * 4) as usize..((y * w + fx + fw) * 4) as usize];
            for px in row.chunks_exact(4) {
                rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
        }
        (fw as u32, fh as u32, rgba)
    });
    // SAFETY: both were created above and aren't used again.
    unsafe {
        let _ = DeleteObject(dib.into());
        let _ = DeleteDC(dc);
    }
    out
}

/// The visible frame of `pid`'s first visible top-level window. DWM's extended frame bounds leave out the
/// invisible resize border, so this is the window as the user sees it.
pub fn window_rect(pid: u32) -> Option<WindowRect> {
    let hwnd = main_window(pid)?;
    let scale = dpi_scale(hwnd);
    let frame = frame_bounds(hwnd)?;
    let logical = |v: i32| (f64::from(v) / scale).round() as i32;
    // SAFETY: `hwnd` is a live top-level window found just now.
    let maximized = unsafe { IsZoomed(hwnd) }.as_bool();
    Some(WindowRect {
        x: logical(frame.left),
        y: logical(frame.top),
        width: logical(frame.right - frame.left),
        height: logical(frame.bottom - frame.top),
        maximized,
    })
}

/// Moves `pid`'s main window so its visible frame's top-left is at (`x`, `y`) logical pixels, as dragging its
/// title bar would. False when it has no window.
pub fn move_window(pid: u32, x: i32, y: i32) -> bool {
    let Some(hwnd) = main_window(pid) else { return false };
    let scale = dpi_scale(hwnd);
    let mut outer = RECT::default();
    // SAFETY: `hwnd` is live and `outer` is a valid out-parameter.
    if unsafe { GetWindowRect(hwnd, &raw mut outer) }.is_err() {
        return false;
    }
    // SetWindowPos places the outer rect, which includes the invisible border; offset by it.
    let frame = frame_bounds(hwnd).unwrap_or(outer);
    let (dx, dy) = (frame.left - outer.left, frame.top - outer.top);
    let physical = |v: i32| (f64::from(v) * scale).round() as i32;
    // SAFETY: moving a window we found; size, z-order and activation are left alone.
    unsafe { SetWindowPos(hwnd, None, physical(x) - dx, physical(y) - dy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) }
        .is_ok()
}

fn dpi_scale(hwnd: HWND) -> f64 {
    // SAFETY: `hwnd` is a live window.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 }
}

fn frame_bounds(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    let size = u32::try_from(std::mem::size_of::<RECT>()).ok()?;
    // SAFETY: `rect` is a RECT-sized out-parameter, as DWMWA_EXTENDED_FRAME_BOUNDS requires.
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut rect).cast(), size) }.ok()?;
    Some(rect)
}

/// A visible top-level window of a process, as far as choosing its main window needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Has an owner window (a dialog, a tool window, a splash opened with an owner).
    pub owned: bool,
    /// Carries WS_EX_TOOLWINDOW or WS_EX_NOACTIVATE (a floating palette, a splash, a tooltip).
    pub tool: bool,
    /// Width times height in physical px.
    pub area: i64,
}

/// The index of the main window among a process's visible top-level windows: the biggest one that is neither owned
/// nor a tool window, else the biggest unowned one, else the biggest. An earlier one wins a tie (z-order, top first).
pub fn pick_main(candidates: &[Candidate]) -> Option<usize> {
    let rank = |c: &Candidate| (!c.owned && !c.tool, !c.owned, c.area);
    let mut best: Option<(usize, (bool, bool, i64))> = None;
    for (i, c) in candidates.iter().enumerate() {
        let r = rank(c);
        if best.is_none_or(|(_, b)| r > b) {
            best = Some((i, r));
        }
    }
    best.map(|(i, _)| i)
}

/// `pid`'s main window: not the first visible one EnumWindows happens to list, which is a splash or a tool window
/// whenever one is up (see [`pick_main`]).
fn main_window(pid: u32) -> Option<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    struct Search {
        pid: u32,
        found: Vec<(HWND, Candidate)>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` is the `&mut Search` passed to EnumWindows below, alive for the whole enumeration.
        let search = unsafe { &mut *(lparam.0 as *mut Search) };
        let mut owner = 0u32;
        // SAFETY: `hwnd` comes from EnumWindows; `owner` is a valid out-parameter.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut owner)) };
        // SAFETY: as above.
        if owner == search.pid && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            let mut rect = RECT::default();
            // SAFETY: `hwnd` is live and `rect` is a valid out-parameter; a failure leaves an empty rect.
            let _ = unsafe { GetWindowRect(hwnd, &raw mut rect) };
            // SAFETY: plain queries on a live window.
            let (has_owner, style) =
                unsafe { (GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.0.is_null()), GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) };
            search.found.push((
                hwnd,
                Candidate {
                    owned: has_owner,
                    tool: style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0,
                    area: i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top),
                },
            ));
        }
        BOOL(1)
    }
    let mut search = Search { pid, found: Vec::new() };
    // SAFETY: `visit` only reads `search` through the pointer, during this call.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM((&raw mut search) as isize)) };
    let candidates: Vec<Candidate> = search.found.iter().map(|(_, c)| *c).collect();
    pick_main(&candidates).map(|i| search.found[i].0)
}

/// Makes `owner` the owner of the top-level window `window` (raw `HWND` values), as Avalonia's `Show(owner)` does: the
/// owned window stays above its owner, minimizes and closes with it. False when either handle is not a window.
pub fn set_owner(window: isize, owner: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GWLP_HWNDPARENT, IsWindow, SetWindowLongPtrW};
    let (child, parent) = (HWND(window as *mut std::ffi::c_void), HWND(owner as *mut std::ffi::c_void));
    // SAFETY: both are checked to be live windows first; setting the owner of a top-level window is a plain Win32 call
    // (GWLP_HWNDPARENT sets the owner, not a parent, for top-level windows).
    unsafe {
        if !IsWindow(Some(child)).as_bool() || !IsWindow(Some(parent)).as_bool() {
            return false;
        }
        SetWindowLongPtrW(child, GWLP_HWNDPARENT, owner);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn win(owned: bool, tool: bool, area: i64) -> Candidate {
        Candidate { owned, tool, area }
    }

    #[test]
    fn the_biggest_plain_window_is_the_main_one() {
        let splash_first = [win(false, true, 480 * 270), win(false, false, 1600 * 900), win(false, false, 300 * 200)];
        assert_eq!(pick_main(&splash_first), Some(1));
    }

    #[test]
    fn owned_and_tool_windows_only_win_when_nothing_better_is_there() {
        assert_eq!(pick_main(&[win(true, false, 9_999_999), win(false, true, 10)]), Some(1), "unowned beats bigger owned");
        assert_eq!(pick_main(&[win(true, true, 10), win(true, false, 5)]), Some(0), "else the biggest");
        assert_eq!(pick_main(&[]), None);
    }

    #[test]
    fn a_tie_goes_to_the_window_listed_first() {
        assert_eq!(pick_main(&[win(false, false, 100), win(false, false, 100)]), Some(0));
    }
}
