//! The system's open-file dialog with a starting folder and file types, which GPUI's picker can't be asked for
//! (Apex's Browse buttons open in the field's folder and offer the deffile's types).

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::{HSTRING, Interface as _, PCWSTR};

use crate::Error;

/// One entry of the dialog's file-type list: a name ("Models") and its patterns (`*.xmodel_bin`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileType {
    pub name: String,
    pub patterns: Vec<String>,
}

/// Shows the open-file dialog on a short-lived thread of its own and blocks until it closes: `Ok(None)` when
/// cancelled. Owned by this process's foreground window when it has one, so it stays on top of it. Call it off the
/// UI thread (`smol::unblock`).
pub fn open_file(title: &str, start: Option<&Path>, types: &[FileType]) -> Result<Option<PathBuf>, Error> {
    let (title, start, types) = (title.to_owned(), start.map(Path::to_path_buf), types.to_vec());
    // SAFETY: a handle read from Windows; the dialog treats a stale one as no owner.
    let owner = unsafe { GetForegroundWindow() }.0 as isize;
    std::thread::Builder::new()
        .name("Open file dialog".into())
        .spawn(move || on_sta_thread(&title, start.as_deref(), &types, owner))
        .map_err(|e| Error::io("spawn the open-file dialog", &e))?
        .join()
        .unwrap_or(Ok(None))
}

fn on_sta_thread(title: &str, start: Option<&Path>, types: &[FileType], owner: isize) -> Result<Option<PathBuf>, Error> {
    // SAFETY: balanced with `CoUninitialize` below; the thread is ours alone.
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let result = show(title, start, types, owner);
    if initialized {
        // SAFETY: pairs the successful `CoInitializeEx` above.
        unsafe { CoUninitialize() };
    }
    result
}

fn show(title: &str, start: Option<&Path>, types: &[FileType], owner: isize) -> Result<Option<PathBuf>, Error> {
    // SAFETY: plain COM calls on an apartment this thread initialised; every pointer handed in outlives the call.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| Error::win("CoCreateInstance(FileOpenDialog)", &e))?;
        let options = dialog.GetOptions().map_err(|e| Error::win("IFileOpenDialog::GetOptions", &e))?;
        dialog.SetOptions(options | FOS_FORCEFILESYSTEM).map_err(|e| Error::win("IFileOpenDialog::SetOptions", &e))?;
        dialog.SetTitle(&HSTRING::from(title)).map_err(|e| Error::win("IFileOpenDialog::SetTitle", &e))?;
        // The specs borrow these strings until `Show` returns.
        let names: Vec<HSTRING> = types.iter().map(|t| HSTRING::from(t.name.as_str())).collect();
        let patterns: Vec<HSTRING> = types.iter().map(|t| HSTRING::from(t.patterns.join(";"))).collect();
        let specs: Vec<COMDLG_FILTERSPEC> = names
            .iter()
            .zip(&patterns)
            .map(|(n, p)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(p.as_ptr()) })
            .collect();
        if !specs.is_empty() {
            dialog.SetFileTypes(&specs).map_err(|e| Error::win("IFileOpenDialog::SetFileTypes", &e))?;
        }
        if let Some(folder) = start {
            let wide: Vec<u16> = folder.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide.as_ptr()), None) {
                // A folder that can't be set just leaves the dialog where it last was.
                let _ = dialog.SetFolder(&item);
            }
        }
        if dialog.Show(Some(HWND(owner as *mut std::ffi::c_void))).is_err() {
            // Cancelled (or the dialog couldn't open): nothing picked.
            return Ok(None);
        }
        let item = dialog.GetResult().map_err(|e| Error::win("IFileOpenDialog::GetResult", &e))?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|e| Error::win("IShellItem::GetDisplayName", &e))?;
        let path = name.to_string().map(PathBuf::from).ok();
        CoTaskMemFree(Some(name.as_ptr().cast()));
        Ok(path)
    }
}

