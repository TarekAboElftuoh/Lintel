//! The books: what the receiver holds, and files that are over.

use lintel_proto::resume::LEAF_SIZE;

use super::Sender;
use crate::events::{Event, Events};
use crate::integrity::leaf_range;
use crate::scheduler::{Scheduler, Span};
use crate::wire::ack;

impl Sender {
    /// Nothing about these bytes may change any more.
    pub(super) fn settled(&self, index: u32, offset: u64, len: u64) -> bool {
        self.files.get(index as usize).is_none_or(|f| {
            !f.active || f.finished || f.failed.is_some() || f.verified.covers(offset, len)
        })
    }

    /// Updates what the receiver holds and queues leaves that became whole.
    pub(super) fn note(
        &mut self,
        index: u32,
        offset: u64,
        len: u64,
        status: u8,
        events: &mut Events,
    ) {
        let Some(file) = self.files.get_mut(index as usize) else {
            return;
        };
        if status == ack::RESEND {
            // A stale digest must not be resent ahead of the new bytes.
            if len > 0 {
                for leaf in offset / LEAF_SIZE..=(offset + len - 1) / LEAF_SIZE {
                    file.digests.remove(&leaf);
                }
            }
            file.stored.remove(offset, len);
            file.verified.remove(offset, len);
            return;
        }
        let new: u64 = file.stored.gaps(offset, len).iter().map(|g| g.1).sum();
        file.stored.insert(offset, len);
        if status == ack::VERIFIED {
            file.verified.insert(offset, len);
        }
        self.progress(new, events);
        if len > 0 {
            for leaf in offset / LEAF_SIZE..=(offset + len - 1) / LEAF_SIZE {
                self.queue_leaf(index, leaf);
            }
        }
    }

    fn progress(&mut self, new: u64, events: &mut Events) {
        if new > 0 {
            self.done = self.done.saturating_add(new).min(self.total);
            let (transfer, done, total) = (self.id, self.done, self.total);
            events.emit(Event::Progress {
                transfer,
                done,
                total,
            });
        }
    }

    pub(super) fn queue_leaf(&mut self, index: u32, leaf: u64) {
        let size = self.sources.get(index as usize).and_then(|s| s.file);
        let Some(file) = self.files.get_mut(index as usize) else {
            return;
        };
        let whole = size
            .and_then(|(size, _)| leaf_range(size, leaf))
            .is_some_and(|(start, len)| file.stored.covers(start, len));
        if file.active && !file.finished && whole && file.queued.insert(leaf) {
            self.hash_queue.push_back((index, leaf));
        }
    }

    pub(super) fn finish(
        &mut self,
        index: u32,
        ok: bool,
        sched: &mut Scheduler,
        events: &mut Events,
    ) {
        let Some(file) = self.files.get_mut(index as usize) else {
            return;
        };
        if std::mem::replace(&mut file.finished, true) {
            return;
        }
        file.digests.clear();
        self.release_source(index);
        let Some(file) = self.files.get_mut(index as usize) else {
            return;
        };
        self.unfinished -= 1;
        let size = self.sources[index as usize].file.map_or(0, |f| f.0);
        let transfer = self.id;
        // Already committed or skipped there: nothing left to move.
        let left = file.stored.gaps(0, size).iter().map(|g| g.1).sum();
        file.stored.insert(0, size);
        self.progress(left, events);
        sched.cancel(Span {
            transfer,
            file: index,
            offset: 0,
            len: size,
        });
        if ok {
            events.emit(Event::FileVerified {
                transfer,
                file: index,
            });
        }
    }
}
