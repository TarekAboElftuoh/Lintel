//! Engine events, incoming offers, sends and clipboard.

use lintel_core::Event;
use lintel_core::storage::Conflict;
use lintel_core::Engine;
use lintel_core::error::CoreError;
use lintel_proto::TransportChannel;

use crate::Sheet;
use crate::drop::Payload;
use crate::port::State;
use crate::runtime::actor::{PendingOffer, RuntimeActor, TraySource};
use crate::runtime::bridge::apply_core_event;
use crate::runtime::commands::items;
use crate::runtime::history::{Entry, landing};
use crate::runtime::outgoing::plan;
use crate::runtime::pairing::from_transport;

const MAX_OFFERS: usize = 16;
const MAX_OFFERS_PER_PEER: usize = 4;

/// The transfer's id, and the rows left for the next one.
async fn offer(engine: &Engine, title: &str, items: &[TraySource]) -> Result<(u32, Vec<usize>), CoreError> {
    let (send, held) = plan(items, &std::env::temp_dir())?;
    Ok((engine.send_items(title, send).await?, held))
}

/// What History will say about a send. A note has no file to send again.
fn sent_entry(title: &str, items: &[TraySource]) -> Entry {
    let path = |item: &TraySource| match item { TraySource::File(path, ..) => Some(path.clone()), _ => None };
    let bytes = |item: &TraySource| match item { TraySource::File(_, _, n, _) | TraySource::Text(_, _, n) => *n };
    Entry {
        title: title.to_string(),
        more: items.len().saturating_sub(1) as u32,
        bytes: items.iter().map(bytes).sum(),
        paths: items.iter().map(path).collect::<Option<_>>().unwrap_or_default(),
        ..Default::default()
    }
}

impl RuntimeActor {
    pub(crate) fn on_core_event(&mut self, peer_key: [u8; 32], ev: Event) {
        let prefs = self.store.prefs().clone();
        // Only a device that is paired for good may send without being asked about.
        let trusted = prefs.trusted && !self.is_guest(&peer_key);
        // An unpaired peer's engine may still have events queued.
        let Some(p) = self.peers.get_mut(&peer_key) else { return };
        match &ev {
            Event::Clip { .. } => {}
            Event::LinkUp { link, channel } => {
                p.routes.push((from_transport(*channel), *link));
                self.lanes.changed(peer_key, from_transport(*channel));
                if *channel == TransportChannel::Usb { self.cable_due.remove(&peer_key); }
            }
            // A page cannot make new keys: this connection ends when its hour is over.
            Event::RekeyNeeded { channel: TransportChannel::WebRtc, .. } => {}
            Event::RekeyNeeded { link, channel } => {
                self.renew_lane(peer_key, from_transport(*channel), *link);
            }
            Event::LinkDown { link, channel, .. } => {
                p.routes.retain(|r| *r != (from_transport(*channel), *link));
                p.link_ips.remove(link);
                if p.routes.is_empty() { self.clip_link_lost(&peer_key); }
                self.lanes.changed(peer_key, from_transport(*channel));
            }
            Event::PeerPaths { paths } => {
                self.on_peer_paths(peer_key, paths.clone());
                return;
            }
            Event::Progress { transfer, total, .. } => self.history.measured(peer_key, *transfer, *total),
            Event::Offered { transfer, title, entries, bytes } => {
                let (engine, transfer) = (p.engine.clone(), *transfer);
                let mine = self.offers.iter().filter(|o| o.peer_key == peer_key).count();
                let refused = !trusted && (mine >= MAX_OFFERS_PER_PEER || self.offers.len() >= MAX_OFFERS);
                if !refused {
                    self.history.begin(peer_key, transfer, Entry {
                        title: title.clone(), bytes: *bytes, received: true,
                        paths: landing(&self.inbox, title).into_iter().collect(), ..Default::default()
                    });
                }
                if trusted {
                    let mode = if prefs.skip { Conflict::Skip } else { Conflict::KeepBoth };
                    tokio::spawn(async move { engine.accept(transfer, mode).await });
                } else if refused {
                    tokio::spawn(async move { engine.decline(transfer).await });
                } else {
                    self.offers.push_back(PendingOffer {
                        peer_key, transfer, title: title.clone(), entries: *entries, bytes: *bytes,
                    });
                }
            }
            Event::Accepted { transfer } => p.active_transfer = Some(*transfer),
            Event::TransferComplete { transfer } => {
                p.active_transfer = None;
                let name = self.guests.get(&peer_key).map(String::as_str).or_else(|| self.store.peer_name(&peer_key)).unwrap_or_default();
                // What could not be saved is no received file.
                if self.model.fault().is_none() { self.history.finish(peer_key, *transfer, name) } else { self.history.drop_running(peer_key, *transfer) }
            }
            Event::TransferFailed { transfer, .. } => {
                self.history.drop_running(peer_key, *transfer);
                // Send ids and offer ids are separate spaces.
                if p.active_transfer == Some(*transfer) {
                    p.active_transfer = None;
                } else {
                    self.withdraw_offer(peer_key, *transfer);
                }
            }
            _ => {}
        }
        if let Event::Clip { kind, bytes } = ev {
            // Only the device chosen here, as for text that leaves.
            if prefs.clipboard && self.clip_peer() == Some(peer_key) { self.clipboard.take(&peer_key, kind, &bytes); }
            return;
        }
        apply_core_event(&mut self.model, &ev);
        if matches!(ev, Event::LinkUp { .. }) { self.flush_clip(); }
        if matches!(ev, Event::LinkDown { .. }) { self.guest_left(&peer_key); }
        self.present_offer();
        self.publish();
    }

