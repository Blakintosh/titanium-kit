//! What the clipboard holds, without opening it.
//!
//! GPUI's clipboard read gives nothing both when the clipboard has no text and when another program holds it open
//! (the read fails). Asking whether text is there, which doesn't open the clipboard, tells the two apart, so an app
//! can say "couldn't read" rather than "holds no text".

use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
use windows::Win32::System::Ole::CF_UNICODETEXT;

/// Whether the clipboard has text on it (whoever holds it open).
pub fn has_text() -> bool {
    // SAFETY: a plain query with a documented format constant; no pointers. It doesn't open the clipboard.
    unsafe { IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)) }.is_ok()
}
