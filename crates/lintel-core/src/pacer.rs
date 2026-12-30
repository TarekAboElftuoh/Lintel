//! Send pacing, per-link congestion window and `CREDIT` accounting.

use lintel_proto::TransportChannel;

use crate::error::CoreError;

/// Largest data unit cut from a file.
pub const UNIT: u64 = 64 * 1024;
/// Receive window granted per link.
pub const RECV_WINDOW: u64 = 8 << 20;
const RECV_WINDOW_RFCOMM: u64 = 128 * 1024;
/// §7 gives Android 16 MiB of receive buffers: three fast links and RFCOMM. Not
/// 8 MiB each: at 40 MB/s that is a queue of 200 ms, where senders back off.
const RECV_WINDOW_ANDROID: u64 = 4 << 20;
/// Unspent pacing time that may be caught up, so coarse timers cost nothing.
const BURST_NS: u64 = 20_000_000;

/// Monotonic pacer in nanoseconds since the engine started.
#[derive(Default)]
pub struct Pacer {
    rate: Option<u64>,
    next_ns: u64,
}

impl Pacer {
    pub fn new(bytes_per_sec: Option<u64>) -> Self {
        Self {
            rate: bytes_per_sec.filter(|r| *r > 0),
            next_ns: 0,
        }
    }

    pub fn ready(&self, now_ns: u64) -> bool {
        self.next_ns <= now_ns
    }

    pub fn spend(&mut self, len: u64, now_ns: u64) {
        if let Some(rate) = self.rate {
            let cost = u128::from(len) * 1_000_000_000 / u128::from(rate);
            let floor = now_ns.saturating_sub(BURST_NS);
            self.next_ns = self.next_ns.max(floor).saturating_add(cost as u64);
        }
    }
}

/// Bytes a new fast link is tried with. The window doubles per round trip until
/// this much is stored or the queue grows, so a bad link never traps much.
const PROBATION: u64 = 2 << 20;

/// Bytes a link may keep unacknowledged: grows additively after its probation,
/// halves on trouble.
#[derive(Debug, Clone, Copy)]
pub struct Congestion {
    window: u64,
    max: u64,
    /// Probation bytes still to be stored.
    probation: u64,
}

impl Congestion {
    pub fn new(kind: TransportChannel) -> Self {
        match kind {
            TransportChannel::BluetoothRfcomm => Self {
                window: UNIT,
                max: 2 * UNIT,
                probation: 0,
            },
            _ => Self {
                window: 4 * UNIT,
                max: RECV_WINDOW,
                probation: PROBATION,
            },
        }
    }

    pub fn window(&self) -> u64 {
        self.window
    }

    pub fn on_ack(&mut self, len: u64) {
        let grow = if self.on_probation() {
            len
        } else {
            (len.saturating_mul(UNIT) / self.window).max(1)
        };
        self.probation = self.probation.saturating_sub(len);
        self.window = self.window.saturating_add(grow).min(self.max);
    }

    pub fn on_probation(&self) -> bool {
        self.probation > 0
    }

    pub fn back_off(&mut self) {
        self.probation = 0;
        self.window = (self.window / 2).max(UNIT);
    }
}

/// Sender view of the peer's grant: monotonic total `RANGE` bytes allowed.
#[derive(Default)]
pub struct SendCredit {
    granted: u64,
    used: u64,
}

impl SendCredit {
    pub fn grant(&mut self, granted: u64) -> Result<(), CoreError> {
        if granted < self.granted {
            return Err(CoreError::Violation("CREDIT decreased"));
        }
        self.granted = granted;
        Ok(())
    }

    pub fn available(&self) -> u64 {
        self.granted - self.used
    }

    pub fn used(&self) -> u64 {
        self.used
    }

    pub fn take(&mut self, len: u64) {
        self.used += len.min(self.available());
    }

    /// Bytes taken but never sent.
    pub fn refund(&mut self, len: u64) {
        self.used = self.used.saturating_sub(len);
    }
}

/// Receiver side of one link's window.
pub struct RecvCredit {
    window: u64,
    granted: u64,
    received: u64,
    released: u64,
}

impl RecvCredit {
    pub fn new(kind: TransportChannel) -> Self {
        let window = match kind {
            TransportChannel::BluetoothRfcomm => RECV_WINDOW_RFCOMM,
            _ if cfg!(target_os = "android") => RECV_WINDOW_ANDROID,
            _ => RECV_WINDOW,
        };
        Self {
            window,
            granted: window,
            received: 0,
            released: 0,
        }
    }

    pub fn granted(&self) -> u64 {
        self.granted
    }

    pub fn received(&self) -> u64 {
        self.received
    }

    /// Counts `RANGE` bytes as they arrive.
    pub fn consume(&mut self, len: u64) -> Result<(), CoreError> {
        self.received = self.received.saturating_add(len);
        if self.received > self.granted {
            return Err(CoreError::Violation("CREDIT exceeded"));
        }
        Ok(())
    }

    /// Call once the bytes are on disk. Returns a new grant worth sending.
    pub fn release(&mut self, len: u64) -> Option<u64> {
        self.released = self.released.saturating_add(len);
        let next = self.released.saturating_add(self.window);
        (next - self.granted >= self.window / 4).then(|| {
            self.granted = next;
            next
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credit_is_monotonic_and_enforced() {
        let mut send = SendCredit::default();
        send.grant(100).unwrap();
        send.take(40);
        assert_eq!(send.available(), 60);
        assert!(send.grant(99).is_err());

        let mut recv = RecvCredit::new(TransportChannel::Usb);
        recv.consume(RECV_WINDOW).unwrap();
        assert!(recv.consume(1).is_err());
        assert_eq!(recv.release(RECV_WINDOW), Some(2 * RECV_WINDOW));
    }

    #[test]
    fn pacer_spaces_sends_and_window_backs_off() {
        let mut pacer = Pacer::new(Some(1_000_000));
        let start = 1_000_000_000;
        pacer.spend(1_000_000, start);
        assert!(!pacer.ready(start));
        assert!(pacer.ready(start + 1_000_000_000));
        let mut c = Congestion::new(TransportChannel::Usb);
        let before = c.window();
        c.back_off();
        assert_eq!(c.window(), before / 2);
        assert!(!c.on_probation());
    }
}
