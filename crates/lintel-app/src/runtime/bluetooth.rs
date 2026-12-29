//! Bluetooth RFCOMM transport (protocol §1): the `"Lintel"` listener and the
//! dialer for bonded devices. Each link carries the same Noise handshakes as
//! TCP, as `TransportChannel::BluetoothRfcomm` (8192-byte records). Without a
//! radio both stay idle and the other channels are unaffected.

pub(crate) mod ffi;
pub(crate) mod pump;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use lintel_core::connect::dial_ik;
use lintel_crypto::limits::MAX_HANDSHAKES;
use lintel_crypto::{Backoff, Secret};
use lintel_proto::TransportChannel;
use socket2::Socket;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

use crate::runtime::listen::{LinkSender, blameless};
use crate::runtime::pairing::{LinkOrigin, PairingContext, accept_connection};
use crate::runtime::sas::SasPrompt;
use pump::off_runtime;

const KIND: TransportChannel = TransportChannel::BluetoothRfcomm;
/// The radio may be switched on later.
const LISTEN_RETRY: Duration = Duration::from_secs(15);
const DIAL_TICK: Duration = Duration::from_secs(1);
/// Protocol §8.6: redial jittered 250 ms to 8 s.
pub(crate) const REDIAL_MIN: Duration = Duration::from_millis(250);
pub(crate) const REDIAL_MAX: Duration = Duration::from_secs(8);

/// Open sockets by device address.
type Live = Arc<Mutex<HashMap<u64, Weak<Socket>>>>;

fn is_live(live: &Live, address: u64) -> bool {
    let live = live.lock().unwrap_or_else(PoisonError::into_inner);
    live.get(&address).is_some_and(|s| s.strong_count() > 0)
}

fn keep(live: &Live, address: u64, socket: Weak<Socket>) {
    let mut live = live.lock().unwrap_or_else(PoisonError::into_inner);
    live.retain(|_, s| s.strong_count() > 0);
    live.insert(address, socket);
}

/// Starts listening and dialing. `wanted` holds the paired peers that are on
/// an IP link and not on Bluetooth.
pub(crate) fn start(
    ctx: Arc<PairingContext>,
    link_tx: LinkSender,
    sas_tx: mpsc::UnboundedSender<SasPrompt>,
    wanted: watch::Receiver<Vec<[u8; 32]>>,
) {
    let live = Live::default();
    tokio::spawn(listen(ctx.clone(), link_tx.clone(), sas_tx, live.clone()));
    tokio::spawn(dial(ctx, link_tx, wanted, live));
}

/// Opens a server and accepts on its own thread. `None` when this PC cannot
/// listen (no radio, radio off, no Bluetooth stack).
pub(crate) fn accept_loop(
    open: impl FnOnce() -> io::Result<ffi::Server>,
) -> Option<mpsc::Receiver<(Socket, u64)>> {
    let server = open().ok()?;
    let (tx, rx) = mpsc::channel(MAX_HANDSHAKES);
    std::thread::Builder::new()
        .name("lintel-bt-accept".into())
        .spawn(move || {
            // A failed accept ends the thread; the listener is then rebuilt.
            while let Ok((socket, from)) = server.accept() {
                let Some((address, _)) = ffi::address_of(&from) else { continue };
                if tx.blocking_send((socket, address)).is_err() {
                    return;
                }
            }
        })
        .ok()?;
    Some(rx)
}

async fn listen(
    ctx: Arc<PairingContext>,
    link_tx: LinkSender,
    sas_tx: mpsc::UnboundedSender<SasPrompt>,
    live: Live,
) {
    let backoff: Arc<Mutex<Backoff<u64>>> = Arc::default();
    let mut handshakes = JoinSet::new();
    loop {
        let Some(mut incoming) = accept_loop(ffi::server) else {
            tokio::time::sleep(LISTEN_RETRY).await;
            continue;
        };
        loop {
            tokio::select! {
                accepted = incoming.recv() => {
                    let Some((socket, address)) = accepted else { break };
                    let admitted = backoff.lock().unwrap_or_else(PoisonError::into_inner)
                        .check(&address, Instant::now()).is_ok();
                    // Dropped unanswered.
                    if !admitted || handshakes.len() >= MAX_HANDSHAKES {
                        continue;
                    }
                    let Ok((stream, alive)) = pump::bridge(socket) else { continue };
                    let (ctx, link_tx, sas_tx) = (ctx.clone(), link_tx.clone(), sas_tx.clone());
                    let (backoff, live) = (backoff.clone(), live.clone());
                    handshakes.spawn(async move {
                        let done = accept_connection(stream, KIND, ctx, sas_tx).await;
                        let mut backoff = backoff.lock().unwrap_or_else(PoisonError::into_inner);
                        match &done {
                            Err(e) if blameless(e) => {}
                            Err(_) => { backoff.record_failure(address, Instant::now()); }
                            Ok(_) => backoff.record_success(&address),
                        }
                        if let Ok((link, origin)) = done {
                            // Only an authenticated link may claim the address.
                            keep(&live, address, alive);
                            let _ = link_tx.send((link, origin, None));
                        }
                    });
                }
                Some(_) = handshakes.join_next() => {}
            }
        }
        tokio::time::sleep(LISTEN_RETRY).await;
    }
}

