//! The window without a system title bar. winit already gives the whole frame
//! to the content; this answers what Windows asks about the bar drawn there:
//! which part resizes, which part drags, and where the maximize button is, so
//! that Aero Snap, Snap Layouts, double-click and the system menu all work.

use std::cell::Cell;
use std::time::Duration;

use slint::ComponentHandle;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::drop::target::window_hwnd;
use crate::{AppState, MainWindow, Theme};

/// Width of one of the three buttons, as Windows draws them. `topbar.slint`
/// draws the same.
const BUTTON: f32 = 46.0;
/// How far inside the edge a drag resizes.
const EDGE: f32 = 6.0;
const CORNER: f32 = 14.0;
const SUBCLASS: usize = 0x4C49;

struct Chrome {
    ui: slint::Weak<MainWindow>,
    pressed: Cell<bool>,
}

/// What is at `(x, y)` in a window of `size`, all in logical pixels. `nav` is
/// where the bar's own controls end.
fn hit(x: f32, y: f32, size: (f32, f32), maximized: bool, bar: f32, nav: f32) -> u32 {
    let (w, h) = size;
    if !maximized {
        let near = if x.min(w - x) < EDGE || y.min(h - y) < EDGE { CORNER } else { 0.0 };
        let (left, right, top, bottom) = (x < near, w - x <= near, y < near, h - y <= near);
        match (left, right, top, bottom) {
            (true, _, true, _) => return HTTOPLEFT,
            (_, true, true, _) => return HTTOPRIGHT,
            (true, _, _, true) => return HTBOTTOMLEFT,
            (_, true, _, true) => return HTBOTTOMRIGHT,
            _ if x < EDGE => return HTLEFT,
            _ if w - x <= EDGE => return HTRIGHT,
            _ if y < EDGE => return HTTOP,
            _ if h - y <= EDGE => return HTBOTTOM,
            _ => {}
        }
    }
    if y >= bar || x < nav {
        return HTCLIENT;
    }
    match ((w - x) / BUTTON) as i32 {
        1 => HTMAXBUTTON,
        0 | 2 => HTCLIENT,
        _ => HTCAPTION,
    }
}

/// Runs once the event loop has made the native window.
pub fn attach(ui: slint::Weak<MainWindow>) {
    slint::Timer::single_shot(Duration::from_millis(1), move || {
        let Some(window) = ui.upgrade() else { return };
        let Some(raw) = window_hwnd(window.window()) else { return attach(ui) };
        let chrome = Box::new(Chrome { ui: ui.clone(), pressed: Cell::new(false) });
        let hwnd = HWND(raw as *mut std::ffi::c_void);
        frame(hwnd);
        // SAFETY: this thread owns the window. The box is freed by `proc` when
        // the window goes, or here when it was never handed over.
        unsafe {
            let data = Box::into_raw(chrome);
            if !SetWindowSubclass(hwnd, Some(proc), SUBCLASS, data as usize).as_bool() {
                drop(Box::from_raw(data));
            }
        }
        window.global::<AppState>().on_window_command(move |which| {
            let command = match which {
                0 => SC_MINIMIZE,
                1 => return toggle(hwnd),
                _ => SC_CLOSE,
            };
            system(hwnd, command);
        });
    });
}

/// The system's own shadow and round corners, and an edge in `hairline`.
/// Windows 10 knows neither of the two attributes, and stays square.
fn frame(hwnd: HWND) {
    let (edge, corners) = (0x002D_2B1C_u32, DWMWCP_ROUND);
    // SAFETY: each value lives through its call, with its own size.
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cyTopHeight: 1, ..Default::default() });
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corners).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const edge).cast(), 4);
        let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags);
    }
}

fn system(hwnd: HWND, command: u32) {
    // SAFETY: posting to a window that is gone only fails.
    let _ = unsafe { PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0)) };
}

fn toggle(hwnd: HWND) {
    system(hwnd, if unsafe { IsZoomed(hwnd) }.as_bool() { SC_RESTORE } else { SC_MAXIMIZE });
}

