//! Sliding anti-replay window over record nonces.

/// How far behind the newest nonce a record may arrive.
pub const WINDOW_BITS: u64 = 1024;
const WORDS: usize = (WINDOW_BITS / 64) as usize;

#[derive(Default)]
pub(super) struct ReplayWindow {
    seen: [u64; WORDS],
    /// One past the highest accepted nonce.
    next: u64,
}

impl ReplayWindow {
    fn slot(nonce: u64) -> (usize, u64) {
        let bit = nonce % WINDOW_BITS;
        ((bit / 64) as usize, 1 << (bit % 64))
    }

    pub(super) fn is_fresh(&self, nonce: u64) -> bool {
        if nonce >= self.next {
            return true;
        }
        let (word, mask) = Self::slot(nonce);
        self.next - nonce <= WINDOW_BITS && self.seen[word] & mask == 0
    }

    /// Call only after the record authenticated.
    pub(super) fn commit(&mut self, nonce: u64) {
        if nonce >= self.next {
            // Forget the slots the window moves over.
            if nonce - self.next >= WINDOW_BITS {
                self.seen = [0; WORDS];
            } else {
                for skipped in self.next..=nonce {
                    let (word, mask) = Self::slot(skipped);
                    self.seen[word] &= !mask;
                }
            }
            self.next = nonce.saturating_add(1);
        }
        let (word, mask) = Self::slot(nonce);
        self.seen[word] |= mask;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_repeats_and_records_behind_the_window() {
        let mut w = ReplayWindow::default();
        for n in [0, 2, 1, 5000] {
            assert!(w.is_fresh(n));
            w.commit(n);
            assert!(!w.is_fresh(n));
        }
        assert!(!w.is_fresh(5000 - WINDOW_BITS));
        assert!(w.is_fresh(5000 - WINDOW_BITS + 1));
        assert!(w.is_fresh(4999));
        w.commit(5000 + WINDOW_BITS - 1);
        assert!(!w.is_fresh(5000));
        assert!(w.is_fresh(5001));
    }
}
