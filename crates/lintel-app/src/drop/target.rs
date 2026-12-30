//! Row D: Main-window `IDropTarget` lifecycle (blueprint 2.3, PoC fixes #3, #4).
//! Folders are passed on whole: the engine walks them and keeps their layout.

pub use super::ole::client_to_logical;
#[cfg(windows)]
pub use super::ole::{Registration, register_hwnd, window_hwnd};

#[cfg(not(windows))]
use super::Run;
#[cfg(not(windows))]
use crate::MainWindow;
#[cfg(not(windows))]
use crate::scene::SharedScene;

#[cfg(windows)]
mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::Duration;

    use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode};

    use super::{Registration, register_hwnd, window_hwnd};
    use crate::drop::{Run, handle, takes_drops};
    use crate::scene::SharedScene;
    use crate::{AppState, MainWindow};

    /// Owns the registration and polling timer; revokes before the HWND dies.
    pub struct Guard {
        reg: Rc<RefCell<Option<Registration>>>,
        _timer: Rc<Timer>,
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            self._timer.stop();
            if let Some(mut reg) = self.reg.borrow_mut().take() {
                reg.revoke();
            }
        }
    }

    /// Closing the app ends a running transfer, so the first attempt only arms
    /// the close button. Also for Alt+F4 and the taskbar.
    fn may_close(win: &MainWindow) -> bool {
        use crate::Screen::{Active, Degraded, Stalled, Verifying, Waiting};
        let app = win.global::<AppState>();
        if !matches!(app.get_screen(), Waiting | Active | Degraded | Stalled | Verifying) {
            return true;
        }
        if !app.get_close_armed() {
            app.set_close_settled(false);
            app.set_close_armed(true);
        }
        app.get_close_settled()
    }

    /// Registers `IDropTarget` as soon as `winit_window()` resolves (PoC fix #3),
    /// revokes before HWND teardown (PoC fix #4), and keeps winit's fallback if
    /// registration fails.
    pub fn attach(ui: slint::Weak<MainWindow>, scene: SharedScene, run: Run) -> Guard {
        let reg: Rc<RefCell<Option<Registration>>> = Rc::new(RefCell::new(None));
        let timer = Rc::new(Timer::default());

        let try_attach = {
            let (ui, scene, run, reg) = (ui.clone(), scene.clone(), run.clone(), reg.clone());
            move || -> bool {
                if reg.borrow().is_some() {
                    return true;
                }
                let Some(win) = ui.upgrade() else { return true };
                let Some(hwnd) = window_hwnd(win.window()) else {
                    return false;
                };
                let ui_accept = ui.clone();
                let ui_ev = ui.clone();
                let scene_ev = scene.clone();
                let run_ev = run.clone();
                match register_hwnd(
                    hwnd,
                    move || {
                        ui_accept
                            .upgrade()
                            .is_some_and(|u| takes_drops(u.global::<AppState>().get_sheet()))
                    },
                    move |event| handle(&ui_ev, &scene_ev, &run_ev, event),
                ) {
                    Ok(registration) => {
                        *reg.borrow_mut() = Some(registration);
                    }
                    Err(err) => {
                        eprintln!("IDropTarget unavailable ({err}); keeping winit fallback");
                    }
                }
                let (ui, reg) = (ui.clone(), reg.clone());
                win.window().on_close_requested(move || {
                    let Some(win) = ui.upgrade() else { return CloseRequestResponse::HideWindow };
                    if let Some(answer) = crate::tray::closing(&win) { return answer; }
                    if !may_close(&win) { return CloseRequestResponse::KeepWindowShown; }
                    if let Some(mut r) = reg.borrow_mut().take() {
                        r.revoke();
                    }
                    CloseRequestResponse::HideWindow
                });
                true
            }
        };

        if !try_attach() {
            let tries = Cell::new(0u16);
            let timer_stop = timer.clone();
            timer.start(TimerMode::Repeated, Duration::from_millis(16), move || {
                tries.set(tries.get() + 1);
                if try_attach() || tries.get() >= 300 {
                    timer_stop.stop();
                }
            });
        }
        Guard { reg, _timer: timer }
    }
}

#[cfg(windows)]
pub use imp::{Guard, attach};

#[cfg(not(windows))]
pub struct Guard;

#[cfg(not(windows))]
pub fn attach(_ui: slint::Weak<MainWindow>, _scene: SharedScene, _run: Run) -> Guard {
    Guard
}
