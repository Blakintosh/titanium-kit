//! The user's regional format, for Apex's decimal-comma warning (AP-SHELL-40): the decimal symbol, and the Region
//! settings page the warning's button opens.

use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SDECIMAL};
use windows::core::PCWSTR;

/// The decimal symbol of the user's regional format ("." or ","), or None when Windows doesn't say.
pub fn decimal_symbol() -> Option<String> {
    let mut buffer = [0u16; 16];
    // SAFETY: the buffer outlives the call and its length is passed; a null locale name means the user default.
    let written = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SDECIMAL, Some(&mut buffer)) };
    let len = usize::try_from(written).ok().filter(|n| *n > 1)?;
    // The count includes the terminating null.
    Some(String::from_utf16_lossy(&buffer[..len - 1]))
}

/// Opens Windows' Region settings (`control.exe intl.cpl`), the page where the decimal symbol is changed. Returns
/// whether the process started.
pub fn open_region_settings() -> bool {
    std::process::Command::new("control.exe").arg("intl.cpl").spawn().is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_decimal_symbol_is_a_short_string() {
        let symbol = super::decimal_symbol().unwrap_or_default();
        assert!(symbol.chars().count() <= 3, "{symbol:?}");
    }
}
