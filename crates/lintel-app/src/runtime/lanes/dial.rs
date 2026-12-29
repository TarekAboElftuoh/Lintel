//! The runtime's side of the lane planner: what it may dial, and the dials.

use std::net::SocketAddr;
use std::time::Instant;

use lintel_core::connect::{dial_ik, went_silent, with_deadline};
use lintel_core::net;
use lintel_crypto::Secret;

use super::{Job, Key, Outcome, Peer, Who};
use crate::port::Channel;
use crate::runtime::actor::RuntimeActor;
use crate::runtime::pairing::{LinkOrigin, to_transport};

impl RuntimeActor {
    /// Dials what is missing. Called every second and when beacons change.
    pub(crate) fn dial_lanes(&mut self) {
        let known = self.ctx.known_ips.lock().map(|k| k.clone()).unwrap_or_default();
        let mut peers: Vec<Peer> = self.store.peers().iter().rev().map(|p| Peer {
            key: p.static_key,
            lanes: self.peers.get(&p.static_key)
                .map(|h| h.routes.iter().map(|r| r.0).collect()).unwrap_or_default(),
        }).collect();
        peers.sort_by_key(|p| p.lanes.is_empty());
        // Our own adapter says which type a path is; the beacon only claims it.
        let channel = |addr: &SocketAddr| self.ifaces.iter().find(|i| i.on_link(addr.ip())).map(|i| i.channel);
        let mut seen: Vec<(SocketAddr, Channel)> =
            self.discovered.iter().filter_map(|d| Some((d.addr, channel(&d.addr)?))).collect();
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
            let (ctx, link_tx, dialed_tx) = (self.ctx.clone(), self.link_tx.clone(), self.dialed_tx.clone());
            tokio::spawn(async move {
                let kind = to_transport(job.channel);
                let outcome = match with_deadline(net::connect(job.addr)).await {
                    Err(_) => Outcome::Unreachable,
                    Ok(tcp) => match dial_ik(Box::new(tcp), kind, &ctx.keys, job.key, &ctx.identity()).await {
                        Err(e) if went_silent(&e) => Outcome::Silent,
                        Err(_) => Outcome::Refused,
                        Ok(link) => {
                            ctx.remember(job.addr.ip(), job.key);
                            let _ = link_tx.send((link, LinkOrigin::Ik));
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
        let known = self.ctx.known_ips.lock().is_ok_and(|k| k.get(&ip) == Some(&job.key));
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
