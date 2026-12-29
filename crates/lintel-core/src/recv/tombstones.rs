//! Transfers that are over, still answered when a late frame arrives. A link
//! may be quiet for up to 30 s and then deliver everything it held.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// This many are kept however old they are, for a retry after a long break.
const KEPT: usize = 64;
/// Beyond that, each stays at least this long.
const HELD: Duration = Duration::from_secs(60);
/// And never more than this.
const MOST: usize = 4096;

#[derive(Default)]
pub(super) struct Tombstones {
    /// Failure code by id; `None` means completed.
    ended: HashMap<u32, Option<u16>>,
    order: VecDeque<(u32, Instant)>,
}

impl Tombstones {
    pub fn get(&self, id: u32) -> Option<Option<u16>> {
        self.ended.get(&id).copied()
    }

    pub fn push(&mut self, id: u32, failed: Option<u16>, now: Instant) {
        while let Some(&(old, at)) = self.order.front() {
            let aged = self.order.len() >= KEPT && now.saturating_duration_since(at) >= HELD;
            if !aged && self.order.len() < MOST {
                break;
            }
            self.order.pop_front();
            self.ended.remove(&old);
        }
        if self.ended.insert(id, failed).is_none() {
            self.order.push_back((id, now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_endings_within_the_silent_window_are_all_remembered() {
        let (mut t, start) = (Tombstones::default(), Instant::now());
        for id in 1..=1_000 {
            t.push(id, None, start + Duration::from_millis(u64::from(id)));
        }
        assert_eq!(t.get(1), Some(None));
        // Old ones go once they are both old and many.
        t.push(1_001, Some(9), start + HELD + Duration::from_secs(2));
        assert_eq!(t.get(1), None);
        assert_eq!(t.order.len(), KEPT);
        assert_eq!(t.get(1_001), Some(Some(9)));
        // A few are kept for as long as it takes.
        t.push(1_002, None, start + HELD * 100);
        assert_eq!(t.get(1_001), Some(Some(9)));
    }

    #[test]
    fn a_flood_stays_bounded() {
        let (mut t, now) = (Tombstones::default(), Instant::now());
        for id in 0..3 * MOST as u32 {
            t.push(id, None, now);
        }
        assert_eq!((t.order.len(), t.ended.len()), (MOST, MOST));
    }
}
