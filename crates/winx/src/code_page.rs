//! The machine's ANSI code page, which GDT files are written in (Apex's `GdtEncoding`).

use windows::Win32::Globalization::GetACP;

/// The ANSI code page Windows uses for this machine (1252 on a Western install).
pub fn ansi_code_page() -> u32 {
    // SAFETY: GetACP takes no arguments and only reads the system's locale setting.
    unsafe { GetACP() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn is_a_real_code_page() {
        assert!(super::ansi_code_page() > 0);
    }
}
