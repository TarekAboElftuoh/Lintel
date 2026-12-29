//! Row D: Docked floating mini-target (blueprint 2.4, U6).
//! Strictly OFF by default (`ENABLED_BY_DEFAULT = false`); offered once after
//! the first successful drag, and toggleable from settings.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use slint::{ComponentHandle, Model};

use crate::drop::{DropEvent, Payload, Run};
use crate::port::{Command, DeviceId};
use crate::{AppState, DeviceInfo, MainWindow, MiniTarget, Theme, Tr};

/// Per U6: floating mini-target is strictly OFF by default.
pub const ENABLED_BY_DEFAULT: bool = false;

/// Row height in logical pixels (blueprint 2.4).
pub const ROW_HEIGHT: f32 = 56.0;
/// Maximum number of paired online devices shown in the mini-target.
pub const MAX_MINI_DEVICES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MiniRow {
    Device(usize),
    AddToTray,
}

/// Hit-tests a logical `y` coordinate inside the expanded `MiniTarget` against
/// `0..device_count` paired device rows (56 px each) plus the "Add to tray" row.
pub fn mini_row_at(y: f32, device_count: usize) -> Option<MiniRow> {
    if y < 0.0 {
        return None;
    }
    let clamped = device_count.min(MAX_MINI_DEVICES);
    let idx = (y / ROW_HEIGHT).floor() as usize;
    if idx < clamped {
        Some(MiniRow::Device(idx))
    } else if idx == clamped {
        Some(MiniRow::AddToTray)
    } else {
        None
    }
}

/// The command for a drop at `y`: send to the peer named by the row under the
/// pointer, or else just queue the payload.
pub fn mini_command(y: f32, devices: &[DeviceInfo], payload: Payload) -> Command {
    if let Some(MiniRow::Device(i)) = mini_row_at(y, devices.len())
        && let Some(peer_key) = devices.get(i).and_then(|d| DeviceId::paired_key(&d.id))
    {
        return Command::SendTo { peer_key, payload };
    }
    payload.into_command()
}

/// Tracks U6 state (off by default, offered once after first successful drag)
/// and owns the optional `MiniTarget` window when enabled.
pub struct MiniController {
    enabled: Cell<bool>,
    offered: Cell<bool>,
    window: RefCell<Option<MiniWindow>>,
}

struct MiniWindow {
    ui: MiniTarget,
    #[cfg(windows)]
    _reg: Option<crate::drop::target::Registration>,
}

impl Default for MiniController {
    fn default() -> Self {
        Self {
            enabled: Cell::new(ENABLED_BY_DEFAULT),
            offered: Cell::new(false),
            window: RefCell::new(None),
        }
    }
}

impl MiniController {
    pub fn is_enabled(&self) -> bool {
        self.enabled.get()
    }

    /// Marks the first successful drag and returns `true` only the first time
    /// so the UI can offer enabling the mini-target once (U6).
    pub fn note_first_drag(&self) -> bool {
        if self.offered.get() || self.enabled.get() {
            return false;
        }
        self.offered.set(true);
        true
    }

    pub fn set_enabled(&self, enable: bool, main: &slint::Weak<MainWindow>, run: &Run) {
        self.enabled.set(enable);
        if !enable {
            if let Some(win) = self.window.borrow_mut().take() {
                let _ = win.ui.hide();
            }
            return;
        }
        if self.window.borrow().is_some() {
            return;
        }
        if let Some(win) = create_window(main, run) {
            *self.window.borrow_mut() = Some(win);
        }
    }

    pub fn sync_from_main(&self, main: &MainWindow) {
        let Some(ref win) = *self.window.borrow() else {
            return;
        };
        let app = main.global::<AppState>();
        let paired: Vec<DeviceInfo> = (0..app.get_devices().row_count())
            .filter_map(|i| app.get_devices().row_data(i))
            .filter(|d| d.paired)
            .take(MAX_MINI_DEVICES)
            .collect();
        win.ui
            .set_devices(slint::ModelRc::from(Rc::new(slint::VecModel::from(paired))));
        win.ui
            .global::<Theme>()
            .set_rtl(main.global::<Theme>().get_rtl());
        win.ui
            .global::<Tr>()
            .set_arabic(main.global::<Tr>().get_arabic());
    }
}

fn create_window(main: &slint::Weak<MainWindow>, run: &Run) -> Option<MiniWindow> {
    let ui = MiniTarget::new().ok()?;
    ui.global::<Tr>()
        .on_lookup(|key, arabic| crate::strings::tr(&key, arabic).into());
    if let Some(m) = main.upgrade() {
        let app = m.global::<AppState>();
        let paired: Vec<DeviceInfo> = (0..app.get_devices().row_count())
            .filter_map(|i| app.get_devices().row_data(i))
            .filter(|d| d.paired)
            .take(MAX_MINI_DEVICES)
            .collect();
        ui.set_devices(slint::ModelRc::from(Rc::new(slint::VecModel::from(paired))));
    }
    let _ = ui.show();

    #[cfg(windows)]
    let reg = attach_win32_mini(&ui, run.clone());

    Some(MiniWindow {
        ui,
        #[cfg(windows)]
        _reg: reg,
    })
}

#[cfg(windows)]
fn attach_win32_mini(ui: &MiniTarget, run: Run) -> Option<crate::drop::target::Registration> {
    use std::time::Duration;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetSystemMetrics, GetWindowLongPtrW, HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    };

    let hwnd_raw = crate::drop::target::window_hwnd(ui.window())?;
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    // SAFETY: `hwnd` is the live `MiniTarget` window; applies blueprint 2.4
    // non-activating topmost tool-window styles and docks to the screen edge.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let flags = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST).0 as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | flags);
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            (screen_w - 12).max(0),
            (screen_h / 2 - 48).max(0),
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }

    let weak = ui.as_weak();
    let timer = Rc::new(slint::Timer::default());
    let timer_ev = timer.clone();
    crate::drop::target::register_hwnd(
        hwnd_raw,
        || true,
        move |event| {
            let Some(u) = weak.upgrade() else { return };
            let count = u.get_devices().row_count();
            match event {
                DropEvent::Over { y, .. } => {
                    timer_ev.stop();
                    u.set_expanded(true);
                    let row = mini_row_at(y, count).map_or(-1, |r| match r {
                        MiniRow::Device(i) => i as i32,
                        MiniRow::AddToTray => count as i32,
                    });
                    u.set_aimed_row(row);
                }
                DropEvent::Leave => {
                    u.set_aimed_row(-1);
                    let u_weak = u.as_weak();
                    timer_ev.start(
                        slint::TimerMode::SingleShot,
                        Duration::from_millis(400),
                        move || {
                            if let Some(u) = u_weak.upgrade() {
                                u.set_expanded(false);
                            }
                        },
                    );
                }
                DropEvent::Drop { y, payload, .. } => {
                    timer_ev.stop();
                    u.set_aimed_row(-1);
                    u.set_expanded(false);
                    let devices: Vec<DeviceInfo> = u.get_devices().iter().collect();
                    run(mini_command(y, &devices, payload));
                }
            }
        },
    )
    .ok()
}
