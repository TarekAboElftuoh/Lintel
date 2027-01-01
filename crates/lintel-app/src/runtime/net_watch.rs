//! Follows adapters that come and go: one listener per address, all on the
//! port that the QR code and the beacons advertise.

use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

use lintel_core::wire::{MAX_PATHS, PeerPath};
use tokio::sync::{mpsc, oneshot, watch};

use crate::Sheet;
use crate::port::Channel;
use crate::runtime::actor::RuntimeActor;
use crate::runtime::listen;
use crate::runtime::net_if::{LocalInterface, try_enumerate_local_interfaces};
use crate::runtime::net_notify::Waiter;
use crate::runtime::pairing::{build_qr_payload, to_transport};

/// What the beacons announce: the listening port and the adapters that have it.
pub(crate) type Listening = (u16, Vec<LocalInterface>);

#[derive(Default)]
pub(crate) struct Network {
    /// Dropping the sender stops that listener.
    listeners: Vec<(LocalInterface, oneshot::Sender<()>)>,
    beacons: watch::Sender<Listening>,
}

impl Network {
    pub(crate) fn listening(&self) -> Vec<LocalInterface> {
        self.listeners.iter().map(|(i, _)| i.clone()).collect()
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<Listening> {
        self.beacons.subscribe()
    }
}

/// The friendly name is left out: renaming an adapter keeps its listener.
fn key(i: &LocalInterface) -> (IpAddr, u8, Channel) {
    (i.ip, i.prefix, i.channel)
}

/// Enumerates on its own thread, woken immediately by OS IP/interface callbacks
/// with a 30 s safety-net scan. The first scan runs at once.
pub(crate) fn scan_interfaces() -> mpsc::Receiver<Option<Vec<LocalInterface>>> {
    let (tx, rx) = mpsc::channel(1);
    let _ = std::thread::Builder::new().name("lintel-net-scan".into()).spawn(move || {
        let waiter = Waiter::new();
        while tx.blocking_send(try_enumerate_local_interfaces()).is_ok() {
            waiter.wait();
        }
    });
    rx
}

impl RuntimeActor {
    /// Current bound IP listeners as encrypted `PATHS` entries (blueprint §1.4).
    pub(crate) fn local_peer_paths(&self) -> Vec<PeerPath> {
        if self.tcp_port == 0 {
            return Vec::new();
        }
        self.net
            .listening()
            .into_iter()
            .filter_map(|i| {
                let p = PeerPath {
                    channel: to_transport(i.channel),
                    ip: i.ip,
                    prefix: i.prefix,
                    port: self.tcp_port,
                };
                p.is_valid().then_some(p)
            })
            .take(MAX_PATHS)
            .collect()
    }

    /// Advertises our current listening endpoints to every connected peer.
    pub(crate) fn publish_paths(&self) {
        let paths = self.local_peer_paths();
        for handle in self.peers.values() {
            let (engine, paths) = (handle.engine.clone(), paths.clone());
            tokio::spawn(async move {
                let _ = engine.set_paths(paths).await;
            });
        }
    }

    /// Immediately drops live IP links whose local interface vanished (blueprint §1.7).
    fn drop_removed_links(&mut self, live: &[LocalInterface]) {
        for handle in self.peers.values_mut() {
            let gone: Vec<u32> = handle
                .link_ips
                .iter()
                .filter(|(_, ip)| !live.iter().any(|i| i.ip == **ip))
                .map(|(&link, _)| link)
                .collect();
            for link in gone {
                handle.link_ips.remove(&link);
                let engine = handle.engine.clone();
                tokio::spawn(async move {
                    let _ = engine.drop_link(link).await;
                });
            }
        }
    }

    /// Starts and stops listeners to match `scan`. `None` (enumeration failed)
    /// changes nothing. A bind that fails is retried on the next scan.
    pub(crate) fn sync_interfaces(&mut self, scan: Option<Vec<LocalInterface>>) {
        let Some(ifaces) = scan else { return };
        self.drop_removed_links(&ifaces);
        let before: Vec<_> = self.net.listeners.iter().map(|(i, _)| key(i)).collect();
        self.net.listeners.retain(|(l, _)| ifaces.iter().any(|i| key(i) == key(l)));
        for iface in &ifaces {
            if self.net.listeners.iter().any(|(l, _)| key(l) == key(iface)) {
                continue;
            }
            let addr = SocketAddr::new(iface.ip, self.tcp_port);
            let listener = match lintel_core::net::listen(addr) {
                Ok(l) => l,
                Err(_) if self.tcp_port != 0 && self.net.listeners.is_empty() => {
                    let Ok(l) = lintel_core::net::listen(SocketAddr::new(iface.ip, 0)) else { continue };
                    self.tcp_port = 0;
                    l
                }
                Err(_) => continue,
            };
            if self.tcp_port == 0 {
                self.tcp_port = listener.local_addr().map_or(0, |a| a.port());
            }
            let (stop, stopped) = oneshot::channel();
            tokio::spawn(listen::serve(
                listener, iface.clone(), self.ctx.clone(), self.link_tx.clone(),
                self.sas_tx.clone(), stopped,
            ));
            self.net.listeners.push((iface.clone(), stop));
        }
        self.ifaces = ifaces;
        if before.into_iter().eq(self.net.listeners.iter().map(|(i, _)| key(i))) {
            return;
        }
        self.lanes.network_changed(&self.ctx.known_ips.lock().map(|k| k.clone()).unwrap_or_default());
        self.net.beacons.send_replace((self.tcp_port, self.net.listening()));
        self.publish_paths();
        self.dial_lanes();
        if self.active_sheet == Sheet::Connect {
            self.rebuild_qr();
        }
        self.publish();
    }

    /// Redraws the live offer with the current addresses. The secret and expiry
    /// stay, so a scan already in progress still completes.
    pub(crate) fn rebuild_qr(&mut self) {
        let Ok(mut slot) = self.ctx.qr_offer.lock() else { return };
        let Some(psk) = slot.as_mut().and_then(|o| o.psk(Instant::now()).ok()) else { return };
        self.qr_payload =
            build_qr_payload(self.ctx.keys.public(), psk, &self.net.listening(), self.tcp_port, self.own_net.as_ref().map(|n| &n.ticket));
    }
}
