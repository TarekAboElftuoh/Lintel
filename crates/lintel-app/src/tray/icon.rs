//! The icon beside the clock, and the window's first place on the screen.

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use super::{Tray, WM_TRAY};

const ID: u32 = 1;
const ICON_ID: usize = 1;

/// Copies `text` into a fixed field, cut to fit and ended with a zero.
fn put(field: &mut [u16], text: &str) {
    let room = field.len().saturating_sub(1);
    let units: Vec<u16> = text.encode_utf16().take(room).collect();
    field[..units.len()].copy_from_slice(&units);
    field[units.len()..].fill(0);
}

/// Puts a window that was kept off the screen in the middle of the one in use.
pub(super) fn centre(hwnd: HWND) {
    // SAFETY: plain calls on a window of this thread, with live locals.
    unsafe {
        let (mut at, mut size) = (POINT::default(), RECT::default());
        let _ = GetCursorPos(&mut at);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetWindowRect(hwnd, &mut size).is_err() || !GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), &mut info).as_bool() { return; }
        let room = info.rcWork;
        let middle = |from: i32, to: i32, len: i32| from + ((to - from - len) / 2).max(0);
        let (x, y) = (middle(room.left, room.right, size.right - size.left), middle(room.top, room.bottom, size.bottom - size.top));
        let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

impl Tray {
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.hwnd, uID: ID, ..Default::default() }
    }

    pub(super) fn add(&self) {
        let mut data = self.data();
        (data.uFlags, data.uCallbackMessage) = (NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP, WM_TRAY);
        put(&mut data.szTip, "Lintel");
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: the struct lives through both calls and carries its size.
        unsafe {
            let px = GetSystemMetrics(SM_CXSMICON);
            if let Ok(module) = GetModuleHandleW(None)
                && let Ok(icon) = LoadImageW(Some(module.into()), PCWSTR(ICON_ID as *const u16), IMAGE_ICON, px, px, LR_SHARED)
            {
                data.hIcon = HICON(icon.0);
            }
            if Shell_NotifyIconW(NIM_ADD, &data).as_bool() { let _ = Shell_NotifyIconW(NIM_SETVERSION, &data); }
        }
    }

    pub(super) fn remove(&self) {
        // SAFETY: as above.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data()) };
    }

    pub(super) fn say(&self, title: &str, text: &str) {
        let mut data = self.data();
        (data.uFlags, data.dwInfoFlags) = (NIF_INFO, NIIF_USER | NIIF_RESPECT_QUIET_TIME | NIIF_NOSOUND);
        put(&mut data.szInfoTitle, title);
        put(&mut data.szInfo, text);
        // SAFETY: as above.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }
}
