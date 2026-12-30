//! The USB cable without USB tethering: lanes through an ADB server that is
//! already running. The phone's app waits on sockets that only `adbd` can
//! reach; the full Noise handshake runs on top, as on every other channel.
//! Without a server, or without a phone on it, nothing here does anything.

pub(crate) mod adb;
mod look;
mod ops;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use lintel_core::connect::dial_ik_with_suite;
use lintel_proto::TransportChannel;
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::runtime::listen::LinkSender;
use crate::runtime::pairing::{LinkOrigin, PairingContext};

type Key = [u8; 32];

/// The app's package names: the release, and a test build beside it.
const APPS: [&str; 2] = ["online.ta13.lintel", "online.ta13.lintel.dev"];
const TICK: Duration = Duration::from_millis(500);
/// The app is closed on the phone, or belongs to somebody else. Asking costs
/// one local round trip, so a phone that opens Lintel is found soon.
const AGAIN: Duration = Duration::from_secs(2);
/// After a link: long enough for it to show up as a route.
const SETTLE: Duration = Duration::from_secs(5);

/// A paired peer to dial, and whether its CPU has AES.
pub(crate) type Wanted = Vec<(Key, bool)>;

/// What the rest of the runtime sees.
pub(crate) struct Cable {
    /// Peers that lack a USB lane, or whose lane needs new keys.
    pub wanted: watch::Sender<Wanted>,
    /// On while the user looks for a device: then phones that wait to be paired
    /// are asked for too.
    pub looking: watch::Sender<bool>,
    pub phones: watch::Receiver<Vec<String>>,
    /// Phones with their pairing screen open.
    pub pairable: watch::Receiver<Vec<Pairable>>,
    /// The peer that answered last on each phone. Memory only.
    owners: Owners,
    addr: SocketAddr,
}

type Owners = Arc<Mutex<HashMap<String, Key>>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pairable {
    pub id: [u8; 16],
    serial: String,
    app: &'static str,
}

/// Names a row on screen. Not a secret and not sent anywhere.
fn id_of(serial: &str, app: &str) -> [u8; 16] {
    let half = |salt: u8| {
        let mut hasher = DefaultHasher::new();
        (salt, serial, app).hash(&mut hasher);
        hasher.finish().to_be_bytes()
    };
    let mut id = [0; 16];
    id[..8].copy_from_slice(&half(1));
    id[8..].copy_from_slice(&half(2));
    id
}

async fn reach(addr: SocketAddr, serial: &str, app: &str, end: &str) -> std::io::Result<TcpStream> {
    adb::tunnel(addr, serial, &format!("localabstract:{app}.{end}")).await
}

impl Cable {
    /// With `LINTEL_NO_ADB` set, no ADB server is ever asked.
    pub(crate) fn start(ctx: Arc<PairingContext>, link_tx: LinkSender) -> Self {
        Self::start_at(adb::ADB_ADDR, std::env::var_os("LINTEL_NO_ADB").is_none(), ctx, link_tx)
    }

    pub(crate) fn start_at(addr: SocketAddr, on: bool, ctx: Arc<PairingContext>, link_tx: LinkSender) -> Self {
        let (phones_tx, phones) = watch::channel(Vec::new());
        let (wanted, wanted_rx) = watch::channel(Vec::new());
        let (looking, looking_rx) = watch::channel(false);
        let (pairable_tx, pairable) = watch::channel(Vec::new());
        tokio::spawn(async move { if on { adb::follow(addr, phones_tx).await } else { phones_tx.closed().await } });
        let owners = Owners::default();
        tokio::spawn(dial(addr, ctx, link_tx, phones.clone(), wanted_rx, owners.clone()));
        tokio::spawn(look::look(addr, phones.clone(), looking_rx, pairable_tx));
        Self { wanted, looking, phones, pairable, owners, addr }
    }

    /// Phones to offer for pairing, without those whose peer is `here` already.
    pub(crate) fn strangers(&self, here: impl Fn(&Key) -> bool) -> Vec<[u8; 16]> {
        let owners = self.owners.lock().unwrap_or_else(PoisonError::into_inner);
        let known = |p: &&Pairable| !owners.get(&p.serial).is_some_and(&here);
        self.pairable.borrow().iter().filter(known).map(|p| p.id).collect()
    }

