//! Which peer to dial over Bluetooth, on which bonded device, and when.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Protocol §8.6: redial jittered 250 ms to 8 s.
pub(crate) const REDIAL_MIN: Duration = Duration::from_millis(250);
pub(crate) const REDIAL_MAX: Duration = Duration::from_secs(8);
/// While nothing says that the device is near and nobody waits for it: each
/// try keeps the radio busy for some seconds.
pub(crate) const AWAY_MAX: Duration = Duration::from_secs(60);

/// How often the bonded devices are listed while none of them is due: the user
/// may just have bonded one.
pub(crate) const LIST_AGAIN: Duration = Duration::from_secs(15);

/// Paired peers without a Bluetooth lane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub keys: Vec<[u8; 32]>,
    /// One of them is here on another lane, or bytes wait for it.
    pub rush: bool,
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

    /// Forgets devices that are no longer bonded.
    pub(crate) fn keep(&mut self, bonded: &[u64]) {
        self.0.retain(|address, device| device.busy || bonded.contains(address));
    }

    /// How long nothing is due: a hidden window must not wake the PC for nothing.
    /// What was due before now is linked, or was just picked.
    pub(crate) fn rest(&self, now: Instant) -> Duration {
        let idle = self.0.values().filter(|device| !device.busy).filter_map(|device| device.not_before);
        idle.filter(|at| *at > now).min().map_or(LIST_AGAIN, |at| (at - now).min(LIST_AGAIN))
    }

    /// Somebody waits for this lane now: no device keeps its old delay.
    pub(crate) fn hurry(&mut self) {
        for device in self.0.values_mut() {
            (device.failures, device.not_before) = (0, None);
        }
    }

    /// `jitter` spreads the delay over 75 % to 125 %, `most` caps it.
    pub(crate) fn done(&mut self, address: u64, key: [u8; 32], ok: bool, jitter: u8, most: Duration, now: Instant) {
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
        let base = REDIAL_MIN * (1 << device.failures.min(8));
        let spread = base * (192 + u32::from(jitter) / 2) / 256;
        device.not_before = Some(now + spread.clamp(REDIAL_MIN, most));
    }
}
