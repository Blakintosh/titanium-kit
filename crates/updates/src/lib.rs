//! App self-update, shared by Blackbird and Apex: GitHub's latest release of the app's repository, a digest-verified
//! bundle, install now or on close with a `.new`/`.old` swap and rollback, the relaunch, the once-a-day check
//! gating, and What's new (the running version's release notes as Markdown blocks).
//!
//! The app supplies its identity as an [`UpdateConfig`]; nothing else here names an app.
//!
//! - [`config`]: [`UpdateConfig`], the app's identity.
//! - [`state`]: the ten update states as a reducer, [`AppUpdater`], and every text the title-bar control and menu show.
//! - [`io`]: the effects ([`AppUpdateIo`]): the feed, the download, the swap, finishing an update at boot, relaunching.
//!   They block, so the app runs them off the UI thread.
//! - [`release`]: [`Release`], [`UpdateError`], parsing GitHub's release JSON, the daily check gate, What's new's gate.
//! - [`notes`] and [`markdown`]: What's new's notes, fetched and parsed into blocks.
//! - [`feed`], [`text`], [`platform`]: URLs and downloads, version order and previews, the process calls.
//!
//! Tests use file feeds and temp folders only; nothing here is exercised against GitHub.

pub mod config;
pub mod feed;
pub mod io;
pub mod markdown;
pub mod notes;
pub mod platform;
pub mod release;
pub mod state;
pub mod text;

pub use config::{PARENT_VARIABLE, UpdateConfig};
pub use io::AppUpdateIo;
pub use markdown::{Block, BlockKind, parse_blocks};
pub use notes::{ReleaseNotes, fetch_notes};
pub use release::{CHECK_INTERVAL, Release, UpdateError, check_to_record, is_check_due, parse_release, whats_new_due};
pub use state::{AppUpdater, UpdateEffect, UpdateEvent, UpdateState};

/// Appends one line to a log file, creating its folder. Best effort: a failed log write is not worth a message.
pub(crate) fn append_log(file: &std::path::Path, line: &str) {
    use std::io::Write;
    if let Some(parent) = file.parent() {
        drop(std::fs::create_dir_all(parent));
    }
    if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        drop(writeln!(out, "{line}"));
    }
}