#[derive(Default)]
struct Device {
    busy: bool,
    failures: u32,
    not_before: Option<Instant>,
    cursor: usize,
    /// The peer that answered here last. Kept in memory only.
    peer: Option<[u8; 32]>,
}

/// Which peer to try on which bonded device, and when. The vault has no device
/// addresses, so peers are tried in turn until one answers.
#[derive(Default)]
pub(crate) struct DialPlan(HashMap<u64, Device>);

impl DialPlan {
    pub(crate) fn pick(&mut self, address: u64, wanted: &[[u8; 32]], now: Instant) -> Option<[u8; 32]> {
        let device = self.0.entry(address).or_default();
        if wanted.is_empty() || device.busy || device.not_before.is_some_and(|t| now < t) {
            return None;
        }
        let key = match device.peer.filter(|p| wanted.contains(p)) {
            Some(known) => known,
            None => wanted[device.cursor % wanted.len()],
        };
        device.busy = true;
        Some(key)
    }

    /// `jitter` spreads the delay over 75 % to 125 %.
    pub(crate) fn done(&mut self, address: u64, key: [u8; 32], ok: bool, jitter: u8, now: Instant) {
        let device = self.0.entry(address).or_default();
        device.busy = false;
        if ok {
            (device.peer, device.failures) = (Some(key), 0);
        } else {
            device.failures = device.failures.saturating_add(1);
            device.cursor = device.cursor.wrapping_add(1);
            if device.peer == Some(key) {
                device.peer = None;
            }
        }
        let base = REDIAL_MIN * (1 << device.failures.min(5));
        let spread = base * (192 + u32::from(jitter) / 2) / 256;
        device.not_before = Some(now + spread.clamp(REDIAL_MIN, REDIAL_MAX));
    }
}

async fn attempt(
    ctx: &PairingContext,
    address: u64,
    key: [u8; 32],
    live: &Live,
    link_tx: &LinkSender,
    wanted: &watch::Receiver<Vec<[u8; 32]>>,
) -> bool {
    let Some(Ok(socket)) = off_runtime(move || ffi::connect(address)).await else {
        return false;
    };
    // Connecting is slow; the IP link may be gone by now.
    if !wanted.borrow().contains(&key) {
        return false;
    }
    let Ok((stream, alive)) = pump::bridge(socket) else { return false };
    let Ok(link) = dial_ik(Box::new(stream), KIND, &ctx.keys, key, &ctx.identity()).await else {
        return false;
    };
    keep(live, address, alive);
    link_tx.send((link, LinkOrigin::Ik, None)).is_ok()
}

async fn dial(
    ctx: Arc<PairingContext>,
    link_tx: LinkSender,
    mut watched: watch::Receiver<Vec<[u8; 32]>>,
    live: Live,
) {
    let mut plan = DialPlan::default();
    let mut attempts = JoinSet::new();
    let mut tick = tokio::time::interval(DIAL_TICK);
    loop {
        tokio::select! {
            changed = watched.changed() => if changed.is_ok() { tick.reset_immediately() } else { return },
            _ = tick.tick(), if !watched.borrow().is_empty() => {
                let wanted = watched.borrow().clone();
                for address in off_runtime(ffi::paired_devices).await.unwrap_or_default() {
                    if is_live(&live, address) {
                        continue;
                    }
                    let Some(key) = plan.pick(address, &wanted, Instant::now()) else { continue };
                    let (ctx, live, link_tx) = (ctx.clone(), live.clone(), link_tx.clone());
                    let watched = watched.clone();
                    attempts.spawn(async move {
                        let ok = attempt(&ctx, address, key, &live, &link_tx, &watched).await;
                        (address, key, ok)
                    });
                }
            }
            Some(Ok((address, key, ok))) = attempts.join_next() => {
                let jitter = Secret::<1>::random().map_or(128, |s| s.expose()[0]);
                plan.done(address, key, ok, jitter, Instant::now());
            }
        }
    }
}
