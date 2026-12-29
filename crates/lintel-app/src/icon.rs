//! Gives the window the icons drawn for its exact sizes. Slint scales one
//! image down for the title bar; the exe holds a sharp drawing for each size.

use std::time::Duration;

use slint::ComponentHandle;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON, SM_CXSMICON,
    SendMessageW, WM_SETICON,
};
use windows::core::PCWSTR;

use crate::MainWindow;
use crate::drop::target::window_hwnd;

/// The icon's id in `lintel.rc`.
const ICON_ID: usize = 1;

/// Runs once the event loop has made the native window.
pub fn attach(ui: slint::Weak<MainWindow>) {
    slint::Timer::single_shot(Duration::from_millis(50), move || {
        let Some(window) = ui.upgrade() else { return };
        match window_hwnd(window.window()) {
            Some(hwnd) => set(HWND(hwnd as *mut std::ffi::c_void)),
            None => attach(ui),
        }
    });
}

fn set(hwnd: HWND) {
    // SAFETY: `hwnd` is this thread's live window. The two icons are
    // loaded once and used until the process ends. Not `LR_SHARED`: its cache
    // may answer with another size.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let dpi = GetDpiForWindow(hwnd);
        for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let px = GetSystemMetricsForDpi(metric, dpi);
            let name = PCWSTR(ICON_ID as *const u16);
            // Without the resource, Slint's own icon stays.
            if let Ok(icon) = LoadImageW(Some(module.into()), name, IMAGE_ICON, px, px, LR_DEFAULTCOLOR) {
                SendMessageW(hwnd, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(icon.0 as isize)));
            }
        }
    }
}
