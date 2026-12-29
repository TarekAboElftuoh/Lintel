//! What Windows says about who can see the window.

use std::cell::Cell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use slint::ComponentHandle;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetWindowRgnBox, RGN_ERROR};
use windows::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{Cause, Presence};
use crate::MainWindow;
use crate::drop::target::window_hwnd;

const SUBCLASS: usize = 0x4C50;
/// From the watching thread: look again.
const WM_LOOK: u32 = WM_APP + 0x0C50;
const WATCH: Duration = Duration::from_millis(250);
/// Far more windows than any desktop has; the order can change during a walk.
const MOST_WINDOWS: usize = 1024;

struct Watch {
    presence: Rc<Presence>,
    display: Cell<Option<HPOWERNOTIFY>>,
}

/// Runs once the event loop has made the native window.
pub fn attach(ui: slint::Weak<MainWindow>, presence: Rc<Presence>) {
    slint::Timer::single_shot(Duration::from_millis(1), move || {
        let Some(window) = ui.upgrade() else { return };
        let Some(raw) = window_hwnd(window.window()) else { return attach(ui, presence) };
        let hwnd = HWND(raw as *mut c_void);
        let data = Box::into_raw(Box::new(Watch { presence, display: Cell::new(None) }));
        // SAFETY: this thread owns the window. The box is freed by `proc` when
        // the window goes, or here when it was never handed over.
        unsafe {
            if !SetWindowSubclass(hwnd, Some(proc), SUBCLASS, data as usize).as_bool() {
                drop(Box::from_raw(data));
                return;
            }
            // Without one of these, that cause is never seen and drawing goes on.
            let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
            // Of this session, not of the console: a remote user sees the window
            // while the display at the machine is off.
            let display = RegisterPowerSettingNotification(
                HANDLE(hwnd.0), &GUID_SESSION_DISPLAY_STATUS, DEVICE_NOTIFY_WINDOW_HANDLE);
            (*data).display.set(display.ok());
        }
    });
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, data: usize) -> LRESULT {
    // SAFETY: `data` is the box from `attach`, alive until `WM_NCDESTROY`.
    let watch = unsafe { &*(data as *const Watch) };
    let presence = &watch.presence;
    match msg {
        WM_LOOK => {
            check(hwnd, presence, true);
            return LRESULT(0);
        }
        WM_SIZE => presence.set(Cause::Away, wp.0 as u32 == SIZE_MINIMIZED),
        WM_WTSSESSION_CHANGE => match wp.0 as u32 {
            WTS_SESSION_LOCK => presence.set(Cause::Locked, true),
            WTS_SESSION_UNLOCK => presence.set(Cause::Locked, false),
            _ => {}
        },
        WM_POWERBROADCAST if wp.0 as u32 == PBT_POWERSETTINGCHANGE && lp.0 != 0 => {
            // SAFETY: with this event the system passes such a struct.
            let setting = unsafe { &*(lp.0 as *const POWERBROADCAST_SETTING) };
            if setting.PowerSetting == GUID_SESSION_DISPLAY_STATUS {
                // 0 is off, 1 on, 2 dimmed.
                presence.set(Cause::Dark, setting.Data[0] == 0);
            }
        }
        // Clicked or under the pointer: a cause that never ended was wrong.
        // Clicking the taskbar also activates a window on its way down.
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 != WA_INACTIVE && wp.0 >> 16 == 0 => presence.touched(),
        WM_MOUSEMOVE if !presence.seen() => presence.touched(),
        WM_NCDESTROY => {
            // SAFETY: the last message of this window; nothing reads the box again.
            return unsafe {
                let _ = WTSUnRegisterSessionNotification(hwnd);
                if let Some(display) = watch.display.take() {
                    let _ = UnregisterPowerSettingNotification(display);
                }
                let result = DefSubclassProc(hwnd, msg, wp, lp);
                let _ = RemoveWindowSubclass(hwnd, Some(proc), SUBCLASS);
                drop(Box::from_raw(data as *mut Watch));
                result
            };
        }
        _ => {}
    }
    // SAFETY: passes on what this procedure was given.
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

/// Asks for the two causes that no message announces, now and then while the
/// window is seen.
pub fn look(ui: &MainWindow, presence: &Presence) {
    let Some(raw) = window_hwnd(ui.window()) else { return };
    check(HWND(raw as *mut c_void), presence, presence.cover_due(Instant::now()));
}

fn check(hwnd: HWND, presence: &Presence, cover: bool) {
    let away = cloaked(hwnd);
    let under = cover && covered(hwnd);
    presence.set(Cause::Cloaked, away);
    if cover {
        presence.set(Cause::Covered, under);
    }
    if away || under {
        watch(hwnd, presence);
    }
}

/// Waits for the end on a thread of its own. A timer here would wake the event
/// loop, and Slint may draw whenever that wakes.
fn watch(hwnd: HWND, presence: &Presence) {
    if presence.watched.swap(true, Ordering::Relaxed) {
        return;
    }
    let (raw, watched) = (hwnd.0 as isize, presence.watched.clone());
    let thread = std::thread::Builder::new().name("lintel-presence".into()).spawn(move || {
        let hwnd = HWND(raw as *mut c_void);
        // A window that is gone is neither, so this ends with it.
        while cloaked(hwnd) || covered(hwnd) {
            std::thread::sleep(WATCH);
        }
        watched.store(false, Ordering::Relaxed);
        // SAFETY: posting to a window that is gone only fails.
        let _ = unsafe { PostMessageW(Some(hwnd), WM_LOOK, WPARAM(0), LPARAM(0)) };
    });
    if thread.is_err() {
        // Nobody would notice the end: rather draw on.
        presence.watched.store(false, Ordering::Relaxed);
        presence.set(Cause::Cloaked, false);
        presence.set(Cause::Covered, false);
    }
}

fn cloaked(hwnd: HWND) -> bool {
    let mut why = 0u32;
    // SAFETY: a query into a live local of the size given.
    let asked = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut why).cast(), 4) };
    asked.is_ok() && why != 0
}

