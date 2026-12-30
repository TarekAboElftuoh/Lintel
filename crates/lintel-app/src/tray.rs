//! Lintel without its window: closing only hides it, and the icon beside the
//! clock brings it back or ends it. The native window lives on, so the drop
//! target, the clipboard and running transfers never notice.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::time::Duration;

use slint::{CloseRequestResponse, ComponentHandle};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use crate::drop::target::window_hwnd;
use crate::fibre::presence::{Cause, Presence};
use crate::raise::Call;
use crate::strings::tr;
use crate::{AppState, MainWindow, Screen, Tr};

const SUBCLASS: usize = 0x4C54;
const WM_TRAY: u32 = WM_APP + 0x0D50;
const ID: u32 = 1;
const ICON_ID: usize = 1;
const OPEN: usize = 1;
const QUIT: usize = 2;
/// The icon was chosen with the keyboard; the bindings lack this one.
const KEY_SELECT: u32 = NIN_SELECT | 1;

struct Tray {
    ui: slint::Weak<MainWindow>,
    hwnd: HWND,
    presence: Rc<Presence>,
    hidden: Cell<bool>,
    /// Said once: the window is gone, Lintel is not.
    told: Cell<bool>,
    /// The taskbar was started again and has forgotten the icon.
    reborn: u32,
}

thread_local! {
    static TRAY: RefCell<Option<Rc<Tray>>> = const { RefCell::new(None) };
}

fn tray() -> Option<Rc<Tray>> {
    TRAY.with(|slot| slot.borrow().clone())
}

/// Copies `text` into a fixed field, cut to fit and ended with a zero.
fn put(field: &mut [u16], text: &str) {
    let room = field.len().saturating_sub(1);
    let units: Vec<u16> = text.encode_utf16().take(room).collect();
    field[..units.len()].copy_from_slice(&units);
    field[units.len()..].fill(0);
}

impl Tray {
    fn arabic(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| ui.global::<Tr>().get_arabic())
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.hwnd, uID: ID, ..Default::default() }
    }

    fn add(&self) {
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

    fn remove(&self) {
        // SAFETY: as above.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data()) };
    }

    fn say(&self, title: &str, text: &str) {
        let mut data = self.data();
        (data.uFlags, data.dwInfoFlags) = (NIF_INFO, NIIF_USER | NIIF_RESPECT_QUIET_TIME | NIIF_NOSOUND);
        put(&mut data.szInfoTitle, title);
        put(&mut data.szInfo, text);
        // SAFETY: as above.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    fn hide(&self) {
        self.hidden.set(true);
        // SAFETY: this thread owns the window.
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        self.presence.set(Cause::Away, true);
        if !self.told.replace(true) { self.say("Lintel", &tr("tray.stays", self.arabic())); }
    }

    /// `front` is for a request of the user; otherwise the window only shows.
    fn show(&self, front: bool) {
        let hidden = self.hidden.replace(false);
        // SAFETY: this thread owns the window.
        unsafe {
            if front {
                let _ = ShowWindow(self.hwnd, if IsIconic(self.hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
                let _ = SetForegroundWindow(self.hwnd);
            } else {
                if hidden { let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); }
                let flash = FLASHWINFO {
                    cbSize: size_of::<FLASHWINFO>() as u32, hwnd: self.hwnd,
                    dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 3, dwTimeout: 0,
                };
                let _ = FlashWindowEx(&flash);
            }
            if hidden || front { self.presence.set(Cause::Away, IsIconic(self.hwnd).as_bool()); }
        }
    }

    fn menu(&self) {
        let arabic = self.arabic();
        let (open, quit) = (HSTRING::from(tr("tray.open", arabic)), HSTRING::from(tr("quit", arabic)));
        // SAFETY: the menu is made, shown and destroyed here, on the thread of
        // its window. Without the foreground it would not close on a click outside.
        let chosen = unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let _ = AppendMenuW(menu, MF_STRING, OPEN, &open);
            let _ = AppendMenuW(menu, MF_STRING, QUIT, &quit);
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            let _ = SetForegroundWindow(self.hwnd);
            let side = if arabic { TPM_LAYOUTRTL } else { TPM_LEFTALIGN };
            let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN | side, at.x, at.y, None, self.hwnd, None);
            let _ = DestroyMenu(menu);
            chosen.0 as usize
        };
        match chosen {
            OPEN => self.show(true),
            QUIT => quit_now(),
            _ => {}
        }
    }
}

