//! Opens every IP lane that a paired device can have, one per channel type, and
//! renews lanes whose keys are about to expire (protocol §5, §8).
//!
//! Beacons are anonymous, so dialing one is a guess at who sent it. A wrong
//! guess counts in the other device's handshake backoff, which would also delay
//! a later pairing: that is why refusals are few and far apart.

mod dial;

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use lintel_core::wire::PeerPath;

use crate::port::Channel;

type Key = [u8; 32];

/// Refused dials per address before it is left alone for [`REST`]. Three cost
/// a backoff of 4 s on the other side, which forgets them during the rest.
const MAX_REFUSED: u32 = 3;
const REST: Duration = Duration::from_secs(900);
/// After a refusal: longer than the backoff it caused there.
const AFTER_REFUSAL: Duration = Duration::from_secs(2);
const GUESS_GAP: Duration = Duration::from_secs(5);
/// Protocol §8.6 for a device whose address is known.
const REDIAL_MIN: Duration = Duration::from_millis(250);
const REDIAL_MAX: Duration = Duration::from_secs(8);
/// A new link needs this long at most to show up as a route.
const SETTLE: Duration = Duration::from_secs(2);
const MAX_PATHS: usize = 256;
/// At once: anyone on the network can fake beacons for addresses that are not theirs.
const MAX_DIALS: usize = 6;

/// A paired device and the lanes it has. The likeliest guess comes first.
pub(crate) struct Peer {
    pub key: Key,
    pub lanes: Vec<Channel>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Job {
    pub key: Key,
    pub addr: SocketAddr,
    pub channel: Channel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Linked,
    /// It answered, but not as the device we took it for.
    Refused,
    /// It was reached, then nothing came back.
    Silent,
    Unreachable,
}

/// What is known about who is at an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Who {
    /// Only an anonymous beacon.
    Guess,
    /// The device authenticated from there before.
    Known,
    /// And has another lane right now, so it still trusts this PC.
    Linked,
}

#[derive(Default)]
struct Path {
    port: u16,
    busy: bool,
    refused: u32,
    unreachable: u32,
    not_before: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Lanes {
    paths: HashMap<IpAddr, Path>,
    /// Where a device listens, by channel. Memory only.
    listens: HashMap<(Key, Channel), SocketAddr>,
    /// Lanes that this side dialed, so this side renews them.
    ours: HashSet<(Key, Channel)>,
    renew: HashMap<(Key, Channel), SocketAddr>,
    /// Latest encrypted `PATHS` list per paired peer.
    peer_paths: HashMap<Key, Vec<PeerPath>>,
}

impl Lanes {
    /// What to dial now, each marked as under way. `known` says who
    /// authenticated from an address before; `guess` allows the others.
    pub fn next(
        &mut self,
        seen: &[(SocketAddr, Channel)],
        known: &HashMap<IpAddr, Key>,
        peers: &[Peer],
        guess: bool,
        now: Instant,
    ) -> Vec<Job> {
        let mut jobs: Vec<Job> = Vec::new();
        let renew: Vec<Job> =
            self.renew.iter().map(|(&(key, channel), &addr)| Job { key, addr, channel }).collect();
        for job in renew {
            if self.free(job.addr, true, now) { jobs.push(job); }
        }
        // Known devices first: fakes must not use up the slots.
        let mut seen = seen.to_vec();
        seen.sort_by_key(|(addr, _)| !known.contains_key(&addr.ip()));
        for (addr, channel) in seen {
            let lacks = |p: &&Peer| !p.lanes.contains(&channel);
            let owner = known.get(&addr.ip()).and_then(|key| peers.iter().find(|p| p.key == *key));
            // One lane per type: a second address of that type is no gain.
            let key = match owner {
                Some(peer) => {
                    let listens = self.listens.entry((peer.key, channel)).or_insert(addr);
                    let missing = Some(peer).filter(lacks).map(|p| p.key);
                    // A pairing screen beacons another port; the lane's own stays.
                    if missing.is_some() { *listens = addr; }
                    missing
                }
                None if guess => {
                    let open: Vec<Key> = peers.iter().filter(lacks).map(|p| p.key).collect();
                    let tried = self.paths.get(&addr.ip()).map_or(0, |p| p.refused) as usize;
                    (!open.is_empty()).then(|| open[tried % open.len()])
                }
                None => None,
            };
            let Some(key) = key else { continue };
            let taken = jobs.iter().any(|j| j.key == key && j.channel == channel);
            if !taken && self.free(addr, owner.is_some(), now) {
                jobs.push(Job { key, addr, channel });
            }
        }
        if self.paths.len() > MAX_PATHS {
            self.paths.retain(|_, p| p.busy || p.not_before.is_some_and(|t| now < t));
        }
        jobs
    }