    fn withdraw_offer(&mut self, peer_key: [u8; 32], transfer: u32) {
        let Some(at) = self.offers.iter().position(|o| o.peer_key == peer_key && o.transfer == transfer)
        else {
            return;
        };
        self.offers.remove(at);
        if at == 0 && self.active_sheet == Sheet::Offer {
            let next = if self.offers.is_empty() { Sheet::None } else { Sheet::Offer };
            self.request_sheet(next);
        }
    }

    /// Shows the oldest queued offer, but never over a pairing or portal sheet.
    pub(crate) fn present_offer(&mut self) {
        let free = matches!(
            self.active_sheet,
            Sheet::None | Sheet::History | Sheet::Settings
        );
        if free && !self.offers.is_empty() {
            self.request_sheet(Sheet::Offer);
        }
    }

    /// `conflict` is `None` to decline. Answers exactly the named offer.
    pub(crate) async fn answer_offer(&mut self, peer_key: [u8; 32], transfer: u32, conflict: Option<u8>) {
        // The UI has already closed the sheet.
        if self.active_sheet == Sheet::Offer { self.active_sheet = Sheet::None; }
        let at = self.offers.iter().position(|o| o.peer_key == peer_key && o.transfer == transfer);
        if let Some(at) = at
            && let Some(engine) = self.peers.get(&peer_key).map(|p| p.engine.clone())
        {
            self.offers.remove(at);
            if let Some(conflict) = conflict {
                let mode = match conflict {
                    1 => Conflict::Skip,
                    2 => Conflict::Replace,
                    _ => Conflict::KeepBoth,
                };
                let _ = engine.accept(transfer, mode).await;
            } else {
                let _ = engine.decline(transfer).await;
                self.model.offer = None;
            }
        }
        self.present_offer();
    }

    pub(crate) async fn start_send(&mut self, key: [u8; 32]) {
        let items = std::mem::take(&mut self.tray);
        self.send_to(key, items).await;
    }

    /// Sends exactly `items` to `key`. If that peer cannot take them now they
    /// wait in the tray for an explicit Send.
    pub(crate) async fn send_to(&mut self, key: [u8; 32], items: Vec<TraySource>) {
        let engine = self.peers.get(&key).map(|p| p.engine.clone());
        let Some(engine) = engine.filter(|_| !items.is_empty()) else {
            self.tray.extend(items);
            return;
        };
        let title = items.first().map(|t| match t {
            TraySource::File(_, n, ..) | TraySource::Text(_, n, _) => n.clone(),
        }).unwrap_or_else(|| "Transfer".into());
        let (id, held) = match offer(&engine, &title, &items).await {
            Ok(sent) => sent,
            // Say so: a folder that cannot be read whole is not sent at all.
            Err(error) => {
                let code = if matches!(error, CoreError::Io(_)) { 7 } else { 0 };
                (self.model.state, self.model.error) = (State::Failed, Some(code));
                self.tray.extend(items);
                return;
            }
        };
        self.history.begin(key, id, sent_entry(&title, &items));
        let waits = items.into_iter().enumerate().filter(|(row, _)| held.contains(row));
        self.tray.extend(waits.map(|(_, item)| item));
        if let Some(p) = self.peers.get_mut(&key) {
            p.active_transfer = Some(id);
        }
        self.model.receiving = false;
        self.model.mend();
        self.model.state = State::Waiting;
    }

    pub(crate) async fn toggle_pause(&mut self) {
        self.model.paused = !self.model.paused;
        if let Some((engine, id)) = self.active_transfer() {
            let _ = if self.model.paused { engine.pause(id).await } else { engine.resume(id).await };
        }
    }

    pub(crate) async fn abort_active(&mut self) {
        if let Some((engine, id)) = self.active_transfer() {
            let _ = engine.abort(id).await;
        }
        self.model.state = State::Idle;
        self.model.paused = false;
        self.model.mend();
    }

    fn active_transfer(&self) -> Option<(Engine, u32)> {
        self.peers.values().find_map(|p| p.active_transfer.map(|id| (p.engine.clone(), id)))
    }

    /// Shows a finished item in its folder.
    pub(crate) fn reveal(&self, id: u64) {
        let Some(entry) = self.history.get(id) else { return };
        let item = entry.paths.first().cloned();
        let folder = item.as_ref().filter(|_| !entry.received).and_then(|p| p.parent()).unwrap_or(&self.inbox);
        crate::runtime::reveal::show(item.clone(), folder.to_path_buf());
    }

    /// The same items to the same device, or into the tray while it is away.
    pub(crate) async fn send_again(&mut self, id: u64) {
        let Some(entry) = self.history.get(id).filter(|e| !e.received) else { return };
        let (peer, mut paths) = (entry.peer, entry.paths.clone());
        paths.retain(|path| path.exists());
        if paths.is_empty() { return; }
        let ready = self.active_transfer().is_none() && self.peers.get(&peer).is_some_and(|p| !p.routes.is_empty());
        if ready { self.send_to(peer, items(Payload::Files(paths))).await; } else { self.add_files(paths); }
    }
}
