//! Routes each received frame to credit, clipboard, sender or receiver. The
//! route follows the frame's role; the id's owner bit must then agree.

use super::actor::Actor;
use crate::clip::Clip;
use crate::error::{Code, CoreError};
use crate::events::Event;
use crate::session::{LinkId, error_frame};
use crate::wire::{Body, Message};

impl Actor {
    pub(super) fn record(&mut self, link: LinkId, messages: Vec<Message>) {
        let Some(port) = self.ports.get(&link) else {
            return;
        };
        port.taken();
        let was_suspect = self.sched.is_suspect(link);
        self.sched.heard(link, self.now());
        for message in messages {
            if self.dispatch(link, message).is_err() {
                return self.down(link, true);
            }
        }
        // While every link was silent there was nowhere to repeat what waits on
        // the others. A stalled link is back only once an `ACK` says so.
        if was_suspect && !self.sched.is_suspect(link) && self.sched.any_suspect() {
            self.resend_soon();
        }
    }

    fn dispatch(&mut self, link: LinkId, msg: Message) -> Result<(), CoreError> {
        if !self.ports.contains_key(&link) {
            return Ok(());
        }
        // Ours to send if the offerer bit names us, theirs otherwise.
        let ours = (msg.transfer >> 31 == 1) == (self.local > self.peer);
        match msg.body {
            Body::Hello(_) => return Err(CoreError::Violation("second HELLO")),
            Body::Ping(token) => self
                .out
                .push((Some(link), Message::bare(Body::Pong(token)))),
            Body::Pong(_) => {}
            Body::Credit { granted } => self.sched.grant(link, granted)?,
            Body::Paths { seq, paths } => {
                if let Some(paths) = self.paths.on_remote(seq, paths, self.now())? {
                    self.events.emit(Event::PeerPaths { paths });
                }
            }
            Body::Cadence { max_silence_ms } => {
                self.sched.set_cadence(link, max_silence_ms);
                if max_silence_ms > 1_000
                    && (!self.senders.is_empty() || self.receiver.in_progress())
                {
                    self.sched.probe(self.now());
                }
            }
            Body::Abort { .. } if msg.transfer == 0 => self.abort_all(),
            Body::Clip {
                total,
                kind,
                ref bytes,
            } => {
                match self
                    .clip
                    .chunk(msg.transfer, msg.offset, total, kind, bytes)?
                {
                    Clip::Ready { kind, bytes } => self.events.emit(Event::Clip { kind, bytes }),
                    Clip::Disabled => {
                        let e = error_frame(msg.transfer, 0, Code::Unsupported);
                        self.out.push((Some(link), e));
                    }
                    Clip::Pending => {}
                }
            }
            // Channel errors name no transfer; the peer closes right after.
            Body::Error { .. } if msg.transfer == 0 => {}
            // These only ever come from an offerer: the receiver checks the id.
            Body::Offer { .. } | Body::Manifest(_) | Body::Range(_) | Body::Done(_) => {
                return self.receive(link, msg);
            }
            // These only ever answer an offer of ours.
            Body::Accept { .. } | Body::Decline { .. } | Body::Ack { .. } => {
                if !ours {
                    return Err(CoreError::Violation("transfer id"));
                }
                return self.answer(link, &msg);
            }
            Body::Abort { .. } | Body::Error { .. } if ours => return self.answer(link, &msg),
            // A clipboard refusal echoes our clip id.
            Body::Error { code } if code == Code::Unsupported as u16 => {}
            Body::Abort { .. } | Body::Error { .. } => return self.receive(link, msg),
        }
        Ok(())
    }

    /// A sender that already closed gets late frames; they are dropped.
    fn answer(&mut self, link: LinkId, msg: &Message) -> Result<(), CoreError> {
        if let Some(sender) = self.senders.get_mut(&msg.transfer) {
            sender.on_message(link, msg, &mut self.sched, &mut self.events, &mut self.out)?;
            sender.verified_changed(msg, &mut self.out);
        }
        Ok(())
    }

    fn receive(&mut self, link: LinkId, msg: Message) -> Result<(), CoreError> {
        let Some(port) = self.ports.get_mut(&link) else {
            return Ok(());
        };
        let (id, data) = match &msg.body {
            Body::Range(d) => (msg.transfer, d.len() as u64),
            _ => (msg.transfer, 0),
        };
        port.credit.consume(data)?;
        self.receiver
            .on_message(link, msg, &mut self.out, &mut self.events)?;
        // `on_message` has written the bytes, so they can be granted again.
        if data > 0 {
            self.bytes_moved();
            if self.paused.contains(&id) && self.receiver.is_active(id) {
                *self.withheld.entry((id, link)).or_default() += data;
            } else {
                self.release(link, data);
            }
        }
        Ok(())
    }

    pub(super) fn release(&mut self, link: LinkId, data: u64) {
        if let Some(port) = self.ports.get_mut(&link)
            && let Some(granted) = port.credit.release(data)
        {
            self.out
                .push((Some(link), Message::bare(Body::Credit { granted })));
        }
    }
}
