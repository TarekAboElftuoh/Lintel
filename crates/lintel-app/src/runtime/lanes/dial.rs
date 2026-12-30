//! The runtime's side of the lane planner: what it may dial, and the dials.

use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

use lintel_core::connect::{dial_ik_with_suite, went_silent, with_deadline};
use lintel_core::net;
use lintel_core::wire::PeerPath;
use lintel_crypto::Secret;

use super::{Job, Key, Outcome, Peer, Who};
use crate::port::Channel;
use crate::runtime::actor::RuntimeActor;
use crate::runtime::pairing::{LinkOrigin, to_transport};

impl RuntimeActor {
    /// Stores authenticated `PATHS` from `peer_key` and immediately tries to
    /// dial any missing on-link lane. Addresses are never logged.
    pub(crate) fn on_peer_paths(&mut self, peer_key: Key, paths: Vec<PeerPath>) {
        let local: Vec<PeerPath> = paths
            .into_iter()
            .filter(|p| p.is_valid() && net::is_local_unicast(p.ip))
            .collect();
        self.lanes.set_peer_paths(peer_key, local);
        self.dial_lanes();
    }

    /// Dials what is missing. Called on OS interface changes, `PATHS`, beacons and tick.
    pub(crate) fn dial_lanes(&mut self) {
        let mut known = self.ctx.known_ips.lock().map(|k| k.clone()).unwrap_or_default();
        let mut peers: Vec<Peer> = self.store.peers().iter().rev().map(|p| Peer {
            key: p.static_key,
            lanes: self.peers.get(&p.static_key)
                .map(|h| h.routes.iter().map(|r| r.0).collect()).unwrap_or_default(),
        }).collect();
        peers.sort_by_key(|p| p.lanes.is_empty());
        // Our own adapter says which type a path is; neither beacons nor PATHS override it.
        let iface_for = |ip: IpAddr| self.ifaces.iter().find(|i| i.on_link(ip));
        let channel = |addr: &SocketAddr| iface_for(addr.ip()).map(|i| i.channel);
        let mut seen: Vec<(SocketAddr, Channel)> = Vec::new();
        // Encrypted `PATHS` first: authenticated by Noise, gated by `is_local_unicast` + on-link.
        for (&key, paths) in &self.lanes.peer_paths {
            for p in paths {
                if !net::is_local_unicast(p.ip) { continue; }
                let Some(iface) = iface_for(p.ip) else { continue };
                let addr = SocketAddr::new(p.ip, p.port);
                known.entry(p.ip).or_insert(key);
                if !seen.iter().any(|s| s.0 == addr) {
                    seen.push((addr, iface.channel));
                }
            }
        }
        for d in &self.discovered {
            if let Some(ch) = channel(&d.addr) && !seen.iter().any(|s| s.0.ip() == d.addr.ip()) {
                seen.push((d.addr, ch));
            }
        }
        // A phone sends no beacons during a transfer: a lost lane is then
        // looked for where it was.
        let in_use = |key: &Key| self.peers.get(key)
            .is_some_and(|p| !p.routes.is_empty() || p.active_transfer.is_some());
        let before = self.lanes.listens.iter().filter(|((key, kind), addr)| {
            in_use(key) && known.get(&addr.ip()) == Some(key) && channel(addr) == Some(*kind)
        });
        for ((_, kind), addr) in before {
            if !seen.iter().any(|s| s.0.ip() == addr.ip()) { seen.push((*addr, *kind)); }
        }
        // A refusal now could cost the pairing that the user is waiting for.
        let guess = !self.ctx.mode.lock().is_ok_and(|m| m.is_open());
        for job in self.lanes.next(&seen, &known, &peers, guess, Instant::now()) {
            let source = iface_for(job.addr.ip()).map(|i| i.ip);
            let peer_aes = self.store.peer_aes_hw(&job.key);
            let (ctx, link_tx, dialed_tx) = (self.ctx.clone(), self.link_tx.clone(), self.dialed_tx.clone());
            tokio::spawn(async move {
                let kind = to_transport(job.channel);
                let id = ctx.identity();
                let suite = id.suite_for(peer_aes);
                let connected = match source {
                    Some(src) => with_deadline(net::connect_from(src, job.addr)).await,
                    None => with_deadline(net::connect(job.addr)).await,
                };
                let outcome = match connected {
                    Err(_) => Outcome::Unreachable,
                    Ok(tcp) => match dial_ik_with_suite(Box::new(tcp), kind, &ctx.keys, job.key, &id, suite).await {
                        Err(e) if went_silent(&e) => Outcome::Silent,
                        Err(_) => Outcome::Refused,
                        Ok(link) => {
                            ctx.remember(job.addr.ip(), job.key);
                            let _ = link_tx.send((link, LinkOrigin::Ik, source));
                            Outcome::Linked
                        }
                    },
                };
                let _ = dialed_tx.send((job, outcome));
            });
        }
    }

    pub(crate) fn on_dialed(&mut self, job: Job, outcome: Outcome) {
        let ip = job.addr.ip();
        let known = self.ctx.known_ips.lock().is_ok_and(|k| k.get(&ip) == Some(&job.key))
            || self.lanes.advertises(&job.key, ip);
        let who = match self.peers.get(&job.key) {
            _ if !known => Who::Guess,
            Some(p) if !p.routes.is_empty() => Who::Linked,
            _ => Who::Known,
        };
        // Another device may have this address by now: leave it open to guesses.
        if who == Who::Known && outcome == Outcome::Refused
            && let Ok(mut known) = self.ctx.known_ips.lock()
        {
            known.remove(&ip);
        }
        let jitter = Secret::<1>::random().map_or(128, |s| s.expose()[0]);
        self.lanes.done(job, who, outcome, jitter, Instant::now());
    }

    /// `RekeyNeeded`: the lane closes for good about five minutes from now.
    pub(crate) fn renew_lane(&mut self, key: Key, channel: Channel, link: u32) {
        if channel == Channel::Usb && self.peers.get(&key).is_some_and(|p| !p.link_ips.contains_key(&link)) {
            // Through `adb`: the engine swaps the two once the new one is up.
            self.cable_due.insert(key);
            return self.sync_cable();
        }
        if channel != Channel::Bluetooth {
            self.lanes.renew(key, channel);
            return self.dial_lanes();
        }
        // Two devices share one connection per RFCOMM service, so this lane
        // cannot be swapped. It ends here and the Bluetooth dialer opens a new one.
        if let Some(engine) = self.peers.get(&key).map(|p| p.engine.clone()) {
            tokio::spawn(async move { engine.drop_link(link).await });
        }
    }
}
