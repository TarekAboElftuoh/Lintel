use lintel_proto::resume::LEAF_SIZE;

use super::{Phase, Sender, WHOLE_TRANSFER};
use crate::error::CoreError;
use crate::events::{Event, Events};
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
                // Digests cover whole leaves, so `ACK(2)` and `ACK(3)` do too.
                // Anything finer would only cut the queues into crumbs.
                let leaves = offset.is_multiple_of(LEAF_SIZE)
                    && len > 0
                    && ((offset + len).is_multiple_of(LEAF_SIZE) || offset + len == size);
                if matches!(status, ack::VERIFIED | ack::RESEND)
                    && (!leaves || (status == ack::RESEND && len > LEAF_SIZE))
                {
                    return Err(Self::violation());
                }
                let span = Span {
                    transfer: self.id,
                    file,
                    offset,
                    len,
                };
                match status {
                    // Bytes that were never queued or sent are not noted, so a
                    // made-up `ACK(1)` cannot riddle the books with holes.
                    ack::STORED => {
                        if !sched.acked(link, span, self.now_hint(sched)) {
                            return Ok(());
                        }
                    }
                    ack::VERIFIED => {
                        sched.cancel(span);
                    }
                    // A late one must not undo what has been verified since.
                    ack::RESEND if self.settled(file, offset, len) => return Ok(()),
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
}
