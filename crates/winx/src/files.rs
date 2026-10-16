//! Replacing and moving files the way .NET's `File.Replace` and `File.Move(.., overwrite: false)` do, for saves that
//! must never lose a file (Apex's GDT save).
//!
//! [`replace_file`] swaps a staged file in for an existing one with `ReplaceFileW`: the target keeps its identity
//! (creation time, ACLs, attributes, short name), which a delete-and-rename would lose. [`move_file`] renames without
//! ever overwriting, which `std::fs::rename` (`MOVEFILE_REPLACE_EXISTING`) can't do.
//!
//! Both report failures as `std::io::Error` carrying the raw Win32 code (`raw_os_error()` is `Some(32)` for a sharing
//! violation, `Some(5)` for access denied, `Some(183)` for a target that exists), so callers classify them as they
//! would any std error.

use std::io;
use std::path::Path;

use windows::Win32::Storage::FileSystem::{MOVEFILE_COPY_ALLOWED, MoveFileExW, REPLACE_FILE_FLAGS, ReplaceFileW};
use windows::core::PCWSTR;

use crate::handle::wide;

/// Replaces `target` with `replacement` (which is consumed: it no longer exists under its name afterwards), with no
/// backup file and no flags, as `File.Replace(replacement, target, null)` calls it.
///
/// On failure Windows documents three outcomes worth knowing: most errors leave both files as they were;
/// `ERROR_UNABLE_TO_MOVE_REPLACEMENT` (1176) without a backup name leaves `target` gone and `replacement` under its own
/// name; `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2` (1177) leaves `replacement` under its own name with `target`'s streams
/// and attributes.
///
/// # Errors
/// The Win32 error as an `io::Error` with its raw code; `InvalidInput` for a path holding a NUL.
pub fn replace_file(target: &Path, replacement: &Path) -> io::Result<()> {
    let target = wide_path("ReplaceFileW", target)?;
    let replacement = wide_path("ReplaceFileW", replacement)?;
    // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive the call; the backup name is null (no
    // backup), and the exclude/reserved pointers must be null, which `None` passes.
    let result = unsafe {
        ReplaceFileW(
            PCWSTR(target.as_ptr()),
            PCWSTR(replacement.as_ptr()),
            PCWSTR::null(),
            REPLACE_FILE_FLAGS(0),
            None,
            None,
        )
    };
    result.map_err(|e| io_error(&e))
}

/// Moves (renames) `from` to `to`, failing when `to` exists (`ERROR_ALREADY_EXISTS`, 183, or `ERROR_FILE_EXISTS`, 80)
/// rather than overwriting it. Flags as .NET's `File.Move(from, to, overwrite: false)`: `MOVEFILE_COPY_ALLOWED` only,
/// so a move within one volume is an atomic rename.
///
/// # Errors
/// The Win32 error as an `io::Error` with its raw code; `InvalidInput` for a path holding a NUL.
pub fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    let from = wide_path("MoveFileExW", from)?;
    let to = wide_path("MoveFileExW", to)?;
    // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive the call.
    let result = unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVEFILE_COPY_ALLOWED) };
    result.map_err(|e| io_error(&e))
}

fn wide_path(op: &'static str, path: &Path) -> io::Result<Vec<u16>> {
    wide(op, path.as_os_str()).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
}

/// The `windows` error as std would have made it: a Win32 code (`HRESULT_FROM_WIN32`) unwrapped to its raw value.
fn io_error(error: &windows::core::Error) -> io::Error {
    // Reinterpreting the HRESULT's bits: facility 7 (Win32) with the code in the low word.
    #[allow(clippy::cast_sign_loss)]
    let hr = error.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        #[allow(clippy::cast_possible_wrap)]
        return io::Error::from_raw_os_error((hr & 0xFFFF) as i32);
    }
    io::Error::other(error.message())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A fresh folder under the system temp folder, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("winx-files-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn replace_swaps_the_content_and_consumes_the_replacement() {
        let s = Scratch::new("replace");
        let (target, staged) = (s.0.join("a.gdt"), s.0.join("a.gdt.tmp"));
        fs::write(&target, b"old").unwrap();
        fs::write(&staged, b"new").unwrap();
        replace_file(&target, &staged).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert!(!staged.exists());
    }

    #[test]
    fn replace_reports_a_held_target_and_leaves_both_files() {
        use std::os::windows::fs::OpenOptionsExt;
        let s = Scratch::new("held");
        let (target, staged) = (s.0.join("a.gdt"), s.0.join("a.gdt.tmp"));
        fs::write(&target, b"old").unwrap();
        fs::write(&staged, b"new").unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&target).unwrap();
        let err = replace_file(&target, &staged).unwrap_err();
        drop(held);
        assert!(err.raw_os_error().is_some(), "{err}");
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(fs::read(&staged).unwrap(), b"new");
    }

    #[test]
    fn replace_needs_an_existing_target() {
        let s = Scratch::new("missing");
        fs::write(s.0.join("b"), b"new").unwrap();
        let err = replace_file(&s.0.join("a"), &s.0.join("b")).unwrap_err();
        assert_eq!(err.raw_os_error(), Some(2));
        assert!(s.0.join("b").exists());
    }

    #[test]
    fn move_never_overwrites() {
        let s = Scratch::new("move");
        let (a, b) = (s.0.join("a"), s.0.join("b"));
        fs::write(&a, b"a").unwrap();
        fs::write(&b, b"b").unwrap();
        let err = move_file(&a, &b).unwrap_err();
        assert!(matches!(err.raw_os_error(), Some(80 | 183)), "{err}");
        assert_eq!(fs::read(&b).unwrap(), b"b");
        fs::remove_file(&b).unwrap();
        move_file(&a, &b).unwrap();
        assert_eq!(fs::read(&b).unwrap(), b"a");
        assert!(!a.exists());
    }

    #[test]
    fn a_nul_in_a_path_is_refused() {
        let err = move_file(Path::new("a\0b"), Path::new("c")).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }
}
