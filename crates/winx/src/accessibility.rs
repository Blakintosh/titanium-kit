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
    }
}
