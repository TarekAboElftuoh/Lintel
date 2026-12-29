//! Caps on unauthenticated work: concurrent handshakes and pairing failures.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::error::CryptoError;

/// Incoming handshakes allowed at once.
pub const MAX_HANDSHAKES: usize = 8;
/// Failures that close pairing mode until the user reopens it.
pub const FAILURES_PER_OPENING: u32 = 3;
/// Failures within [`FAILURE_WINDOW`] that close pairing mode.
pub const FAILURES_PER_WINDOW: usize = 10;
pub const FAILURE_WINDOW: Duration = Duration::from_secs(3600);

/// The process-wide handshake counter. Keep one.
#[derive(Default)]
pub struct HandshakeSlots(Arc<AtomicUsize>);

/// Permission for one incoming handshake, released on drop.
pub struct HandshakeSlot(Arc<AtomicUsize>);

impl HandshakeSlots {
    pub fn acquire(&self) -> Result<HandshakeSlot, CryptoError> {
        self.0
            .try_update(Relaxed, Relaxed, |n| (n < MAX_HANDSHAKES).then(|| n + 1))
            .map_err(|_| CryptoError::Busy)?;
        Ok(HandshakeSlot(Arc::clone(&self.0)))
    }
}

impl Drop for HandshakeSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

/// One pairing attempt counted in advance, returned on success.
#[derive(Clone, Copy)]
pub(crate) struct Charge {
    at: Instant,
    opening: u64,
}

/// Pairing is off unless the user opened it on screen.
#[derive(Default)]
pub struct PairingMode {
    open: bool,
    failures: u32,
    opening: u64,
    recent: VecDeque<Instant>,
}

impl PairingMode {
    /// The user opened the pairing screen. Refused, and left closed, while the
    /// hourly failure cap is spent.
    pub fn open(&mut self, now: Instant) -> Result<(), CryptoError> {
        self.prune(now);
        if self.recent.len() >= FAILURES_PER_WINDOW {
            self.close();
            return Err(CryptoError::PairingClosed);
        }
        self.open = true;
        self.failures = 0;
        self.opening = self.opening.wrapping_add(1);
        Ok(())
    }

    /// The pairing screen closed or left the foreground.
    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn require_open(&self) -> Result<(), CryptoError> {
        if self.open {
            Ok(())
        } else {
            Err(CryptoError::PairingClosed)
        }
    }

    /// Gate for starting a new pairing flow. Unlike [`Self::charge`] it does not
    /// close a spent mode, so the last charged attempt can still finish.
    pub(crate) fn require_open_for_new(&self, now: Instant) -> Result<(), CryptoError> {
        self.require_open()?;
        let recent = self
            .recent
            .iter()
            .filter(|t| now.saturating_duration_since(**t) < FAILURE_WINDOW)
            .count();
        if self.failures >= FAILURES_PER_OPENING || recent >= FAILURES_PER_WINDOW {
            return Err(CryptoError::PairingClosed);
        }
        Ok(())
    }

    fn prune(&mut self, now: Instant) {
        self.recent
            .retain(|t| now.saturating_duration_since(*t) < FAILURE_WINDOW);
    }

    /// Counts an attempt as failed before a peer learns anything from it, so
    /// hanging up is not free. Taking the last attempt leaves the mode open so it
    /// can finish; asking for one more closes it.
    pub(crate) fn charge(&mut self, now: Instant) -> Result<Charge, CryptoError> {
        self.require_open()?;
        self.prune(now);
        if self.failures >= FAILURES_PER_OPENING || self.recent.len() >= FAILURES_PER_WINDOW {
            self.close();
            return Err(CryptoError::PairingClosed);
        }
        self.failures += 1;
        self.recent.push_back(now);
        Ok(Charge {
            at: now,
            opening: self.opening,
        })
    }

    /// The charged attempt succeeded.
    pub(crate) fn refund(&mut self, charge: Charge) {
        if let Some(index) = self.recent.iter().position(|t| *t == charge.at) {
            self.recent.remove(index);
        }
        if charge.opening == self.opening {
            self.failures = self.failures.saturating_sub(1);
        }
    }

    /// Closes the mode if no attempt is left.
    pub(crate) fn close_if_spent(&mut self) {
        if self.failures >= FAILURES_PER_OPENING || self.recent.len() >= FAILURES_PER_WINDOW {
            self.close();
        }
    }

    pub fn record_failure(&mut self, now: Instant) {
        self.prune(now);
        if self.recent.len() >= FAILURES_PER_WINDOW {
            self.recent.pop_front();
        }
        self.recent.push_back(now);
        self.failures = self.failures.saturating_add(1);
        if self.failures >= FAILURES_PER_OPENING || self.recent.len() >= FAILURES_PER_WINDOW {
            self.close();
        }
    }

    pub(crate) fn track<T>(
        &mut self,
        result: Result<T, CryptoError>,
        now: Instant,
    ) -> Result<T, CryptoError> {
        if result.is_err() {
            self.record_failure(now);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_charge_past_either_cap_closes_the_mode() {
        let now = Instant::now();
        let mut mode = PairingMode::default();
        mode.open(now).unwrap();
        for _ in 0..FAILURES_PER_OPENING {
            assert!(mode.charge(now).is_ok());
        }
        assert!(mode.is_open());
        assert!(mode.require_open_for_new(now).is_err());
        assert!(
            mode.is_open(),
            "the gate must not close an attempt in flight"
        );
        assert!(mode.charge(now).is_err());
        assert!(!mode.is_open());
    }

    #[test]
    fn a_spent_hour_refuses_reopening() {
        let now = Instant::now();
        let mut mode = PairingMode::default();
        for _ in 0..FAILURES_PER_WINDOW {
            mode.record_failure(now);
        }
        assert_eq!(mode.open(now), Err(CryptoError::PairingClosed));
        assert!(!mode.is_open());
        assert!(mode.open(now + FAILURE_WINDOW).is_ok());
    }
}
