//! `DONE` frames: leaf, file, manifest and transfer completion.

use lintel_proto::resume::LEAF_SIZE;

use super::data::{BAD_FILE, reply};
use super::{Receiver, Slot};
use crate::error::CoreError;
use crate::events::Events;
use crate::integrity::leaf_range;
use crate::session::{LinkId, Outbox};
use crate::wire::{Done, ack};

impl Receiver {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn done(
        &mut self,
        link: LinkId,
        id: u32,
        index: u32,
        offset: u64,
        done: Done,
        out: &mut Outbox,
        events: &mut Events,
    ) -> Result<(), CoreError> {
        let rx = self.active.get_mut(&id).ok_or(BAD_FILE)?;
        match done {
            Done::Manifest(count) => {
                if count as usize != rx.entries.len() {
                    return Err(CoreError::Violation("manifest count"));
                }
                rx.manifest_complete = true;
                out.push(reply(
                    link,
                    id,
                    0,
                    0,
                    u64::from(count),
                    ack::MANIFEST_COMPLETE,
                ));
                self.try_complete(link, id, out, events);
            }
            Done::Transfer => {
                rx.transfer_done = true;
                self.try_complete(link, id, out, events);
            }
            Done::Leaf(digest) => {
                let (listed, slot) = rx.entries.get_mut(index as usize).ok_or(BAD_FILE)?;
                if listed.file.is_none() {
                    return Err(BAD_FILE);
                }
                let Slot::File(file) = slot else {
                    // The `ACK(8)` may have been lost with a link.
                    out.push(reply(link, id, index, 0, 0, ack::SKIPPED));
                    return Ok(());
                };
                let leaf = offset / LEAF_SIZE;
                if !offset.is_multiple_of(LEAF_SIZE) || offset >= file.size {
                    return Err(CoreError::Violation("leaf offset"));
                }
                if file.committed || file.is_verified(leaf) {
                    let len = leaf_range(file.size, leaf).map_or(0, |r| r.1);
                    out.push(reply(link, id, index, offset, len, ack::VERIFIED));
                } else if file.is_received(leaf) {
                    self.touch(id, index);
                    self.check_leaf(link, id, index, leaf, &digest, out, events);
                } else if file.was_rejected(leaf) {
                    // Ask again: the first `ACK(3)` may have been lost.
                    let len = leaf_range(file.size, leaf).map_or(0, |r| r.1);
                    out.push(reply(link, id, index, offset, len, ack::RESEND));
                } else {
                    file.hold_leaf(leaf, digest);
                }
            }
            Done::File(root) => {
                let (listed, slot) = rx.entries.get_mut(index as usize).ok_or(BAD_FILE)?;
                if listed.file.is_none() {
                    return Err(BAD_FILE);
                }
                match slot {
                    Slot::File(f) if f.committed => {
                        out.push(reply(link, id, index, 0, f.size, ack::COMMITTED));
                    }
                    Slot::File(_) => {
                        self.touch(id, index);
                        self.try_commit(link, id, index, root, out, events);
                    }
                    _ => out.push(reply(link, id, index, 0, 0, ack::SKIPPED)),
                }
            }
        }
        Ok(())
    }
}