impl Chrome {
    fn state(&self, set: impl FnOnce(AppState<'_>)) {
        if let Some(ui) = self.ui.upgrade() { set(ui.global::<AppState>()); }
    }

    fn at(&self, hwnd: HWND, lp: LPARAM) -> Option<u32> {
        let mut at = POINT { x: i32::from(lp.0 as i16), y: i32::from((lp.0 >> 16) as i16) };
        let mut area = RECT::default();
        // SAFETY: plain queries about this thread's live window.
        let (scale, maximized) = unsafe {
            if !ScreenToClient(hwnd, &mut at).as_bool() || GetClientRect(hwnd, &mut area).is_err() { return None; }
            (GetDpiForWindow(hwnd) as f32 / 96.0, IsZoomed(hwnd).as_bool())
        };
        let ui = self.ui.upgrade()?;
        let size = (area.right as f32 / scale, area.bottom as f32 / scale);
        let (bar, nav) = (ui.global::<Theme>().get_bar(), ui.global::<AppState>().get_nav_end());
        Some(hit(at.x as f32 / scale, at.y as f32 / scale, size, maximized, bar, nav))
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, data: usize) -> LRESULT {
    // SAFETY: `data` is the box from `attach`, alive until `WM_NCDESTROY`.
    let chrome = unsafe { &*(data as *const Chrome) };
    let on_max = wp.0 as u32 == HTMAXBUTTON;
    let pass = || unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    match msg {
        WM_NCHITTEST => chrome.at(hwnd, lp).map_or_else(pass, |zone| LRESULT(zone as isize)),
        // The system owns the mouse over this button, so its looks and its
        // click are done here instead of in the UI.
        WM_NCMOUSEMOVE => {
            chrome.state(|s| s.set_max_hover(on_max));
            let mut leave = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = unsafe { TrackMouseEvent(&mut leave) };
            pass()
        }
        WM_NCMOUSELEAVE | WM_MOUSEMOVE | WM_MOUSELEAVE => {
            chrome.pressed.set(false);
            chrome.state(|s| if s.get_max_hover() { s.set_max_hover(false) });
            pass()
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if on_max => {
            chrome.pressed.set(true);
            LRESULT(0)
        }
        WM_NCLBUTTONUP if on_max => {
            if chrome.pressed.replace(false) { toggle(hwnd); }
            LRESULT(0)
        }
        WM_SIZE => {
            chrome.state(|s| s.set_maximized(wp.0 as u32 == SIZE_MAXIMIZED));
            pass()
        }
        WM_NCDESTROY => {
            let result = pass();
            // SAFETY: the last message of this window; nothing reads the box again.
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(proc), SUBCLASS);
                drop(Box::from_raw(data as *mut Chrome));
            }
            result
        }
        _ => pass(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_drags_its_buttons_click_and_the_edges_resize() {
        let at = |x: f32, y: f32| hit(x, y, (1100.0, 720.0), false, 44.0, 320.0);
        assert_eq!(at(500.0, 20.0), HTCAPTION);
        assert_eq!(at(200.0, 20.0), HTCLIENT, "the bar's own controls");
        assert_eq!([at(975.0, 20.0), at(1031.0, 20.0), at(1080.0, 20.0)], [HTCLIENT, HTMAXBUTTON, HTCLIENT]);
        assert_eq!(at(961.0, 20.0), HTCAPTION, "just before the buttons");
        assert_eq!(at(500.0, 300.0), HTCLIENT);
        assert_eq!([at(2.0, 300.0), at(1099.0, 300.0), at(500.0, 2.0), at(500.0, 719.0)], [HTLEFT, HTRIGHT, HTTOP, HTBOTTOM]);
        assert_eq!([at(3.0, 10.0), at(1090.0, 2.0), at(2.0, 712.0), at(1099.0, 712.0)],
            [HTTOPLEFT, HTTOPRIGHT, HTBOTTOMLEFT, HTBOTTOMRIGHT]);
        // Maximized, the corner belongs to the close button.
        let full = |x: f32, y: f32| hit(x, y, (1920.0, 1040.0), true, 44.0, 320.0);
        assert_eq!([full(1919.0, 0.0), full(0.0, 0.0), full(900.0, 0.0)], [HTCLIENT, HTCLIENT, HTCAPTION]);
    }
}
