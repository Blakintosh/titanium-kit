//! Chase: the agent harness. See docs/rust/chase.md.
//!
//! The probe runs inside a debug build. It reads GPUI Kit's observation registry (every element that
//! called `.test_support()`), renders the window to an image, and dispatches input through GPUI's own
//! event path. The `chase` binary is the client.

pub mod hints;
pub mod protocol;

#[cfg(feature = "probe")]
pub mod probe;

/// The cargo target folder the project at `root` builds into: `CARGO_TARGET_DIR`, else what cargo itself says
/// (`build.target-dir` in a `.cargo/config.toml` above the project), else `<root>/target`. Every workspace on a
/// machine can share one folder, so GPUI is compiled once; ask cargo rather than assume `<root>/target`.
pub fn target_dir(root: &std::path::Path) -> std::path::PathBuf {
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        return dir.into();
    }
    std::process::Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps", "--offline"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
        .and_then(|m| m["target_directory"].as_str().map(std::path::PathBuf::from))
        .unwrap_or_else(|| root.join("target"))
}

/// `chase/shots` in the target folder of the project around the current directory.
pub fn shots_dir() -> std::path::PathBuf {
    target_dir(&std::env::current_dir().unwrap_or_default()).join("chase").join("shots")
}