    /// A stream to the pairing screen of the phone behind row `id`.
    pub(crate) fn pairing_stream(
        &self,
        id: &[u8; 16],
    ) -> Option<impl Future<Output = std::io::Result<TcpStream>> + Send + 'static> {
        let phone = self.pairable.borrow().iter().find(|p| p.id == *id).cloned()?;
        let addr = self.addr;
        Some(async move { reach(addr, &phone.serial, phone.app, "pair").await })
    }
}

/// When to try a phone again, and which peer it turned out to be.
#[derive(Default)]
struct Phone {
    busy: bool,
    turn: usize,
    peer: Option<Key>,
    not_before: Option<Instant>,
}

impl Phone {
    /// The cable does not say whose phone it is, so peers take turns until one
    /// answers. A wrong guess costs nothing: only `adbd` gets to try here.
    fn pick(&mut self, wanted: &Wanted, now: Instant) -> Option<(Key, bool)> {
        if self.busy || wanted.is_empty() || self.not_before.is_some_and(|t| now < t) { return None; }
        let known = self.peer.and_then(|key| wanted.iter().find(|w| w.0 == key));
        let next = known.or_else(|| wanted.get(self.turn % wanted.len()))?;
        self.busy = true;
        Some(*next)
    }

    fn done(&mut self, key: Key, end: End, now: Instant) {
        (self.busy, self.not_before) = (false, Some(now + if end == End::Linked { SETTLE } else { AGAIN }));
        match end {
            End::Linked => self.peer = Some(key),
            // Another phone may be on this cable by now.
            End::Refused => (self.peer, self.turn) = (None, self.turn.wrapping_add(1)),
            End::Closed => {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Linked,
    /// The app is open there, but does not know us as this peer does.
    Refused,
    /// No Lintel is open on that phone.
    Closed,
}

async fn attempt(addr: SocketAddr, serial: &str, ctx: &PairingContext, (key, aes): (Key, bool), link_tx: &LinkSender) -> End {
    let mut end = End::Closed;
    for app in APPS {
        let Ok(stream) = reach(addr, serial, app, "usb").await else { continue };
        let me = ctx.identity();
        let suite = me.suite_for(aes);
        match dial_ik_with_suite(Box::new(stream), TransportChannel::Usb, &ctx.keys, key, &me, suite).await {
            Ok(link) => {
                let _ = link_tx.send((link, LinkOrigin::Ik, None));
                return End::Linked;
            }
            Err(_) => end = End::Refused,
        }
    }
    end
}

async fn dial(
    addr: SocketAddr,
    ctx: Arc<PairingContext>,
    link_tx: LinkSender,
    mut phones: watch::Receiver<Vec<String>>,
    mut wanted: watch::Receiver<Wanted>,
    owners: Owners,
) {
    let mut plan: HashMap<String, Phone> = HashMap::new();
    let mut attempts = JoinSet::new();
    let mut tick = tokio::time::interval(TICK);
    loop {
        let idle = phones.borrow().is_empty() || wanted.borrow().is_empty();
        tokio::select! {
            changed = phones.changed() => if changed.is_err() { return } else {
                // Unplugged and back: at once, whatever happened before.
                let now = phones.borrow_and_update().clone();
                plan.retain(|serial, phone| phone.busy || now.contains(serial));
                tick.reset_immediately();
            },
            changed = wanted.changed() => if changed.is_err() { return },
            _ = tick.tick(), if !idle => {
                let (now, peers) = (phones.borrow().clone(), wanted.borrow().clone());
                for serial in now {
                    let Some(peer) = plan.entry(serial.clone()).or_default().pick(&peers, Instant::now()) else { continue };
                    let (ctx, link_tx) = (ctx.clone(), link_tx.clone());
                    attempts.spawn(async move {
                        let end = attempt(addr, &serial, &ctx, peer, &link_tx).await;
                        (serial, peer.0, end)
                    });
                }
            }
            Some(Ok((serial, key, end))) = attempts.join_next() => {
                if end == End::Linked {
                    owners.lock().unwrap_or_else(PoisonError::into_inner).insert(serial.clone(), key);
                }
                plan.entry(serial).or_default().done(key, end, Instant::now());
            }
        }
    }
}
