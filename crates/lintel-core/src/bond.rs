//! Which links of one peer belong together (protocol §8.1-2): one group at a
//! time, one active link per channel type.

use std::collections::HashMap;
use std::time::Instant;

use lintel_crypto::handshake::HANDSHAKE_DEADLINE;
use lintel_proto::TransportChannel;

use crate::session::LinkId;

struct Active {
    link: LinkId,
    /// This side dialed it.
    dialed: bool,
    since: Instant,
}

#[derive(Default)]
pub struct Group {
    id: [u8; 16],
    active: HashMap<TransportChannel, Active>,
}

impl Group {
    /// Adds an authenticated link and returns the links it replaces: every
    /// link of a stale group, or the older link of the same channel type.
    ///
    /// `None` refuses it: both sides dialed at once and protocol §3 keeps the
    /// other one. `tie` is `(keep_own_dial, rekey)`; a rekey always replaces,
    /// and so does a link that is older than any simultaneous dial could be.
    pub fn admit(
        &mut self,
        group: [u8; 16],
        kind: TransportChannel,
        link: LinkId,
        dialed: bool,
        tie: (bool, bool),
    ) -> Option<Vec<LinkId>> {
        let (keep_own, rekey) = tie;
        let mut stale = Vec::new();
        if group != self.id {
            stale.extend(self.active.drain().map(|(_, a)| a.link));
            self.id = group;
        }
        if let Some(old) = self.active.get(&kind)
            && !rekey
            && old.dialed != dialed
            && dialed != keep_own
            && old.since.elapsed() < HANDSHAKE_DEADLINE
        {
            return None;
        }
        let since = Instant::now();
        let new = Active {
            link,
            dialed,
            since,
        };
        stale.extend(self.active.insert(kind, new).map(|a| a.link));
        Some(stale)
    }

    /// The peer app restarted (or this is its first link).
    pub fn is_new(&self, group: [u8; 16]) -> bool {
        group != self.id
    }

    pub fn remove(&mut self, link: LinkId) {
        self.active.retain(|_, a| a.link != link);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TransportChannel::{Usb, WifiLan};

    #[test]
    fn replaces_same_type_and_stale_group() {
        let mut g = Group::default();
        let mut admit = |group, kind, link| g.admit([group; 16], kind, link, true, (true, false));
        assert_eq!(admit(1, WifiLan, 1), Some(vec![]));
        assert_eq!(admit(1, Usb, 2), Some(vec![]));
        assert_eq!(admit(1, WifiLan, 3), Some(vec![1]));
        let mut stale = admit(2, Usb, 4).unwrap();
        stale.sort_unstable();
        assert_eq!(stale, vec![2, 3]);
    }

    /// Both sides must keep the same connection, whatever order they admit in.
    #[test]
    fn simultaneous_dial_keeps_the_smaller_keys_connection() {
        // Connection A was dialed by the smaller key, B by the larger one.
        for keep_own in [true, false] {
            for a_first in [true, false] {
                let mut g = Group::default();
                let mut kept = 0;
                for link in if a_first { [1, 2] } else { [2, 1] } {
                    let dialed = (link == 1) == keep_own;
                    let tie = (keep_own, false);
                    if g.admit([1; 16], WifiLan, link, dialed, tie).is_some() {
                        kept = link;
                    }
                }
                assert_eq!(kept, 1, "keep_own {keep_own}, a_first {a_first}");
            }
        }
        // A rekey dialed by the losing side still replaces.
        let mut g = Group::default();
        g.admit([1; 16], WifiLan, 1, true, (true, false)).unwrap();
        let rekey = g.admit([1; 16], WifiLan, 2, false, (true, true));
        assert_eq!(rekey, Some(vec![1]));
    }
}