    /// Whether `addr` may be dialed now; if so it is under way from here on.
    fn free(&mut self, addr: SocketAddr, known: bool, now: Instant) -> bool {
        if self.paths.values().filter(|p| p.busy).count() >= MAX_DIALS { return false; }
        let path = self.paths.entry(addr.ip()).or_default();
        if known && path.port != addr.port() && !path.busy {
            // The app there was started again, and remembers no failures.
            *path = Path::default();
        }
        if path.busy || path.not_before.is_some_and(|t| now < t) { return false; }
        (path.busy, path.port) = (true, addr.port());
        true
    }

    /// `jitter` spreads redials over 75 % to 125 %.
    pub fn done(&mut self, job: Job, who: Who, outcome: Outcome, jitter: u8, now: Instant) {
        let path = self.paths.entry(job.addr.ip()).or_default();
        path.busy = false;
        let wait = match outcome {
            Outcome::Linked => {
                (path.refused, path.unreachable) = (0, 0);
                self.listens.insert((job.key, job.channel), job.addr);
                self.ours.insert((job.key, job.channel));
                SETTLE
            }
            // It may have counted our silence too, so a guess is spent.
            Outcome::Silent if who == Who::Guess => return self.done(job, who, Outcome::Refused, jitter, now),
            // No long rest while it plainly still knows us.
            Outcome::Refused if who == Who::Linked => REDIAL_MAX,
            Outcome::Refused => {
                path.refused += 1;
                if path.refused >= MAX_REFUSED {
                    path.refused = 0;
                    REST
                } else {
                    let first = if who == Who::Known { AFTER_REFUSAL } else { GUESS_GAP };
                    first * path.refused
                }
            }
            Outcome::Unreachable | Outcome::Silent if who != Who::Guess => {
                path.unreachable = path.unreachable.saturating_add(1);
                let base = (REDIAL_MIN * (1 << path.unreachable.min(6))).min(REDIAL_MAX);
                (base * (192 + u32::from(jitter) / 2) / 256).clamp(REDIAL_MIN, REDIAL_MAX)
            }
            // Nothing was counted against us there.
            Outcome::Unreachable | Outcome::Silent => GUESS_GAP,
        };
        path.not_before = Some(now + wait);
    }

    /// Adapters came or went: known devices are tried again at once.
    pub fn network_changed(&mut self, known: &HashMap<IpAddr, Key>) {
        self.paths.retain(|ip, p| p.busy || !known.contains_key(ip));
    }

    /// The keys of a lane run out in a few minutes. Only the side that dialed
    /// it dials again; the engine then swaps the two.
    pub fn renew(&mut self, key: Key, channel: Channel) {
        if self.ours.contains(&(key, channel))
            && let Some(&addr) = self.listens.get(&(key, channel))
        {
            if let Some(path) = self.paths.get_mut(&addr.ip()) { path.not_before = None; }
            self.renew.insert((key, channel), addr);
        }
    }

    /// A lane of this type was swapped or lost.
    pub fn changed(&mut self, key: Key, channel: Channel) {
        self.renew.remove(&(key, channel));
    }

    /// Replaces the encrypted `PATHS` list of `key` and clears backoff on its addresses.
    pub fn set_peer_paths(&mut self, key: Key, paths: Vec<PeerPath>) {
        for p in &paths { if let Some(s) = self.paths.get_mut(&p.ip) { s.not_before = None; } }
        if paths.is_empty() { self.peer_paths.remove(&key); } else { self.peer_paths.insert(key, paths); }
    }

    pub fn advertises(&self, key: &Key, ip: IpAddr) -> bool {
        self.peer_paths.get(key).is_some_and(|list| list.iter().any(|p| p.ip == ip))
    }

    /// User asked to connect or send: allows one immediate retry without resetting refusal counts.
    pub fn nudge(&mut self) {
        self.paths.values_mut().filter(|p| !p.busy).for_each(|p| p.not_before = None);
    }

    /// Authenticated pairing succeeded: clears any stale rest on that peer's addresses.
    pub fn clear_for(&mut self, known: &HashMap<IpAddr, Key>, key: &Key) {
        self.paths.retain(|ip, p| p.busy || known.get(ip) != Some(key));
    }

    pub fn forget(&mut self, key: &Key) {
        self.listens.retain(|(k, _), _| k != key);
        self.ours.retain(|(k, _)| k != key);
        self.renew.retain(|(k, _), _| k != key);
        self.peer_paths.remove(key);
    }
}
