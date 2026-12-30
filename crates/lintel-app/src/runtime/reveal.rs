//! Shows an item in Explorer. It is only ever selected, never opened: a
//! received file could be a program.

use std::path::{Path, PathBuf};

/// The item selected in its folder, or else the folder alone.
pub(crate) fn show(item: Option<PathBuf>, folder: PathBuf) {
    // The shell wants a single-threaded apartment, and may take its time.
    std::thread::spawn(move || match item.filter(|path| path.exists()) {
        Some(path) => select(&path),
        None => browse(&folder),
    });
}

#[cfg(windows)]
fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn select(path: &Path) {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    use windows::core::PCWSTR;
    let name = wide(path);
    // SAFETY: `name` ends in NUL and outlives the calls; the list is freed once.
    unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let item = ILCreateFromPathW(PCWSTR(name.as_ptr()));
        if !item.is_null() {
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        }
        if started { CoUninitialize(); }
    }
}

#[cfg(windows)]
fn browse(folder: &Path) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};
    if !folder.is_dir() { return; }
    let name = wide(folder);
    // SAFETY: `name` ends in NUL. "explore" works on folders only.
    unsafe { ShellExecuteW(None, w!("explore"), PCWSTR(name.as_ptr()), None, None, SW_SHOWNORMAL) };
}

#[cfg(not(windows))]
fn select(_: &Path) {}
#[cfg(not(windows))]
fn browse(_: &Path) {}

/// The one web page Lintel links to. The browser goes there, not Lintel, and
/// only on a click.
pub fn open_site() {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::w;
        // SAFETY: constant strings only.
        unsafe { ShellExecuteW(None, w!("open"), w!("https://ta13.online"), None, None, SW_SHOWNORMAL) };
    }
}
