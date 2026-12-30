//! Notices what changed in the window or in the runtime while the window is seen.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use lintel_app::drop::Run;
use lintel_app::fibre;
use lintel_app::fibre::presence::Presence;
use lintel_app::port::{Command, DeviceId, UiPort};
use lintel_app::{AppState, MainWindow, Sheet, update};
use slint::ComponentHandle;

/// Sheet and selection changes made in the UI, and new snapshots. It stops while
/// nobody can see the window: each time it wakes, Slint may draw.
pub fn observe(
    ui: &MainWindow, port: &Rc<RefCell<Box<dyn UiPort>>>, run: &Run, refresh: &Rc<impl Fn() + 'static>, presence: &Rc<Presence>,
) {
    let last_sheet = Rc::new(Cell::new(Sheet::None));
    let last_selected = Rc::new(RefCell::new(slint::SharedString::new()));
    let last_snapshot = Rc::new(RefCell::new(port.borrow().snapshot()));
    let poll = Rc::new(slint::Timer::default());
    poll.start(slint::TimerMode::Repeated, Duration::from_millis(250), {
        let (ui, port, run, refresh) = (ui.as_weak(), port.clone(), run.clone(), refresh.clone());
        let presence = presence.clone();
        move || {
            let Some(ui) = ui.upgrade() else { return };
            #[cfg(windows)]
            fibre::presence::look(&ui, &presence);
            if !presence.seen() { return; }
            let app = ui.global::<AppState>();
            let cur_sheet = app.get_sheet();
            if cur_sheet != last_sheet.get() {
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
    let refresh = refresh.clone();
    presence.on_change(move |seen| {
        if !seen {
            poll.stop();
            return;
        }
        poll.restart();
        refresh();
    });
}
