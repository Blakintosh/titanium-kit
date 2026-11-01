//! Windows' own popup menu, for the few menus that should look like the system's (a text box's Cut, Copy, Paste) and
//! may reach outside the window. It blocks while open, as `TrackPopupMenuEx` does; call it from a spawned task.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HMODULE, HWND, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetForegroundWindow, MF_GRAYED, MF_SEPARATOR, MF_STRING, SetForegroundWindow,
    TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_TOPALIGN, TrackPopupMenuEx,
};
use windows::core::{BOOL, PCSTR, PCWSTR};

/// One line of a popup menu.
pub enum PopupItem<'a> {
    Separator,
    Item { label: &'a str, disabled: bool },
}

/// Opens a popup menu at `(x, y)` in the foreground window's client area (physical pixels), in the dark or light
/// system style, and returns the index into `items` of the line chosen, or `None` when it was dismissed. The
/// foreground window is the app's while a right-click on it is being handled.
pub fn popup(items: &[PopupItem<'_>], x: i32, y: i32, dark: bool) -> Option<usize> {
    // SAFETY: Win32 menu calls on the calling (UI) thread; the menu is destroyed before returning.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let menu = CreatePopupMenu().ok()?;
        for (index, item) in items.iter().enumerate() {
            match item {
                PopupItem::Separator => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
                PopupItem::Item { label, disabled } => {
                    let wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
                    let flags = if *disabled { MF_STRING | MF_GRAYED } else { MF_STRING };
                    // Ids are 1-based: 0 means nothing was chosen.
                    let _ = AppendMenuW(menu, flags, index + 1, PCWSTR(wide.as_ptr()));
                }
            }
        }
        let mut point = POINT { x, y };
        let _ = ClientToScreen(hwnd, &raw mut point);
        // Without this the menu doesn't go away when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        theme(hwnd, dark);
        let chosen = TrackPopupMenuEx(menu, (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_NONOTIFY).0, point.x, point.y, hwnd, None);
        let _ = DestroyMenu(menu);
        usize::try_from(chosen.0).ok().filter(|id| *id > 0).map(|id| id - 1)
    }
}

/// Makes the menu follow the app's dark or light theme. Windows has no documented dark mode for menus; these
/// uxtheme entry points (by ordinal) are the ones Windows uses itself, and without them the menu is the normal one.
unsafe fn theme(hwnd: HWND, dark: bool) {
    type AllowDarkModeForWindow = unsafe extern "system" fn(HWND, BOOL) -> BOOL;
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    static UXTHEME: OnceLock<isize> = OnceLock::new();
    let module = *UXTHEME.get_or_init(|| {
        // System32 only, so no DLL of the same name beside the app can be loaded instead.
        // SAFETY: a plain library load by name.
        unsafe { LoadLibraryExW(windows::core::w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map(|m| m.0 as isize)
            .unwrap_or_default()
    });
    if module == 0 {
        return;
    }
    let module = HMODULE(module as *mut c_void);
    // SAFETY: ordinals 133, 135 and 136 of uxtheme.dll have these signatures on every Windows 10 and 11 build.
    unsafe {
        if let Some(f) = GetProcAddress(module, PCSTR(133usize as *const u8)) {
            let f: AllowDarkModeForWindow = std::mem::transmute(f);
            let _ = f(hwnd, BOOL::from(dark));
        }
        if let Some(f) = GetProcAddress(module, PCSTR(135usize as *const u8)) {
            let f: SetPreferredAppMode = std::mem::transmute(f);
            let _ = f(if dark { 2 } else { 3 });
        }
        if let Some(f) = GetProcAddress(module, PCSTR(136usize as *const u8)) {
            let f: FlushMenuThemes = std::mem::transmute(f);
            f();
        }
    }
}
