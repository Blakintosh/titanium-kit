//! What the clipboard holds, without opening it, and putting a picture on it.
//!
//! GPUI's clipboard read gives nothing both when the clipboard has no text and when another program holds it open
//! (the read fails). Asking whether text is there, which doesn't open the clipboard, tells the two apart, so an app
//! can say "couldn't read" rather than "holds no text".

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, IsClipboardFormatAvailable, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};

use crate::Error;

/// Whether the clipboard has text on it (whoever holds it open).
pub fn has_text() -> bool {
    // SAFETY: a plain query with a documented format constant; no pointers. It doesn't open the clipboard.
    unsafe { IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)) }.is_ok()
}

/// Whether the clipboard has a picture on it (a device-independent bitmap, which every program that pastes pictures
/// reads).
pub fn has_image() -> bool {
    // SAFETY: as `has_text`.
    unsafe { IsClipboardFormatAvailable(u32::from(CF_DIB.0)) }.is_ok()
}

/// The bytes of a device-independent bitmap (a `BITMAPINFOHEADER` and the pixels) for an image of `width` x `height`
/// px given as RGBA rows, top row first: 32 bits per pixel, rows bottom-up as paste targets expect, alpha made opaque
/// (a screenshot has none worth pasting). `None` when the sizes disagree or are zero.
pub fn dib_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let (w, h) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
    if w == 0 || h == 0 || rgba.len() != w.checked_mul(h)?.checked_mul(4)? {
        return None;
    }
    let image_bytes = u32::try_from(rgba.len()).ok()?;
    let mut dib = Vec::with_capacity(40 + rgba.len());
    dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
    dib.extend_from_slice(&i32::try_from(width).ok()?.to_le_bytes()); // biWidth
    dib.extend_from_slice(&i32::try_from(height).ok()?.to_le_bytes()); // biHeight, positive: bottom-up
    dib.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    dib.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    dib.extend_from_slice(&0u32.to_le_bytes()); // biCompression: BI_RGB
    dib.extend_from_slice(&image_bytes.to_le_bytes()); // biSizeImage
    dib.extend_from_slice(&[0; 16]); // pels per metre, colours used, colours important
    for row in rgba.chunks_exact(w * 4).rev() {
        for px in row.chunks_exact(4) {
            dib.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    Some(dib)
}

/// Puts a picture on the clipboard (replacing what was there), as a device-independent bitmap: `width` x `height` px
/// of RGBA rows, top row first. Fails when another program holds the clipboard open.
pub fn set_image(width: u32, height: u32, rgba: &[u8]) -> Result<(), Error> {
    let dib = dib_from_rgba(width, height, rgba)
        .ok_or_else(|| Error::invalid_input("clipboard::set_image", "the pixels don't match the size"))?;
    // SAFETY: opening the clipboard for this thread (no owner window); closed below whatever happens. Another program
    // holding it open is an error, not a wait: the caller says "couldn't copy" and the user tries again.
    unsafe { OpenClipboard(None) }.map_err(|e| Error::win("OpenClipboard", &e))?;
    let result = put_dib(&dib);
    // SAFETY: the clipboard was opened above by this thread.
    unsafe { CloseClipboard().ok() };
    result
}

fn put_dib(dib: &[u8]) -> Result<(), Error> {
    // SAFETY: the clipboard is open on this thread.
    unsafe { EmptyClipboard() }.map_err(|e| Error::win("EmptyClipboard", &e))?;
    // SAFETY: a movable block of `dib.len()` bytes; ownership passes to the clipboard on success, else it is freed.
    let block = unsafe { GlobalAlloc(GMEM_MOVEABLE, dib.len()) }.map_err(|e| Error::win("GlobalAlloc", &e))?;
    // SAFETY: `block` was just allocated; the lock gives a pointer to `dib.len()` writable bytes until unlocked.
    let copied = unsafe {
        let target = GlobalLock(block);
        if target.is_null() {
            false
        } else {
            std::ptr::copy_nonoverlapping(dib.as_ptr(), target.cast::<u8>(), dib.len());
            let _ = GlobalUnlock(block);
            true
        }
    };
    if !copied {
        // SAFETY: the block is ours and not yet on the clipboard.
        unsafe { GlobalFree(Some(block)).ok() };
        return Err(Error::last("GlobalLock"));
    }
    // SAFETY: the clipboard is open; on success it owns `block`. HANDLE and HGLOBAL share the pointer.
    match unsafe { SetClipboardData(u32::from(CF_DIB.0), Some(HANDLE(block.0))) } {
        Ok(_) => Ok(()),
        Err(e) => {
            // SAFETY: the clipboard didn't take the block, so it is still ours.
            unsafe { GlobalFree(Some(HGLOBAL(block.0))).ok() };
            Err(Error::win("SetClipboardData", &e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bitmap_is_bottom_up_bgr_with_opaque_alpha() {
        // 2 x 2: top row red, green; bottom row blue, white (alpha 0 in the source).
        let rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 0];
        let dib = dib_from_rgba(2, 2, &rgba).expect("dib");
        assert_eq!(dib.len(), 40 + 16);
        assert_eq!(u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]), 40);
        assert_eq!(i32::from_le_bytes([dib[8], dib[9], dib[10], dib[11]]), 2, "positive height means bottom-up");
        assert_eq!(u16::from_le_bytes([dib[14], dib[15]]), 32);
        // The first pixel row in the file is the bottom of the picture: blue, white.
        assert_eq!(&dib[40..48], &[255, 0, 0, 255, 255, 255, 255, 255]);
        // Then the top: red, green (BGRA).
        assert_eq!(&dib[48..56], &[0, 0, 255, 255, 0, 255, 0, 255]);
    }

    #[test]
    fn mismatched_or_empty_pixels_make_nothing() {
        assert_eq!(dib_from_rgba(2, 2, &[0; 15]), None);
        assert_eq!(dib_from_rgba(0, 2, &[]), None);
        assert_eq!(dib_from_rgba(2, 0, &[]), None);
    }
}
