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
use crate::strings::tr;
use crate::{AppState, MainWindow, Sheet, Tr};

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
    Paired { row: usize, peer_key: [u8; 32] },
    Unpaired { row: usize },
    Tray,
}

/// Pure drop routing decision (blueprint 2.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropAction {
    Refused,
    SendTo { peer_key: [u8; 32], payload: Payload },
    PairThenHold { row: usize, payload: Payload },
    QueueTray { payload: Payload },
}

/// Decides how a drop should be routed:
/// - Sheet open or empty payload -> refused.
/// - Paired device -> add payload and send immediately.
/// - Unpaired device -> keep payload in tray and start pairing (NOT send).
/// - Anywhere else -> queue payload to tray.
pub fn route_drop(sheet_open: bool, target: TargetKind, payload: Payload) -> DropAction {
    if sheet_open || payload.is_empty() {
        return DropAction::Refused;
    }
    match target {
        TargetKind::Paired { peer_key, .. } => DropAction::SendTo { peer_key, payload },
        TargetKind::Unpaired { row } => DropAction::PairThenHold { row, payload },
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
        Some(peer_key) if device.paired => TargetKind::Paired { row, peer_key },
        _ if device.paired => TargetKind::Tray,
        _ => TargetKind::Unpaired { row },
    }
}

/// Aim, gather, headline copy, and commands for one drop event.
pub fn handle(ui: &slint::Weak<MainWindow>, scene: &SharedScene, run: &Run, event: DropEvent) {
    let Some(ui) = ui.upgrade() else { return };
    let app = ui.global::<AppState>();
    if app.get_sheet() != Sheet::None {
        return;
    }
    let arabic = ui.global::<Tr>().get_arabic();

    match event {
        DropEvent::Over { x, y } => {
            scene.borrow_mut().gather = Some((x, y));
            let target = target_at(&ui, scene, x, y);
            let (aimed, headline) = match target {
                TargetKind::Paired { row, .. } => (row as i32, "drop.paired"),
                TargetKind::Unpaired { row } => (row as i32, "drop.unpaired"),
                TargetKind::Tray => (-1, "state.held"),
            };
            app.set_aimed_device(aimed);
            run(Command::Hold(true));
            app.set_headline(tr(headline, arabic).into());
        }
        DropEvent::Leave => {
            scene.borrow_mut().gather = None;
            app.set_aimed_device(-1);
            run(Command::Hold(false));
        }
        DropEvent::Drop { x, y, payload } => {
            let target = target_at(&ui, scene, x, y);
            deliver(&ui, scene, run, target, payload);
        }
    }
}

/// Routes a payload to a target resolved at the moment of the drop.
pub fn deliver(ui: &MainWindow, scene: &SharedScene, run: &Run, target: TargetKind, payload: Payload) {
    let app = ui.global::<AppState>();
    scene.borrow_mut().gather = None;
    app.set_aimed_device(-1);
    run(Command::Hold(false));

    let row_id = |row: usize| app.get_devices().row_data(row).map(|d| d.id);
    match route_drop(app.get_sheet() != Sheet::None, target, payload) {
        DropAction::Refused => {}
        DropAction::SendTo { peer_key, payload } => {
            app.set_selected_id(DeviceId::Paired(peer_key).encode().into());
            scene.borrow_mut().wave_all();
            run(Command::SendTo { peer_key, payload });
        }
        DropAction::PairThenHold { row, payload } => {
            if let Some(id) = row_id(row) {
                app.set_selected_id(id);
            }
            scene.borrow_mut().wave_all();
            deliver_payload(run, payload);
            app.set_sheet(Sheet::Connect);
        }
        DropAction::QueueTray { payload } => {
            scene.borrow_mut().wave_all();
            deliver_payload(run, payload);
        }
    }
}

fn deliver_payload(run: &Run, payload: Payload) {
    run(payload.into_command());
}

impl Payload {
    pub(crate) fn into_command(self) -> Command {
        match self {
            Payload::Files(paths) => Command::AddFiles(paths),
            Payload::Text(text) => Command::AddText(text),
        }
    }
}
