//! The system's own windows for choosing: an update kept on a disk, and the
//! folder that received files go to.

use std::path::PathBuf;

/// Blocks until the user has chosen, so never call it on the UI thread.
pub fn file() -> Option<PathBuf> {
    choose(false)
}

/// The same for a folder.
pub fn folder() -> Option<PathBuf> {
    choose(true)
}

#[cfg(windows)]
fn choose(folder: bool) -> Option<PathBuf> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    use windows::core::w;
    let kinds = [COMDLG_FILTERSPEC { pszName: w!("Lintel"), pszSpec: w!("*.exe;*.zip;manifest.json") }];
    // SAFETY: the interfaces are used on this thread only and dropped before
    // COM is closed; the name is copied before it is freed.
    unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let ask = || -> windows::core::Result<PathBuf> {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            if !folder { dialog.SetFileTypes(&kinds)?; }
            let what = if folder { FOS_PICKFOLDERS } else { FOS_FILEMUSTEXIST };
            dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | what)?;
            dialog.Show(None)?;
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string().map(PathBuf::from);
            CoTaskMemFree(Some(name.0.cast_const().cast()));
            Ok(path?)
        };
        let chosen = ask().ok();
        if started { CoUninitialize(); }
        chosen
    }
}

#[cfg(not(windows))]
fn choose(_: bool) -> Option<PathBuf> {
    None
}
