//! The two process-level calls the updater makes at boot. On Windows they go through `winx`, the workspace's
//! Win32 boundary; elsewhere (where the updater only builds, never runs) they do nothing.

use std::time::Duration;

/// Waits up to `timeout` for process `pid` to exit; returns at once when it is already gone.
pub fn wait_for_exit(pid: u32, timeout: Duration) {
    #[cfg(windows)]
    winx::processes::wait_for_exit(pid, timeout);
    #[cfg(not(windows))]
    let _ = (pid, timeout);
}

/// Reads and removes `GSCODE_UPDATE_PARENT` ([`crate::PARENT_VARIABLE`]) from the environment, so the tools the app
/// starts later don't inherit it. Call it first thing in `main`, before any other thread exists, and hand the value
/// to [`crate::AppUpdateIo::finish_previous_update`].
pub fn take_parent() -> Option<String> {
    #[cfg(windows)]
    {
        winx::environment::take_var(crate::PARENT_VARIABLE)
    }
    #[cfg(not(windows))]
    {
        std::env::var(crate::PARENT_VARIABLE).ok().filter(|v| !v.is_empty())
    }
}
