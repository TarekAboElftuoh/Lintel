//! Sheet transitions, QR/SAS pairing lifecycle, links, rename and unpair.

use std::path::PathBuf;
use std::time::Instant;

use lintel_core::{Config, Engine, SecureLink};
use lintel_crypto::handshake::{QR_TTL, QrOffer};

use crate::Sheet;
use crate::drop::data::expand_paths;
use crate::port::{Channel, DeviceId, PortEvent, State};
use crate::runtime::actor::{PeerHandle, RuntimeActor, SasSession, TraySource};
use crate::runtime::net_if::pick_portal_ip;
use crate::runtime::pairing::{LinkOrigin, from_transport, to_transport};
use crate::runtime::sas::{SasPrompt, dial_sas};

/// As long as a name in `HELLO` may be on the phone.
const MAX_NAME: usize = 64;

impl RuntimeActor {
    pub(crate) async fn on_sheet_changed(&mut self, sheet: Sheet) {
        // Sheets the runtime opened itself are already current: nothing to redo.
        if std::mem::replace(&mut self.active_sheet, sheet) == sheet {
            return;
        }
        match sheet {
            Sheet::Connect => {
                self.drop_attempt();
                self.open_pairing_mode();
                self.refresh_qr();
            }
            Sheet::Sas => self.open_pairing_mode(),
            Sheet::Portal => {
                self.end_pairing();
                let picked: Vec<PathBuf> = self.tray.iter().filter_map(|t| match t {
                    TraySource::File(p, ..) => Some(p.clone()),
                    TraySource::Text(..) => None,
                }).collect();
                // The page lists files, so a folder is offered as its files.
                let files = move || expand_paths(picked).into_iter().filter(|p| p.is_file()).collect();
                let offered: Vec<PathBuf> = tokio::task::spawn_blocking(files).await.unwrap_or_default();
                self.portal.set_offered(offered);
                if let Some(ip) = pick_portal_ip() { let _ = self.portal.start(ip).await; }
            }
            Sheet::None => {
                self.end_pairing();
                self.portal.stop();
                self.present_offer();
            }
            _ => self.end_pairing(),
        }
    }

    fn open_pairing_mode(&mut self) {
        if let Ok(mut m) = self.ctx.mode.lock() && !m.is_open() { let _ = m.open(Instant::now()); }
    }

    fn close_pairing_mode(&mut self) {
        if let Ok(mut m) = self.ctx.mode.lock() { m.close(); }
        if self.model.state == State::Pairing { self.model.state = State::Idle; }
    }

    fn drop_attempt(&mut self) {
        self.sas = None;
        if let Some(dial) = self.sas_dial.take() { dial.abort(); }
    }

    fn end_pairing(&mut self) { self.drop_attempt(); self.close_pairing_mode(); }

    pub(crate) fn refresh_qr(&mut self) {
        let now = Instant::now();
        {
            let Ok(mode) = self.ctx.mode.lock() else { return };
            let Ok(offer) = QrOffer::new(&mode, now) else { return };
            let Ok(mut slot) = self.ctx.qr_offer.lock() else { return };
            *slot = Some(offer);
        }
        self.qr_payload = None;
        self.rebuild_qr();
        self.qr_expires = Some(now + QR_TTL);
    }

    fn sas_pending(&self) -> bool { self.sas.as_ref().is_some_and(|s| s.phase < 2) }

    pub(crate) fn pair_with(&mut self, nearby_id: [u8; 16]) {
        let Some(disc) = self.discovered.iter().find(|d| d.ephemeral_id == nearby_id).cloned() else { return };
        let dialing = self.sas_dial.as_ref().is_some_and(|d| !d.is_finished());
        let Some(local_ip) = self.ifaces.iter().find(|i| i.on_link(disc.addr.ip())).map(|i| i.ip) else { return };
        if dialing || self.sas_pending() { return; }
        (self.sas, self.active_sheet) = (None, Sheet::Sas);
        self.open_pairing_mode();
        let (seen, ctx, sas_tx, link_tx) = (self.ctx.clone(), self.ctx.clone(), self.sas_tx.clone(), self.link_tx.clone());
        self.dial_seq += 1;
        let dial = self.dial_seq;
        self.sas_dial = Some(tokio::spawn(async move {
            let kind = to_transport(disc.channel);
            match dial_sas(disc.addr, kind, ctx, sas_tx.clone()).await {
                Ok((link, id)) => {
                    seen.remember(disc.addr.ip(), link.peer_static);
                    let _ = link_tx.send((link, LinkOrigin::Sas(id), Some(local_ip)));
                }
                Err(_) => { let _ = sas_tx.send(SasPrompt::Unreachable { dial }); }
            }
        }));
    }

    pub(crate) fn on_sas_prompt(&mut self, prompt: SasPrompt) {
        match prompt {
            SasPrompt::Show { attempt_id, code, channel, deadline, answer_tx } => {
                let open = self.ctx.mode.lock().is_ok_and(|m| m.is_open());
                // The first code stays; dropping `answer_tx` refuses the newcomer.
                if self.sas_pending() || !open { return; }
                self.sas = Some(SasSession {
                    id: attempt_id, code, channel, deadline, phase: 0,
                    peer: None, answer: Some(answer_tx),
                });
                self.model.state = State::Pairing;
                self.request_sheet(Sheet::Sas);
            }
            SasPrompt::Ended { attempt_id } => {
                let Some(s) = self.sas.as_mut().filter(|s| s.id == attempt_id) else { return };
                s.phase = 3;
                s.answer = None;
                self.close_pairing_mode();
            }
            // Refused before a code existed: say so instead of waiting forever.
            SasPrompt::Unreachable { dial } => {
                if dial != self.dial_seq || self.sas.is_some() || self.active_sheet != Sheet::Sas {
                    return;
                }
                self.sas = Some(SasSession {
                    id: 0, code: String::new(), channel: Channel::Wifi, deadline: Instant::now(),
                    phase: 3, peer: None, answer: None,
                });
                self.close_pairing_mode();
            }
        }
        self.publish();
    }

