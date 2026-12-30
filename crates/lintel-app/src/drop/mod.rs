//! Row D: the OLE `IDropTarget` bridge, the send browser, and the
//! floating mini-target (blueprint 2.3, 2.4).

pub mod browse;
pub mod browser;
pub mod data;
pub mod mini;
pub mod ole;
pub mod target;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use slint::{ComponentHandle, Model};

pub use data::Payload;
pub use target::{Guard, attach};

use crate::port::{Command, DeviceId};
use crate::scene::SharedScene;
use crate::{AppState, MainWindow, Sheet};

pub type Run = Rc<dyn Fn(Command)>;

/// Delivered on the UI thread. Positions are logical window pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum DropEvent {
    Over { x: f32, y: f32 },
    Leave,
    Drop { x: f32, y: f32, payload: Payload },
}

/// Classification of the drop location for routing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Paired { peer_key: [u8; 32] },
    Tray,
}

/// Pure drop routing decision (blueprint 2.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropAction {
    Refused,
    SendTo { peer_key: [u8; 32], payload: Payload },
    QueueTray { payload: Payload },
}

/// Decides how a drop should be routed:
/// - Sheet open or empty payload -> refused.
/// - Paired device -> add payload and send immediately.
/// - Anywhere else -> queue payload to tray.
pub fn route_drop(sheet_open: bool, target: TargetKind, payload: Payload) -> DropAction {
    if sheet_open || payload.is_empty() {
        return DropAction::Refused;
    }
    match target {
        TargetKind::Paired { peer_key } => DropAction::SendTo { peer_key, payload },
        TargetKind::Tray => DropAction::QueueTray { payload },
    }
}

/// The device under `(x, y)` right now, named by identity. A rectangle left
/// over from a row that no longer exists counts as the tray.
pub fn target_at(ui: &MainWindow, scene: &SharedScene, x: f32, y: f32) -> TargetKind {
    let Some(row) = scene.borrow().device_at(x, y) else {
        return TargetKind::Tray;
    };
    let Some(device) = ui.global::<AppState>().get_devices().row_data(row) else {
        return TargetKind::Tray;
    };
    match DeviceId::paired_key(&device.id) {
        Some(peer_key) if device.paired => TargetKind::Paired { peer_key },
        _ => TargetKind::Tray,
    }
}

/// The stage takes drops, and so does the sheet for browsers, which offers them.
pub fn takes_drops(sheet: Sheet) -> bool {
    matches!(sheet, Sheet::None | Sheet::Portal)
}

/// Only a drop does anything. Dragging over the window changes nothing on
/// screen: the system's own drag cursor already says that files are welcome.
pub fn handle(ui: &slint::Weak<MainWindow>, scene: &SharedScene, run: &Run, event: DropEvent) {
    let (Some(ui), DropEvent::Drop { x, y, payload }) = (ui.upgrade(), event) else { return };
    let target = target_at(&ui, scene, x, y);
    deliver(&ui, run, target, payload);
}

/// Routes a payload to a target resolved at the moment of the drop.
pub fn deliver(ui: &MainWindow, run: &Run, target: TargetKind, payload: Payload) {
    let app = ui.global::<AppState>();
    let sheet = app.get_sheet();
    // A device behind the sheet cannot be aimed at.
    let target = if sheet == Sheet::None { target } else { TargetKind::Tray };
    match route_drop(!takes_drops(sheet), target, payload) {
        DropAction::Refused => {}
        DropAction::SendTo { peer_key, payload } => {
            app.set_selected_id(DeviceId::Paired(peer_key).encode().into());
            run(Command::SendTo { peer_key, payload });
        }
        DropAction::QueueTray { payload } => run(payload.into_command()),
    }
}

impl Payload {
    pub(crate) fn into_command(self) -> Command {
        match self {
            Payload::Files(paths) => Command::AddFiles(paths),
            Payload::Text(text) => Command::AddText(text),
        }
    }
}