/// The window as it is seen, without its invisible resize edge.
fn bounds(hwnd: HWND) -> Option<RECT> {
    let mut area = RECT::default();
    // SAFETY: a query into a live local of the size given.
    unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut area).cast(), size_of::<RECT>() as u32)
    }
    .ok()
    .map(|()| area)
}

fn holds(outer: &RECT, inner: &RECT) -> bool {
    outer.left <= inner.left && outer.top <= inner.top && outer.right >= inner.right && outer.bottom >= inner.bottom
}

/// Whether one window that lets nothing through lies over all of this one. In
/// doubt it does not: a stopped picture in plain sight is worse than a few
/// frames for nobody.
fn covered(hwnd: HWND) -> bool {
    // SAFETY: queries only; a window that is gone meanwhile answers with nothing.
    unsafe {
        if GetForegroundWindow() == hwnd {
            return false;
        }
        let Some(mine) = bounds(hwnd) else { return false };
        let mut own = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut own));
        let mut above = hwnd;
        for _ in 0..MOST_WINDOWS {
            let Ok(next) = GetWindow(above, GW_HWNDPREV) else { return false };
            above = next;
            let mut owner = 0u32;
            GetWindowThreadProcessId(above, Some(&mut owner));
            if owner != own && opaque(above) && bounds(above).is_some_and(|area| holds(&area, &mine)) {
                return true;
            }
        }
    }
    false
}

fn opaque(hwnd: HWND) -> bool {
    // Each of these can let what is behind it show.
    let sheer = (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP).0;
    let mut cut = RECT::default();
    // SAFETY: queries only, as above.
    unsafe {
        IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & sheer == 0
            && GetWindowRgnBox(hwnd, &mut cut) == RGN_ERROR
            && !cloaked(hwnd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_window_over_every_edge_covers() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let mine = r(100, 100, 900, 700);
        assert!(holds(&r(0, 0, 1920, 1040), &mine) && holds(&mine, &mine));
        assert!(!holds(&r(0, 0, 899, 1040), &mine) && !holds(&r(101, 0, 1920, 1040), &mine));
    }
}
