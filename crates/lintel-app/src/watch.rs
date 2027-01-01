//! Notices what changed in the window or in the runtime while the window is seen.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use lintel_app::drop::Run;
use lintel_app::fibre;
use lintel_app::fibre::presence::Presence;
use lintel_app::port::{Command, DeviceId, UiPort};
use lintel_app::{AppState, MainWindow, Sheet, Theme, update};
use slint::ComponentHandle;

/// Sheet and selection changes made in the UI, and new snapshots. It stops while
/// nobody can see the window: each time it wakes, Slint may draw. Only the first
/// report is taken in any case: closing a window that was never seen has to know
/// whether Lintel stays.
pub fn observe(
    ui: &MainWindow, port: &Rc<RefCell<Box<dyn UiPort>>>, run: &Run, refresh: &Rc<impl Fn() + 'static>, presence: &Rc<Presence>,
) {
    let last_sheet = Rc::new(Cell::new(Sheet::None));
    let last_selected = Rc::new(RefCell::new(slint::SharedString::new()));
    let last_snapshot = Rc::new(RefCell::new(port.borrow().snapshot()));
    let poll = Rc::new(slint::Timer::default());
    poll.start(slint::TimerMode::Repeated, Duration::from_millis(250), {
        let (ui, port, run, refresh) = (ui.as_weak(), port.clone(), run.clone(), refresh.clone());
        let (presence, own) = (presence.clone(), Rc::downgrade(&poll));
        move || {
            let Some(ui) = ui.upgrade() else { return };
            #[cfg(windows)]
            fibre::presence::look(&ui, &presence);
            let app = ui.global::<AppState>();
            if !presence.seen() {
                if app.get_prefs_rev() == 0 { refresh(); }
                if app.get_prefs_rev() != 0 && let Some(poll) = own.upgrade() { poll.stop(); }
                return;
            }
            let (theme, still) = (ui.global::<Theme>(), fibre::query_reduced_motion());
            if theme.get_still() != still {
                theme.set_still(still);
                ui.window().request_redraw();
            }
            let cur_sheet = app.get_sheet();
            // What a closed sheet shows must not change while it is still leaving.
            if cur_sheet != last_sheet.get() && !app.get_leaving() {
                if last_sheet.replace(cur_sheet) == Sheet::Settings { update::left(); }
                run(Command::SheetChanged(cur_sheet));
            }
            let cur_sel = app.get_selected_id();
            if cur_sel != *last_selected.borrow() {
                *last_selected.borrow_mut() = cur_sel.clone();
                run(Command::SelectDevice(DeviceId::parse(&cur_sel)));
            }
            let latest = port.borrow().snapshot();
            if *last_snapshot.borrow() != latest {
                *last_snapshot.borrow_mut() = latest;
                refresh();
            }
        }
    });
    let (ui, refresh) = (ui.as_weak(), refresh.clone());
    presence.on_change(move |seen| {
        if !seen {
            if ui.upgrade().is_none_or(|ui| ui.global::<AppState>().get_prefs_rev() != 0) { poll.stop(); }
            return;
        }
        poll.restart();
        refresh();
    });
}
