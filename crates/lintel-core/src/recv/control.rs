use std::sync::Arc;

use lintel_proto::Manifest;
use lintel_proto::manifest::MAX_ENTRIES;

use super::entries::Listed;
use super::{MAX_ACTIVE, Receiver, Rx};
use crate::error::{Code, CoreError};
use crate::events::{Event, Events};
use crate::session::{LinkId, Outbox};
use crate::storage::{Conflict, FileSink};
use crate::wire::{Body, Message, WireEntry, ack};

impl Receiver {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn offer(
        &mut self,
        link: LinkId,
        id: u32,
        entries: u32,
        bytes: u64,
        title: String,
        out: &mut Outbox,
        events: &mut Events,
    ) {
        if let Some(rx) = self.active.get(&id) {
            if let Some(conflict) = rx.conflict {
                let accept = Body::Accept {
                    conflict: conflict as u8,
                };
                out.push((Some(link), Message::new(id, 0, 0, accept)));
            }
            return;
        }
        if self.active.len() >= MAX_ACTIVE && !self.close_orphans(events) {
            let code = Code::Busy as u16;
            out.push((Some(link), Message::new(id, 0, 0, Body::Decline { code })));
            return;
        }
        self.active.insert(
            id,
            Rx {
                conflict: None,
                sink: None,
                manifest: Manifest::new(id),
                entries: Vec::new(),
                tops: Default::default(),
                unfinished: 0,
                manifest_complete: false,
                transfer_done: false,
                orphaned: false,
                offered: bytes,
                done: 0,
            },
        );
        events.emit(Event::Offered {
            transfer: id,
            title,
            entries,
            bytes,
        });
        if let Some(conflict) = self.auto_accept {
            self.accept(id, conflict, out, events);
        }
    }

    /// The user's yes. Repeats are harmless.
    pub fn accept(&mut self, id: u32, conflict: Conflict, out: &mut Outbox, events: &mut Events) {
        if let Some(rx) = self.active.get_mut(&id) {
            if rx.conflict.is_none() {
                events.emit(Event::Accepted { transfer: id });
            }
            let conflict = *rx.conflict.get_or_insert(conflict);
            let accept = Body::Accept {
                conflict: conflict as u8,
            };
            out.push((None, Message::new(id, 0, 0, accept)));
        }
    }

    /// Accepts into `sink`, unless the transfer was already accepted.
    pub fn accept_into(
        &mut self,
        id: u32,
        sink: Arc<dyn FileSink>,
        out: &mut Outbox,
        events: &mut Events,
    ) {
        if let Some(rx) = self.active.get_mut(&id)
            && rx.conflict.is_none()
        {
            rx.sink = Some(sink);
            // The wire needs a choice; the sink makes the real one.
            self.accept(id, Conflict::KeepBoth, out, events);
        }
    }

    pub fn decline(&mut self, id: u32, out: &mut Outbox, events: &mut Events) {
        let code = Code::Declined as u16;
        out.push((None, Message::new(id, 0, 0, Body::Decline { code })));
        self.close(id, Some(code), events);
    }

    pub(super) fn manifest(
        &mut self,
        link: LinkId,
        id: u32,
        first: u32,
        entries: Vec<WireEntry>,
        out: &mut Outbox,
        events: &mut Events,
    ) -> Result<(), CoreError> {
        const BAD: CoreError = CoreError::Violation("manifest order");
        let rx = self.active.get(&id).filter(|rx| rx.conflict.is_some());
        let next = rx.ok_or(BAD)?.entries.len();
        let (first_at, count) = (first as usize, entries.len());
        let complete = self.active.get(&id).is_some_and(|r| r.manifest_complete);
        if first_at > next || (complete && first_at >= next) {
            return Err(BAD);
        }
        if first_at < next {
            // A failover retry must repeat exactly what was listed.
            let rx = self.active.get(&id).ok_or(BAD)?;
            let end = first_at.checked_add(count).ok_or(BAD)?;
            let old = rx.entries.get(first_at..end).ok_or(BAD)?;
            if old.iter().map(|e| e.0).ne(entries.iter().map(Listed::of)) {
                return Err(BAD);
            }
        } else {
            if next.saturating_add(count) > MAX_ENTRIES {
                self.fail(id, Code::Limit, out, events);
                return Ok(());
            }
            for entry in entries {
                let mut added = self.add_entry(id, &entry, events);
                if added == Err(Code::Busy) && self.close_orphans(events) {
                    added = self.add_entry(id, &entry, events);
                }
                if let Err(code) = added {
                    self.fail(id, code, out, events);
                    return Ok(());
                }
            }
        }
        self.report_entries(link, id, first_at, count, out);
        let body = Body::Ack {
            len: count as u64,
            status: ack::MANIFEST,
        };
        out.push((Some(link), Message::new(id, first, 0, body)));
        Ok(())
    }
}
