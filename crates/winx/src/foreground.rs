//! Letting another process take the foreground.
//!
//! Windows only lets the process that has the user's input focus bring a window forward. A second launch (which was
//! just started by the user) can pass that right on to the first instance before it exits, so the first instance's
//! `SetForegroundWindow` is honoured.

use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

/// Lets any process call `SetForegroundWindow` successfully, until the next input event. Call it from the process
/// that holds the foreground right before handing work to another one. Returns whether Windows accepted it (it
/// refuses if this process doesn't have the foreground right itself).
pub fn allow_set_foreground_any() -> bool {
    // SAFETY: a plain call with a documented constant; no pointers.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) }.is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_can_be_called_without_the_foreground() {
        // Succeeding depends on who has the foreground (a test run from a console may or may not); it must not panic.
        let _ = super::allow_set_foreground_any();
    }
}
