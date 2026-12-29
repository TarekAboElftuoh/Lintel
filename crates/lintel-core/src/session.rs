//! Shared transfer types: link and transfer ids, replies and range sets.

use std::collections::BTreeMap;

use lintel_crypto::Secret;

use crate::error::{Code, CoreError};
use crate::wire::{Body, Message};

/// One connected channel inside an engine.
pub type LinkId = u32;

/// Frames to send. `None` means any link; so does a link that has since died.
pub type Outbox = Vec<(Option<LinkId>, Message)>;

/// Bit 31 of a transfer id is set iff its offerer has the larger static key.
const OWNER_BIT: u32 = 1 << 31;

pub fn new_transfer_id(local: &[u8; 32], remote: &[u8; 32]) -> Result<u32, CoreError> {
    let owner = if local > remote { OWNER_BIT } else { 0 };
    loop {
        let id = u32::from_be_bytes(*Secret::<4>::random()?.expose()) & !OWNER_BIT | owner;
        if id != 0 {
            return Ok(id);
        }
    }
}

/// Checks a transfer id that the peer offered.
pub fn check_offered_id(id: u32, local: &[u8; 32], remote: &[u8; 32]) -> Result<(), CoreError> {
    if id != 0 && (id & OWNER_BIT != 0) == (remote > local) {
        Ok(())
    } else {
        Err(CoreError::Violation("transfer id"))
    }
}

pub fn error_frame(transfer: u32, file: u32, code: Code) -> Message {
    Message::new(transfer, file, 0, Body::Error { code: code as u16 })
}

/// Sorted, merged, half-open byte ranges.
#[derive(Debug, Default, Clone)]
pub struct Ranges(BTreeMap<u64, u64>);

impl Ranges {
    pub fn insert(&mut self, start: u64, len: u64) {
        let (mut start, mut end) = (start, start.saturating_add(len));
        if start == end {
            return;
        }
        while let Some((&s, &e)) = self.0.range(..=end).next_back() {
            if e < start {
                break;
            }
            start = start.min(s);
            end = end.max(e);
            self.0.remove(&s);
        }
        self.0.insert(start, end);
    }

    pub fn remove(&mut self, start: u64, len: u64) {
        let end = start.saturating_add(len);
        while let Some((&s, &e)) = self.0.range(..end).next_back() {
            if e <= start {
                break;
            }
            self.0.remove(&s);
            if e > end {
                self.0.insert(end, e);
            }
            if s < start {
                self.0.insert(s, start);
                break;
            }
        }
    }

    /// The parts of `start..start + len` not in the set, as `(start, len)`.
    pub fn gaps(&self, start: u64, len: u64) -> Vec<(u64, u64)> {
        let end = start.saturating_add(len);
        let mut at = start;
        let mut out = Vec::new();
        // Nothing before the range that covers `start` can matter.
        let from = self.0.range(..=start).next_back();
        for (&s, &e) in self.0.range(from.map_or(start, |r| *r.0)..end) {
            if e <= at {
                continue;
            }
            if s > at {
                out.push((at, s - at));
            }
            at = e;
        }
        if at < end {
            out.push((at, end - at));
        }
        out
    }

    pub fn covers(&self, start: u64, len: u64) -> bool {
        self.gaps(start, len).is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_merge_split_and_gap() {
        let mut r = Ranges::default();
        r.insert(0, 10);
        r.insert(20, 10);
        assert_eq!(r.gaps(0, 40), vec![(10, 10), (30, 10)]);
        r.insert(10, 10);
        assert!(r.covers(0, 30));
        r.remove(5, 10);
        assert_eq!(r.gaps(0, 30), vec![(5, 10)]);
    }

    #[test]
    fn transfer_id_ownership() {
        let (low, high) = ([1; 32], [2; 32]);
        let id = new_transfer_id(&high, &low).unwrap();
        assert!(check_offered_id(id, &low, &high).is_ok());
        assert!(check_offered_id(id, &high, &low).is_err());
        assert!(check_offered_id(0, &high, &low).is_err());
    }
}
