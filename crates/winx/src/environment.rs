//! The process environment.

/// Reads and removes an environment variable, so processes started later don't inherit it (the updater's
/// `GSCODE_UPDATE_PARENT`: the tools an app starts aren't part of its update). `None` when it is unset or empty.
///
/// Call it first thing in `main`, before the app starts any thread: removing a variable while another thread reads
/// the environment is a data race, which is why `std::env::remove_var` is `unsafe`.
pub fn take_var(name: &str) -> Option<String> {
    let value = std::env::var(name).ok().filter(|v| !v.is_empty());
    if value.is_some() {
        // SAFETY: documented to be called first thing in `main`, before any other thread reads the environment.
        unsafe { std::env::remove_var(name) };
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_variable_once() {
        // A name nothing else reads, set before this test's own reads.
        let name = "WINX_TEST_TAKE_VAR_ONCE";
        // SAFETY: only this test touches this variable.
        unsafe { std::env::set_var(name, "42") };
        assert_eq!(take_var(name).as_deref(), Some("42"));
        assert_eq!(take_var(name), None);
        assert_eq!(std::env::var(name).ok(), None);
    }
}
