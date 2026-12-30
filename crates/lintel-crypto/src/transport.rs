//! One channel's AEAD keys, nonces, replay window and usage caps.
//!
//! Nonces come only from this channel's counter, never from offsets or retries.
//! Any authentication failure closes the channel for good.

mod window;

use std::sync::Mutex;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{Duration, Instant};

use lintel_proto::TransportChannel;
use lintel_proto::channel::{
    AEAD_TAG_LEN as TAG_LEN, MAX_PLAINTEXT, MAX_RECORD_LEN, RECORD_NONCE_LEN,
};
use snow::StatelessTransportState;
use zeroize::Zeroizing;

use crate::error::CryptoError;
use window::ReplayWindow;
pub use window::WINDOW_BITS;

const GIB: u64 = 1 << 30;

// A full record, nonce included, must fit the wire's `u16` length.
const _: () = assert!(RECORD_NONCE_LEN + MAX_PLAINTEXT + TAG_LEN <= MAX_RECORD_LEN);

/// Usage caps for each direction. `soft_*` asks for a new handshake; `hard_*`
/// closes the channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub soft_bytes: u64,
    pub hard_bytes: u64,
    pub soft_records: u64,
    pub hard_records: u64,
    pub soft_age: Duration,
    pub hard_age: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            soft_bytes: 64 * GIB,
            hard_bytes: 128 * GIB,
            soft_records: (1 << 24) - (1 << 16),
            hard_records: 1 << 24,
            soft_age: Duration::from_secs(55 * 60),
            hard_age: Duration::from_secs(60 * 60),
        }
    }
}

/// One encrypted record. The I/O layer carries the nonce beside the ciphertext.
#[derive(Clone, PartialEq, Eq)]
pub struct Record {
    pub nonce: u64,
    pub ciphertext: Vec<u8>,
}

/// An established channel. `seal` may run on several threads at once.
pub struct Channel {
    state: StatelessTransportState,
    transport: TransportChannel,
    limits: Limits,
    born: Instant,
    tx_nonce: AtomicU64,
    tx_bytes: AtomicU64,
    rx_bytes: AtomicU64,
    rx_top: AtomicU64,
    window: Mutex<ReplayWindow>,
    closed: AtomicBool,
}

impl Channel {
    pub(crate) fn new(
        state: StatelessTransportState,
        transport: TransportChannel,
        now: Instant,
    ) -> Self {
        Self {
            state,
            transport,
            limits: Limits::default(),
            born: now,
            tx_nonce: AtomicU64::new(0),
            tx_bytes: AtomicU64::new(0),
            rx_bytes: AtomicU64::new(0),
            rx_top: AtomicU64::new(0),
            window: Mutex::default(),
            closed: AtomicBool::new(false),
        }
    }

