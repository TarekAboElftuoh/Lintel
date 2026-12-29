//! Follows adapters that come and go: one listener per address, all on the
//! port that the QR code and the beacons advertise.

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, oneshot, watch};

use crate::Sheet;
use crate::port::Channel;
use crate::runtime::actor::RuntimeActor;
use crate::runtime::listen;
use crate::runtime::net_if::{LocalInterface, try_enumerate_local_interfaces};
use crate::runtime::pairing::build_qr_payload;

const SCAN: Duration = Duration::from_secs(3);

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

/// Enumerates on its own thread, off the actor loop. The first scan is at once.
pub(crate) fn scan_interfaces() -> mpsc::Receiver<Option<Vec<LocalInterface>>> {
    let (tx, rx) = mpsc::channel(1);
    let _ = std::thread::Builder::new().name("lintel-net-scan".into()).spawn(move || {
        while tx.blocking_send(try_enumerate_local_interfaces()).is_ok() {
            std::thread::sleep(SCAN);
        }
    });
    rx
}

impl RuntimeActor {
    /// Starts and stops listeners to match `scan`. `None` (enumeration failed)
    /// changes nothing. A bind that fails is retried on the next scan.
    pub(crate) fn sync_interfaces(&mut self, scan: Option<Vec<LocalInterface>>) {
        let Some(ifaces) = scan else { return };
        let before: Vec<_> = self.net.listeners.iter().map(|(i, _)| key(i)).collect();
        self.net.listeners.retain(|(l, _)| ifaces.iter().any(|i| key(i) == key(l)));
        for iface in &ifaces {
            if self.net.listeners.iter().any(|(l, _)| key(l) == key(iface)) {
                continue;
            }
            let addr = SocketAddr::new(iface.ip, self.tcp_port);
            let Ok(listener) = lintel_core::net::listen(addr) else { continue };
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
            build_qr_payload(self.ctx.keys.public(), psk, &self.net.listening(), self.tcp_port);
    }
}
