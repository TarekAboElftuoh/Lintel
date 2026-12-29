//! From a verified file to a committed one. The file is first flushed to disk
//! outside the receiver, which only says what to flush and hears the result.

use std::fs::File;
use std::io;

use super::data::reply;
use super::file::Durable;
use super::{Receiver, Slot};
use crate::error::{Code, CoreError};
use crate::events::{Event, Events};
use crate::integrity::file_root;
use crate::session::{LinkId, Outbox};
use crate::storage::Conflict;
use crate::wire::ack;

/// Ticks a failed flush or rename is tried again: scanners hold fresh files
/// briefly.
const COMMIT_TRIES: u8 = 8;

/// Names the file a flush belongs to.
#[derive(Clone, Copy)]
pub struct SyncTicket {
    link: LinkId,
    id: u32,
    index: u32,
    root: [u8; 32],
}

impl Receiver {
    pub(super) fn try_commit(
        &mut self,
        link: LinkId,
        id: u32,
        index: u32,
        root: [u8; 32],
        out: &mut Outbox,
        events: &mut Events,
    ) {
        let Some(rx) = self.active.get_mut(&id) else {
            return;
        };
        let conflict = rx.conflict.unwrap_or(Conflict::KeepBoth);
        let Some((_, Slot::File(file))) = rx.entries.get_mut(index as usize) else {
            return;
        };
        if file.committed {
            return;
        }
        if !file.all_verified() {
            file.held_root = Some(root);
            return;
        }
        if file_root(file.digests.values()) != root {
            return self.skip_file(link, id, index, Code::DigestMismatch, out, events);
        }
        let ticket = SyncTicket {
            link,
            id,
            index,
            root,
        };
        match file.durable {
            Durable::No => {
                file.durable = Durable::Syncing;
                self.unsynced.push_back(ticket);
                return;
            }
            Durable::Syncing => return,
            Durable::Yes => {}
        }
        match file.part.commit(&mut self.inbox, conflict) {
            Ok(true) => {
                file.committed = true;
                file.digests.clear();
                rx.unfinished -= 1;
                out.push(reply(link, id, index, 0, file.size, ack::COMMITTED));
                events.emit(Event::FileVerified {
                    transfer: id,
                    file: index,
                });
                self.try_complete(link, id, out, events);
            }
            Ok(false) => self.skip_file(link, id, index, Code::Exists, out, events),
            Err(e) => self.retry_later(ticket, &e, out, events),
        }
    }

    fn retry_later(&mut self, t: SyncTicket, e: &io::Error, out: &mut Outbox, ev: &mut Events) {
        let entry = self
            .active
            .get_mut(&t.id)
            .and_then(|r| r.entries.get_mut(t.index as usize));
        let Some((_, Slot::File(file))) = entry else {
            return;
        };
        if file.commit_tries >= COMMIT_TRIES {
            let code = CoreError::disk_code(e);
            return self.skip_file(t.link, t.id, t.index, code, out, ev);
        }
        file.commit_tries += 1;
        if !self
            .retry
            .iter()
            .any(|r| (r.id, r.index) == (t.id, t.index))
        {
            self.retry.push(t);
        }
    }

    /// The next file to flush. Call `sync_all` on it off the engine's thread,
    /// then pass the result to [`Receiver::synced`].
    pub fn next_sync(
        &mut self,
        out: &mut Outbox,
        events: &mut Events,
    ) -> Option<(SyncTicket, File)> {
        while let Some(t) = self.unsynced.pop_front() {
            let entry = self
                .active
                .get_mut(&t.id)
                .and_then(|r| r.entries.get_mut(t.index as usize));
            // Skipped or cancelled while it waited.
            let Some((_, Slot::File(file))) = entry else {
                continue;
            };
            match file.part.take_for_sync(&mut self.inbox, file.size) {
                Ok(handle) => return Some((t, handle)),
                // An empty file is first opened here; a refusal is final.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    self.skip_file(t.link, t.id, t.index, Code::Exists, out, events);
                }
                Err(e) => {
                    file.durable = Durable::No;
                    self.retry_later(t, &e, out, events);
                }
            }
        }
        None
    }

    /// A flush ended. Its transfer may be gone by now.
    pub fn synced(
        &mut self,
        t: SyncTicket,
        result: io::Result<()>,
        out: &mut Outbox,
        events: &mut Events,
    ) {
        let entry = self
            .active
            .get_mut(&t.id)
            .and_then(|r| r.entries.get_mut(t.index as usize));
        let Some((_, Slot::File(file))) = entry else {
            return;
        };
        if file.durable != Durable::Syncing {
            return;
        }
        match result {
            Ok(()) => {
                file.durable = Durable::Yes;
                self.try_commit(t.link, t.id, t.index, t.root, out, events);
            }
            Err(e) => {
                file.durable = Durable::No;
                self.retry_later(t, &e, out, events);
            }
        }
    }

    /// Called on the engine's tick.
    pub fn retry_commits(&mut self, out: &mut Outbox, events: &mut Events) {
        for t in std::mem::take(&mut self.retry) {
            self.try_commit(t.link, t.id, t.index, t.root, out, events);
        }
    }

    pub(super) fn try_complete(
        &mut self,
        link: LinkId,
        id: u32,
        out: &mut Outbox,
        events: &mut Events,
    ) {
        let done = self
            .active
            .get(&id)
            .is_some_and(|r| r.transfer_done && r.manifest_complete && r.unfinished == 0);
        if done {
            out.push(reply(link, id, 0, 0, 0, ack::COMPLETE));
            self.close(id, None, events);
        }
    }
}