    /// Lowers caps. A cap can never be raised.
    pub fn tighten_limits(&mut self, other: Limits) {
        let l = &mut self.limits;
        l.soft_bytes = l.soft_bytes.min(other.soft_bytes);
        l.hard_bytes = l.hard_bytes.min(other.hard_bytes);
        l.soft_records = l.soft_records.min(other.soft_records);
        l.hard_records = l.hard_records.min(other.hard_records);
        l.soft_age = l.soft_age.min(other.soft_age);
        l.hard_age = l.hard_age.min(other.hard_age);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Acquire)
    }

    pub fn close(&self) {
        self.closed.store(true, Release);
    }

    /// True when it is time to run a new `IK` handshake.
    pub fn needs_rekey(&self, now: Instant) -> bool {
        let l = &self.limits;
        now.saturating_duration_since(self.born) >= l.soft_age
            || self.tx_nonce.load(Relaxed) >= l.soft_records
            || self.rx_top.load(Relaxed) >= l.soft_records
            || self.tx_bytes.load(Relaxed) >= l.soft_bytes
            || self.rx_bytes.load(Relaxed) >= l.soft_bytes
    }

    fn fail(&self, error: CryptoError) -> CryptoError {
        self.close();
        error
    }

    fn check_usable(&self, now: Instant) -> Result<(), CryptoError> {
        if self.is_closed() {
            Err(CryptoError::Closed)
        } else if now.saturating_duration_since(self.born) >= self.limits.hard_age {
            Err(self.fail(CryptoError::CapReached))
        } else {
            Ok(())
        }
    }

    /// Adds `len` to `counter` unless that passes the byte cap.
    fn reserve(&self, counter: &AtomicU64, len: usize) -> Result<(), CryptoError> {
        let max = self.limits.hard_bytes;
        counter
            .try_update(Relaxed, Relaxed, |used| {
                used.checked_add(len as u64).filter(|total| *total <= max)
            })
            .map(drop)
            .map_err(|_| self.fail(CryptoError::CapReached))
    }

    pub fn seal(&self, plaintext: &[u8], now: Instant) -> Result<Record, CryptoError> {
        let mut ciphertext = Vec::new();
        let nonce = self.seal_into(plaintext, now, &mut ciphertext)?;
        Ok(Record { nonce, ciphertext })
    }

    /// Appends the ciphertext to `out` and returns its nonce. On an error `out`
    /// is as it was.
    pub fn seal_into(
        &self,
        plaintext: &[u8],
        now: Instant,
        out: &mut Vec<u8>,
    ) -> Result<u64, CryptoError> {
        self.check_usable(now)?;
        if plaintext.len() > self.transport.max_plaintext() {
            return Err(CryptoError::TooLarge);
        }
        self.reserve(&self.tx_bytes, plaintext.len())?;
        let max = self.limits.hard_records;
        let nonce = self
            .tx_nonce
            .try_update(Relaxed, Relaxed, |n| (n < max).then(|| n + 1))
            .map_err(|_| self.fail(CryptoError::CapReached))?;
        let start = out.len();
        out.resize(start + plaintext.len() + TAG_LEN, 0);
        match self
            .state
            .write_message(nonce, plaintext, &mut out[start..])
        {
            Ok(n) => out.truncate(start + n),
            Err(_) => {
                out.truncate(start);
                return Err(self.fail(CryptoError::Auth));
            }
        }
        Ok(nonce)
    }

    pub fn open(&self, record: &Record, now: Instant) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        let mut plaintext = Zeroizing::new(Vec::new());
        self.open_into(record.nonce, &record.ciphertext, now, &mut plaintext)?;
        Ok(plaintext)
    }

    /// Opens a record into `plaintext`, which it replaces. A repeated nonce is
    /// refused without touching the keys; the window moves only after
    /// authentication succeeds. After an error `plaintext` holds nothing of use.
    pub fn open_into(
        &self,
        nonce: u64,
        ciphertext: &[u8],
        now: Instant,
        plaintext: &mut Zeroizing<Vec<u8>>,
    ) -> Result<(), CryptoError> {
        self.check_usable(now)?;
        let len = ciphertext.len();
        if len < TAG_LEN || len - TAG_LEN > self.transport.max_plaintext() {
            return Err(self.fail(CryptoError::TooLarge));
        }
        if nonce >= self.limits.hard_records {
            return Err(self.fail(CryptoError::CapReached));
        }
        let mut window = self
            .window
            .lock()
            .map_err(|_| self.fail(CryptoError::Closed))?;
        if self.is_closed() {
            return Err(CryptoError::Closed);
        }
        if !window.is_fresh(nonce) {
            return Err(CryptoError::Replay);
        }
        // Growing by itself would leave the old bytes behind, unwiped.
        if plaintext.capacity() < len {
            *plaintext = Zeroizing::new(Vec::with_capacity(len));
        }
        // snow may want room for the whole input in the output buffer.
        plaintext.resize(len, 0);
        let n = self
            .state
            .read_message(nonce, ciphertext, plaintext)
            .map_err(|_| self.fail(CryptoError::Auth))?;
        plaintext.truncate(n);
        self.reserve(&self.rx_bytes, n)?;
        window.commit(nonce);
        self.rx_top.fetch_max(nonce + 1, Relaxed);
        Ok(())
    }
}
