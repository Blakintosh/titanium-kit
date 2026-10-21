//! Windows' accessibility settings the apps follow: high contrast (Settings > Accessibility > Contrast themes).

use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};

/// Whether a Windows contrast theme is on. False when Windows doesn't say.
pub fn high_contrast() -> bool {
    let mut info = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    // SAFETY: `info` is a properly sized HIGHCONTRASTW that outlives the call, and its size is passed in both places
    // SPI_GETHIGHCONTRAST reads it.
    let read = unsafe {
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, info.cbSize, Some((&raw mut info).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    read.is_ok() && info.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// The colours a Windows contrast theme sets, as 8-bit sRGB: what an app draws with while one is on, in place of its
/// own theme. `None` when no contrast theme is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContrastColors {
    /// Backgrounds, and the text on them.
    pub window: [u8; 3],
    pub window_text: [u8; 3],
    /// Selected text and its background.
    pub highlight: [u8; 3],
    pub highlight_text: [u8; 3],
    /// Disabled text.
    pub gray_text: [u8; 3],
    /// Hyperlinks.
    pub hotlight: [u8; 3],
    /// Button faces and the text on them.
    pub btn_face: [u8; 3],
    pub btn_text: [u8; 3],
}

/// The contrast theme's colours, while one is on (Settings > Accessibility > Contrast themes).
pub fn contrast_colors() -> Option<ContrastColors> {
    use windows::Win32::Graphics::Gdi::{
        COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW,
        COLOR_WINDOWTEXT, GetSysColor, SYS_COLOR_INDEX,
    };
    if !high_contrast() {
        return None;
    }
    let rgb = |index: SYS_COLOR_INDEX| {
        // SAFETY: GetSysColor reads a system colour by index; it has no pointers and every index here is defined.
        let c = unsafe { GetSysColor(index) };
        // COLORREF is 0x00BBGGRR.
        [(c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8]
    };
    Some(ContrastColors {
        window: rgb(COLOR_WINDOW),
        window_text: rgb(COLOR_WINDOWTEXT),
        highlight: rgb(COLOR_HIGHLIGHT),
        highlight_text: rgb(COLOR_HIGHLIGHTTEXT),
        gray_text: rgb(COLOR_GRAYTEXT),
        hotlight: rgb(COLOR_HOTLIGHT),
        btn_face: rgb(COLOR_BTNFACE),
        btn_text: rgb(COLOR_BTNTEXT),
    })
}

/// Whether Windows' "Animation effects" (Settings > Accessibility > Visual effects) is on. True when Windows doesn't say.
pub fn animations_enabled() -> bool {
    let mut on = windows::core::BOOL(1);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL through the pointer, which outlives the call.
    let read = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    read.is_err() || on.as_bool()
}

#[cfg(test)]
mod tests {
    #[test]
    fn asking_never_fails() {
        // Whatever this machine is set to, the question has an answer (and the call doesn't fault).
        let _ = super::high_contrast();
        let _ = super::animations_enabled();
        let _ = super::contrast_colors();
    }
}