    pub(crate) fn answer_sas(&mut self, attempt_id: u64, matched: bool) {
        let Some(s) = self.sas.as_mut().filter(|s| s.id == attempt_id) else { return };
        let Some(answer) = s.answer.as_ref().filter(|_| s.phase == 0) else { return };
        let _ = answer.try_send(matched);
        s.phase = if matched { 1 } else { 3 };
    }

    #[cfg(test)]
    pub(crate) async fn on_link(&mut self, link: SecureLink, origin: LinkOrigin) {
        self.on_link_from(link, origin, None).await;
    }

    pub(crate) async fn on_link_from(&mut self, link: SecureLink, origin: LinkOrigin, local_ip: Option<std::net::IpAddr>) {
        let (peer_key, peer_name, channel) = (link.peer_static, link.peer.name.clone(), from_transport(link.reader.kind));
        let peer_aes = link.peer.caps & lintel_proto::message::caps::AES_HW != 0;
        match origin {
            LinkOrigin::Ik if !self.is_paired(&peer_key) => return,
            LinkOrigin::Ik => self.save_failed |= self.store.upsert_peer(peer_key, peer_name).is_err(),
            LinkOrigin::Sas(id) => {
                let Some(s) = self.sas.as_mut().filter(|s| s.id == id && s.phase == 1) else { return };
                (s.phase, s.peer) = (2, Some(peer_key));
                self.close_pairing_mode();
                self.trust(peer_key, &peer_name);
            }
            LinkOrigin::Qr => {
                self.trust(peer_key, &peer_name);
                let id = DeviceId::Paired(peer_key);
                (self.choice, self.selected) = ((self.choice.0.wrapping_add(1), id.encode()), Some(id));
            }
        }
        self.save_failed |= self.store.set_peer_aes_hw(&peer_key, peer_aes).is_err();
        let engine = self.ensure_engine(peer_key, channel);
        let paths = self.local_peer_paths();
        if !paths.is_empty() { let _ = engine.set_paths(paths).await; }
        if let Ok(link_id) = engine.add_link(link).await && let Some(ip) = local_ip && let Some(p) = self.peers.get_mut(&peer_key) {
            p.link_ips.insert(link_id, ip);
        }
        self.publish();
    }

    /// Stores a newly paired peer (U3: never auto-sends).
    fn trust(&mut self, peer_key: [u8; 32], name: &str) {
        self.save_failed = self.store.upsert_peer(peer_key, name.to_string()).is_err();
        if let Ok(mut paired) = self.ctx.peers.lock() { paired.add(peer_key); }
    }

    pub(crate) fn ensure_engine(&mut self, peer_key: [u8; 32], channel: Channel) -> Engine {
        if let Some(existing) = self.peers.get(&peer_key) {
            return existing.engine.clone();
        }
        // Core clipboard reception follows user opt-in so unsolicited CLIP frames
        // are rejected with protocol §6 ERROR(11) while sync is disabled.
        let clipboard = self.store.prefs().clipboard;
        let mut cfg = Config::new(self.inbox.clone());
        (cfg.leases, cfg.clipboard, cfg.auto_accept) = (self.leases.clone(), clipboard, None);
        let (engine, mut events) = Engine::start(cfg, *self.ctx.keys.public(), peer_key);
        let tx = self.core_tx.clone();
        tokio::spawn(async move {
            while let Some(ev) = events.recv().await { if tx.send((peer_key, ev)).is_err() { break; } }
        });
        self.peers.insert(peer_key, PeerHandle {
            engine: engine.clone(), channel, active_transfer: None, clipboard, routes: Vec::new(),
            link_ips: std::collections::HashMap::new(),
        });
        engine
    }

    pub(crate) fn rename(&mut self, peer_key: [u8; 32], name: String) {
        let name: String = name.trim().chars().take(MAX_NAME).collect();
        if name.is_empty() || !self.is_paired(&peer_key) { return; }
        self.save_failed = self.store.rename_peer(&peer_key, name).is_err();
    }

    /// Revokes trust, stops the engine and its links, and forgets its prompts.
    pub(crate) fn unpair(&mut self, peer_key: [u8; 32]) {
        if !self.is_paired(&peer_key) { return; }
        if let Ok(mut paired) = self.ctx.peers.lock() { paired.remove(&peer_key); }
        self.lanes.forget(&peer_key);
        self.save_failed = self.store.remove_peer(&peer_key).is_err();
        // The last handle stops the engine; its late events are ignored.
        if let Some(handle) = self.peers.remove(&peer_key) {
            for (channel, link) in handle.routes {
                self.model.apply(PortEvent::LinkDown { link, channel });
            }
            if handle.active_transfer.is_some() {
                (self.model.state, self.model.paused) = (State::Idle, false);
            }
        }
        self.offers.retain(|o| o.peer_key != peer_key);
        self.forget_clip_for(&peer_key);
        // Paired again, its phone may still know this group's clip ids.
        self.regroup = true;
        self.sync_consent();
        if self.selected == Some(DeviceId::Paired(peer_key)) { self.selected = None; }
        if self.sas.as_ref().is_some_and(|s| s.peer == Some(peer_key)) { self.sas = None; }
    }
}
