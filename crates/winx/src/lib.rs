//! Windows helpers shared by Blackbird and Apex. The only crate besides Titanium's viewport allowed `unsafe`.
//!
//! Each module wraps one Win32 area behind a small safe API:
//!
//! - [`recycle_bin`]: send files and folders to the Recycle Bin (BB-OPS-06).
//! - [`icons`]: an executable's icon as RGBA pixels (BB-TOOL-01).
//! - [`single_instance`]: the named mutex and focusing the first instance (BB-BOOT-03).
//! - [`dll_dirs`]: harden the DLL search path (BB-BOOT-01).
//! - [`jobs`]: job objects, to kill whole process trees (BB-BUILD-12, BB-GAME-03).
//! - [`message_box`]: the native message box for the crash path (BB-BOOT-04).
//! - [`pipes`]: inbound named pipes: Dragon's progress stream (BB-BUILD-10), and a multi-instance, current-user-only
//!   line server with a verifying client (Apex's `asset://` link forwarding).
//! - [`foreground`]: letting another process take the foreground, for handing focus to the first instance.
//! - [`processes`]: finding processes by name and start time (BB-GAME-02), and this process's session id.
//! - [`app_window`]: another process's exe path, main window and ending it (Chase's runner).
//! - [`code_page`]: the machine's ANSI code page, which GDTs are written in (Apex).
//! - [`environment`]: taking a variable out of the environment at startup, so children don't inherit it.
//! - [`accessibility`]: whether Windows high contrast is on (the apps' Match Windows theme follows it).
//! - [`locale`]: the regional decimal symbol and the Region settings page (Apex's decimal-comma warning).
//! - [`file_dialog`]: the open-file dialog with a starting folder and file types (Apex's Browse buttons).
//! - [`files`]: replacing a file in place and moving one without overwriting, for the GDT save (Apex).
//! - [`thread_clock`]: the calling thread's own CPU time, for performance gates (Chase perf).
//! - [`clipboard`]: whether the clipboard has text, without opening it (Apex's "couldn't read the clipboard"), and putting a picture on it.

// allow: this crate is the workspace's Win32 boundary. Every call into the `windows` crate is `unsafe`; each block
// carries a `// SAFETY:` comment and nothing unsafe leaks through the public API.
#![allow(unsafe_code)]
#![cfg(windows)]

mod error;
mod handle;
mod identity;

pub mod app_window;
pub mod clipboard;
pub mod code_page;
pub mod dll_dirs;
pub mod environment;
pub mod file_dialog;
pub mod files;
pub mod foreground;
pub mod icons;
pub mod jobs;
pub mod locale;
pub mod accessibility;
pub mod message_box;
pub mod pipes;
pub mod popup_menu;
pub mod processes;
pub mod recycle_bin;
pub mod single_instance;
pub mod theme;
pub mod thread_clock;

pub use error::Error;
