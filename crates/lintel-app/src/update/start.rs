//! The first moments of a version: once its window and vault are open it says
//! so, remembers its build number, and clears what the swap left.

use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use lintel_update::installed_build;
use slint::{ComponentHandle, Timer, TimerMode};

use super::health;
use super::stage::Slots;
use crate::MainWindow;
use crate::port::{Alert, UiModel};

const FILE: &str = "update.json";

/// The newest build that ever ran well with this data folder, 0 if unknown.
pub(super) fn highest(data: &Path) -> u64 {
    let read = || serde_json::from_slice::<serde_json::Value>(&fs::read(data.join(FILE)).ok()?).ok()?.get("highest")?.as_u64();
    read().unwrap_or(0)
}

pub(super) fn remember(data: &Path, build: u64) {
    if build <= highest(data) { return; }
    let tmp = data.join("update.json.tmp");
    let text = serde_json::json!({ "highest": build }).to_string();
    // Not written is no harm: the installed build is a floor by itself.
    if fs::write(&tmp, text).is_ok() { let _ = fs::rename(&tmp, data.join(FILE)); }
}

/// `None` while nothing is known yet; an unreadable vault never counts as well.
pub(super) fn well(model: &UiModel) -> Option<bool> {
    let live = model.live.as_ref()?;
    Some(!matches!(live.alert, Some(Alert::VaultUnreadable(_))))
}

/// Looks until the first answer is there, also while the window is covered.
pub fn watch(ui: &MainWindow, data: &Path, token: Option<String>, model: impl Fn() -> UiModel + 'static) {
    let (weak, data, timer) = (ui.as_weak(), data.to_path_buf(), Rc::new(Timer::default()));
    let own = timer.clone();
    timer.start(TimerMode::Repeated, Duration::from_millis(200), move || {
        let open = weak.upgrade().is_some_and(|ui| ui.window().is_visible());
        let Some(well) = well(&model()).filter(|_| open) else { return };
        own.stop();
        if !well { return; }
        let (data, token) = (data.clone(), token.clone());
        std::thread::spawn(move || {
            // Only a version that the guard has heard may clear the old one.
            if token.is_some_and(|token| !health::report(&token)) { return; }
            remember(&data, installed_build());
            if let Ok(exe) = std::env::current_exe() { Slots::of(&exe).clean(); }
        });
    });
}