/// The system's save-file dialog: opens in `directory` with `suggested` as the file name, offers `types` (the first is selected) and appends
/// `default_extension` (no dot: `"map"`) to a name typed without one. Asks before overwriting. Like [`open_file`] it blocks until the dialog
/// closes, so call it off the UI thread; `Ok(None)` when cancelled.
pub fn save_file(
    title: &str,
    directory: Option<&Path>,
    suggested: &str,
    types: &[FileType],
    default_extension: Option<&str>,
) -> Result<Option<PathBuf>, Error> {
    let (title, directory, suggested, types) = (title.to_owned(), directory.map(Path::to_path_buf), suggested.to_owned(), types.to_vec());
    let extension = default_extension.map(str::to_owned);
    // SAFETY: a handle read from Windows; the dialog treats a stale one as no owner.
    let owner = unsafe { GetForegroundWindow() }.0 as isize;
    std::thread::Builder::new()
        .name("Save file dialog".into())
        .spawn(move || {
            // SAFETY: balanced with `CoUninitialize` below; the thread is ours alone.
            let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            let result = show_save(&title, directory.as_deref(), &suggested, &types, extension.as_deref(), owner);
            if initialized {
                // SAFETY: pairs the successful `CoInitializeEx` above.
                unsafe { CoUninitialize() };
            }
            result
        })
        .map_err(|e| Error::io("spawn the save-file dialog", &e))?
        .join()
        .unwrap_or(Ok(None))
}

/// The `COMDLG_FILTERSPEC` strings of a type list: each name, and its patterns joined with `;` (`*.map;*.mpj`).
pub fn filter_strings(types: &[FileType]) -> Vec<(String, String)> {
    types.iter().map(|t| (t.name.clone(), t.patterns.join(";"))).collect()
}

fn show_save(
    title: &str,
    directory: Option<&Path>,
    suggested: &str,
    types: &[FileType],
    default_extension: Option<&str>,
    owner: isize,
) -> Result<Option<PathBuf>, Error> {
    // SAFETY: plain COM calls on an apartment this thread initialised; every pointer handed in outlives the call.
    unsafe {
        let save: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| Error::win("CoCreateInstance(FileSaveDialog)", &e))?;
        let dialog: IFileDialog = save.cast().map_err(|e| Error::win("IFileSaveDialog as IFileDialog", &e))?;
        let options = dialog.GetOptions().map_err(|e| Error::win("IFileDialog::GetOptions", &e))?;
        dialog
            .SetOptions(options | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)
            .map_err(|e| Error::win("IFileDialog::SetOptions", &e))?;
        if !title.is_empty() {
            dialog.SetTitle(&HSTRING::from(title)).map_err(|e| Error::win("IFileDialog::SetTitle", &e))?;
        }
        let strings = filter_strings(types);
        // The specs borrow these strings until `Show` returns.
        let names: Vec<HSTRING> = strings.iter().map(|(n, _)| HSTRING::from(n.as_str())).collect();
        let patterns: Vec<HSTRING> = strings.iter().map(|(_, p)| HSTRING::from(p.as_str())).collect();
        let specs: Vec<COMDLG_FILTERSPEC> = names
            .iter()
            .zip(&patterns)
            .map(|(n, p)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(p.as_ptr()) })
            .collect();
        if !specs.is_empty() {
            dialog.SetFileTypes(&specs).map_err(|e| Error::win("IFileDialog::SetFileTypes", &e))?;
            // The list is one-based.
            dialog.SetFileTypeIndex(1).map_err(|e| Error::win("IFileDialog::SetFileTypeIndex", &e))?;
        }
        if let Some(ext) = default_extension {
            dialog.SetDefaultExtension(&HSTRING::from(ext)).map_err(|e| Error::win("IFileDialog::SetDefaultExtension", &e))?;
        }
        if !suggested.is_empty() {
            dialog.SetFileName(&HSTRING::from(suggested)).map_err(|e| Error::win("IFileDialog::SetFileName", &e))?;
        }
        if let Some(folder) = directory {
            let wide: Vec<u16> = folder.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide.as_ptr()), None) {
                // A folder that can't be set just leaves the dialog where it last was.
                let _ = dialog.SetFolder(&item);
            }
        }
        if dialog.Show(Some(HWND(owner as *mut std::ffi::c_void))).is_err() {
            return Ok(None);
        }
        let item = dialog.GetResult().map_err(|e| Error::win("IFileDialog::GetResult", &e))?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|e| Error::win("IShellItem::GetDisplayName", &e))?;
        let path = name.to_string().map(PathBuf::from).ok();
        CoTaskMemFree(Some(name.as_ptr().cast()));
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_list_becomes_name_and_semicolon_joined_patterns() {
        let types = [
            FileType { name: "Map files".into(), patterns: vec!["*.map".into()] },
            FileType { name: "Maps".into(), patterns: vec!["*.map".into(), "*.mpj".into()] },
        ];
        assert_eq!(
            filter_strings(&types),
            vec![("Map files".to_owned(), "*.map".to_owned()), ("Maps".to_owned(), "*.map;*.mpj".to_owned())]
        );
        assert!(filter_strings(&[]).is_empty());
    }
}
