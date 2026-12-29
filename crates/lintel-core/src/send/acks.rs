use lintel_proto::resume::LEAF_SIZE;

use super::{Phase, Sender, WHOLE_TRANSFER};
use crate::error::CoreError;
use crate::events::{Event, Events};
use crate::integrity::leaf_range;
use crate::scheduler::{Scheduler, Span};
use crate::session::{LinkId, Outbox};
use crate::wire::{Body, Done, Message, ack};

impl Sender {
    pub fn on_message(
        &mut self,
        link: LinkId,
        msg: &Message,
        sched: &mut Scheduler,
        events: &mut Events,
        out: &mut Outbox,
    ) -> Result<(), CoreError> {
        if self.phase == Phase::Closed {
            return Ok(());
        }
        match msg.body {
            Body::Accept { .. } => {
                if self.phase == Phase::Offering {
                    self.phase = Phase::Sending;
                    events.emit(Event::Accepted { transfer: self.id });
                    self.advance(Some(link), out);
                }
            }
            Body::Decline { code } | Body::Abort { code } => {
                sched.cancel_transfer(self.id);
                self.fail(code, events);
            }
            Body::Error { code } if msg.file == WHOLE_TRANSFER => {
                sched.cancel_transfer(self.id);
                self.fail(code, events);
            }
            // A skipped file also gets `ACK(8)`.
            Body::Error { code } => {
                let index = msg.file as usize;
                let file = self.files.get_mut(index).ok_or_else(Self::violation)?;
                if !std::mem::replace(&mut file.reported, true) {
                    events.emit(Event::FileFailed {
                        transfer: self.id,
                        file: msg.file,
                        path: self.sources[index].rel.as_str().to_owned(),
                        code,
                    });
                }
            }
            Body::Ack { len, status } => {
                self.on_ack(link, msg.file, msg.offset, len, status, sched, events, out)?;
            }
            _ => return Err(Self::violation()),
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn on_ack(
        &mut self,
        link: LinkId,
        file: u32,
        offset: u64,
        len: u64,
        status: u8,
        sched: &mut Scheduler,
        events: &mut Events,
        out: &mut Outbox,
    ) -> Result<(), CoreError> {
        match status {
            ack::MANIFEST if self.batch.map(|(f, n)| (f, u64::from(n))) == Some((file, len)) => {
                self.batch = None;
                self.listed = (file as usize) + len as usize;
                let batch = self
                    .sources
                    .get(file as usize..self.listed)
                    .unwrap_or_default();
                let files = batch.iter().filter(|s| s.file.is_some()).count();
                self.unlisted = self.unlisted.saturating_sub(files);
                for index in file..self.listed as u32 {
                    self.activate(index, sched, out);
                }
                self.advance(Some(link), out);
            }
            ack::MANIFEST => {}
            ack::MANIFEST_COMPLETE if self.phase == Phase::ManifestDone => {
                self.phase = Phase::TransferDone;
                out.push((Some(link), self.message(0, 0, Body::Done(Done::Transfer))));
            }
            ack::MANIFEST_COMPLETE => {}
            ack::COMPLETE => {
                self.phase = Phase::Closed;
                sched.cancel_transfer(self.id);
                events.emit(Event::TransferComplete { transfer: self.id });
            }
            _ => {
                let size = self
                    .sources
                    .get(file as usize)
                    .and_then(|s| s.file)
                    .ok_or_else(Self::violation)?
                    .0;
                let partial = status == ack::COMMITTED && len != size;
                if partial || offset.checked_add(len).is_none_or(|end| end > size) {
                    return Err(Self::violation());
                }
                let span = Span {
                    transfer: self.id,
                    file,
                    offset,
                    len,
                };
                match status {
                    ack::STORED => sched.acked(link, span, self.now_hint(sched)),
                    ack::VERIFIED => sched.cancel(span),
                    ack::RESEND => {
                        sched.cancel(span);
                        sched.back_off(link);
                        sched.push_front(span);
                    }
                    _ => {
                        self.finish(file, status == ack::COMMITTED, sched, events);
                        self.advance(Some(link), out);
                        return Ok(());
                    }
                }
                self.note(file, offset, len, status, events);
            }
        }
        Ok(())
    }

    /// Updates what the receiver holds and queues leaves that became whole.
    fn note(&mut self, index: u32, offset: u64, len: u64, status: u8, events: &mut Events) {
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
            self.done += new;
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

    fn finish(&mut self, index: u32, ok: bool, sched: &mut Scheduler, events: &mut Events) {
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