fn transferring(ui: &MainWindow) -> bool {
    use Screen::{Active, Degraded, Stalled, Verifying, Waiting};
    matches!(ui.global::<AppState>().get_screen(), Waiting | Active | Degraded | Stalled | Verifying)
}

/// The way out: from the icon's menu and from Settings.
pub fn quit_now() {
    let Some(tray) = tray() else { let _ = slint::quit_event_loop(); return };
    let arabic = tray.arabic();
    if tray.ui.upgrade().is_some_and(|ui| transferring(&ui)) {
        let text = HSTRING::from(tr("quit.busy", arabic));
        let side = if arabic { MB_RTLREADING | MB_RIGHT } else { MB_OK };
        // SAFETY: a modal box owned by this thread's window.
        let answer = unsafe { MessageBoxW(Some(tray.hwnd), &text, w!("Lintel"), MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | side) };
        if answer != IDYES { return; }
    }
    tray.remove();
    let _ = slint::quit_event_loop();
}

/// What closing the window means: hide it, if the user lets Lintel stay, and
/// else what it always was. `None` leaves the decision to the caller.
pub fn closing(ui: &MainWindow) -> Option<CloseRequestResponse> {
    let app = ui.global::<AppState>();
    let stays = app.get_prefs_rev() != 0 && app.get_receive_background();
    let tray = tray().filter(|_| stays)?;
    tray.hide();
    Some(CloseRequestResponse::KeepWindowShown)
}

/// Before handing over to the Lintel that runs: Windows lets only the program
/// the user just started put another one in front.
pub fn allow_front() {
    // SAFETY: a plain call without pointers.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Answers what the runtime asked for. On the window's thread.
pub fn answer(calls: Vec<Call>) {
    let Some(tray) = tray() else { return };
    for call in calls {
        match call {
            Call::Show => tray.show(true),
            Call::Look if !tray.presence.seen() => tray.show(false),
            Call::Arrived(title) if !tray.presence.seen() => tray.say(&tr("tray.arrived", tray.arabic()), &title),
            _ => {}
        }
    }
}

/// Runs once the event loop has made the native window.
pub fn attach(ui: slint::Weak<MainWindow>, presence: Rc<Presence>) {
    slint::Timer::single_shot(Duration::from_millis(1), move || {
        let Some(window) = ui.upgrade() else { return };
        let Some(raw) = window_hwnd(window.window()) else { return attach(ui, presence) };
        let hwnd = HWND(raw as *mut c_void);
        // SAFETY: this thread owns the window; `proc` keeps no pointer of ours.
        let reborn = unsafe {
            let _ = SetWindowSubclass(hwnd, Some(proc), SUBCLASS, 0);
            RegisterWindowMessageW(w!("TaskbarCreated"))
        };
        let tray = Tray { ui, hwnd, presence, hidden: Cell::new(false), told: Cell::new(false), reborn };
        tray.add();
        TRAY.with(|slot| *slot.borrow_mut() = Some(Rc::new(tray)));
    });
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    match (msg, tray()) {
        (WM_TRAY, Some(tray)) => {
            match lp.0 as u32 & 0xFFFF {
                NIN_SELECT | KEY_SELECT | NIN_BALLOONUSERCLICK => tray.show(true),
                WM_CONTEXTMENU => tray.menu(),
                _ => {}
            }
            return LRESULT(0);
        }
        (_, Some(tray)) if msg == tray.reborn && msg != 0 => tray.add(),
        (WM_NCDESTROY, Some(tray)) => {
            tray.remove();
            TRAY.with(|slot| slot.borrow_mut().take());
            // SAFETY: the last message of this window.
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(proc), SUBCLASS) };
        }
        _ => {}
    }
    // SAFETY: passes on what this procedure was given.
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}
