//! UI command dispatch. Every peer, prompt and request is named by the command.

use std::path::{Path, PathBuf};

use crate::drop::Payload;
use crate::drop::data::tree_size;
use crate::port::{Command, DeviceId, State};
use crate::Sheet;
use crate::raise;
use crate::runtime::actor::{RuntimeActor, TraySource};

pub(crate) fn items(payload: Payload) -> Vec<TraySource> {
    match payload {
        Payload::Files(paths) => paths.into_iter().map(|path| {
            let meta = std::fs::metadata(&path).ok();
            let folder = meta.as_ref().is_some_and(|m| m.is_dir());
            // A folder's own length means nothing; `measure` counts what it holds.
            let bytes = meta.filter(|_| !folder).map_or(0, |m| m.len());
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
            TraySource::File(path, name, bytes, folder)
        }).collect(),
        Payload::Text(text) => {
            let (bytes, preview) = (text.len() as u64, text.chars().take(36).collect());
            vec![TraySource::Text(text, preview, bytes)]
        }
    }
}

impl RuntimeActor {
    pub(crate) async fn on_command(&mut self, cmd: Command) {
        match cmd {
            Command::Hold(held) => match (held, self.model.state) {
                (true, State::Idle) => self.model.state = State::Held,
                (false, State::Held) => self.model.state = State::Idle,
                _ => {}
            },
            Command::AddFiles(paths) => { self.add_files(paths); self.sync_offered().await; }
            Command::Handoff(paths) => self.take_handoff(paths).await,
            Command::AddText(text) => self.tray.extend(items(Payload::Text(text))),
            Command::SendTo { peer_key, payload } => self.send_to(peer_key, items(payload)).await,
            Command::RemoveItem(idx) if idx < self.tray.len() => { self.tray.remove(idx); self.sync_offered().await; }
            Command::RemoveItem(_) => {}
            Command::SelectDevice(id) => {
                self.selected = id;
                if matches!(self.selected, Some(DeviceId::Paired(_))) { self.lanes.nudge(); self.dial_lanes(); }
            }
            Command::SheetChanged(sheet) => self.on_sheet_changed(sheet).await,
            Command::PairWith { nearby_id } => self.pair_with(nearby_id),
            Command::NewQr if self.portal.is_running() => self.renew_portal().await,
            Command::NewQr if self.active_sheet == Sheet::Portal => self.open_room(),
            Command::NewQr => self.refresh_qr(),
            Command::OwnNetwork(on) => self.own_network(on),
            Command::Send { peer_key } => { self.lanes.nudge(); self.dial_lanes(); self.start_send(peer_key).await; }
            Command::PauseToggle => self.toggle_pause().await,
            Command::Abort => self.abort_active().await,
            Command::Accept { peer_key, transfer_id, conflict } => {
                self.answer_offer(peer_key, transfer_id, Some(conflict)).await;
            }
            Command::Decline { peer_key, transfer_id } => {
                self.answer_offer(peer_key, transfer_id, None).await;
            }
            Command::SasAnswer { attempt_id, matched } => self.answer_sas(attempt_id, matched),
            Command::PortalAnswer { request_id, allow } => self.portal.answer(request_id, allow),
            Command::ReceiveSettings { trusted, background, clipboard, skip } => self.change_prefs(|prefs| {
                (prefs.trusted, prefs.background) = (trusted, background);
                (prefs.clipboard, prefs.skip) = (clipboard, skip);
            }),
            Command::Language { arabic } => self.change_prefs(|prefs| prefs.arabic = arabic),
            Command::Folder(folder) => self.choose_folder(folder),
            Command::OpenFolder => self.open_folder(),
            Command::Show => raise::ask(raise::Call::Show),
            Command::Rename { peer_key, name } => self.rename(peer_key, name),
            Command::Unpair { peer_key } => self.unpair(peer_key),
            Command::Reveal { id } => self.reveal(id),
            Command::SendAgain { id } => self.send_again(id).await,
            Command::ClearHistory => self.history.clear(),
            Command::LocalPage(true) => self.open_portal().await,
            Command::LocalPage(false) => self.portal.stop(),
            // The actor's loop ends on it.
            Command::Quit => {}
        }
        self.publish();
    }

    /// "Send with Lintel" in Explorer. With one device connected and free, that is
    /// where it goes; else the files wait in the window for a choice.
    pub(crate) async fn take_handoff(&mut self, paths: Vec<PathBuf>) {
        let mut here = self.peers.iter().filter(|(_, p)| !p.routes.is_empty());
        // What ended is over: its result on screen is no reason to wait.
        let free = matches!(self.model.state, State::Idle | State::Done | State::Failed);
        let only = match (here.next(), here.next()) {
            (Some((&key, peer)), None) if free && peer.active_transfer.is_none() => Some(key),
            _ => None,
        };
        match only {
            Some(key) => self.send_to(key, items(Payload::Files(paths))).await,
            None => { self.add_files(paths); self.sync_offered().await; }
        }
        raise::ask(raise::Call::Show);
    }

    pub(crate) fn add_files(&mut self, paths: Vec<PathBuf>) {
        let mut added = items(Payload::Files(paths));
        // Picked or dropped again: once is enough.
        added.retain(|new| !self.tray.iter().any(|old| matches!((new, old),
            (TraySource::File(a, ..), TraySource::File(b, ..)) if a == b)));
        self.measure(&added);
        self.tray.extend(added);
    }

    /// Counts folders on a blocking thread; the tray shows them at once.
    fn measure(&self, added: &[TraySource]) {
        for item in added {
            if let TraySource::File(path, _, _, true) = item {
                let (path, tx) = (path.clone(), self.sized_tx.clone());
                tokio::task::spawn_blocking(move || {
                    let bytes = tree_size(&path);
                    let _ = tx.send((path, bytes));
                });
            }
        }
    }

    pub(crate) fn on_sized(&mut self, path: &Path, bytes: u64) {
        for item in &mut self.tray {
            if let TraySource::File(p, _, size, true) = item && p == path { *size = bytes; }
        }
        self.publish();
    }

    /// The explicitly selected paired peer, never a default.
    pub(crate) fn selected_key(&self) -> Option<[u8; 32]> {
        match self.selected {
            Some(DeviceId::Paired(key)) => Some(key),
            _ => None,
        }
    }

    pub(crate) fn is_paired(&self, key: &[u8; 32]) -> bool {
        self.store.peers().iter().any(|p| p.static_key == *key)
    }
}
