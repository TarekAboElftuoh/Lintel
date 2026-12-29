//! Receiving side of all transfers from one peer. It survives link loss, so a
//! sender that reconnects resumes from what was digest-verified.

mod commit;
mod control;
mod data;
mod done;
mod entries;
mod file;
mod orphan;
mod slot;
#[cfg(test)]
mod tests;
mod tombstones;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::error::{Code, CoreError};
use crate::events::{Event, Events};
use crate::leases::LeaseTable;
use crate::session::{LinkId, Outbox, check_offered_id, error_frame};
use crate::storage::{Conflict, Inbox};
use crate::wire::{Body, Message, ack};
pub use commit::SyncTicket;
use file::RxFile;
use slot::{Rx, Slot};
use tombstones::Tombstones;

/// Transfers in progress per peer.
const MAX_ACTIVE: usize = 16;
/// Part files held open at once.
const MAX_OPEN: usize = 32;

pub struct Receiver {
    local: [u8; 32],
    peer: [u8; 32],
    inbox: Inbox,
    leases: Arc<LeaseTable>,
    owner: u64,
    auto_accept: Option<Conflict>,
    active: HashMap<u32, Rx>,
    finished: Tombstones,
    open: VecDeque<(u32, u32)>,
    /// Verified files whose rename failed: `(link, id, index, root)`.
    retry: Vec<SyncTicket>,
    /// Verified files waiting to be flushed to disk.
    unsynced: VecDeque<SyncTicket>,
}

impl Drop for Receiver {
    fn drop(&mut self) {
        for (&id, rx) in &mut self.active {
            // An unfinished file of the caller's would pass for the real one.
            if rx.sink.is_some() {
                rx.discard_unfinished();
            }
            let owner = self.owner ^ u64::from(id);
            self.leases.release(owner);
        }
    }
}

impl Receiver {
    pub fn new(
        local: [u8; 32],
        peer: [u8; 32],
        inbox: PathBuf,
        leases: Arc<LeaseTable>,
        auto_accept: Option<Conflict>,
    ) -> Self {
        let owner = u64::from_be_bytes(std::array::from_fn(|i| peer[i]));
        Self {
            local,
            peer,
            inbox: Inbox::new(inbox),
            leases,
            owner,
            auto_accept,
            active: HashMap::new(),
            finished: Tombstones::default(),
            open: VecDeque::new(),
            retry: Vec::new(),
            unsynced: VecDeque::new(),
        }
    }

    /// The answer to any late frame of a finished transfer.
    fn late_reply(id: u32, failed: Option<u16>) -> Message {
        let body = match failed {
            None => Body::Ack {
                len: 0,
                status: ack::COMPLETE,
            },
            Some(code) => Body::Abort { code },
        };
        Message::new(id, 0, 0, body)
    }

    fn close(&mut self, id: u32, failed: Option<u16>, events: &mut Events) {
        let Some(mut rx) = self.active.remove(&id) else {
            return;
        };
        rx.discard_unfinished();
        self.open.retain(|o| o.0 != id);
        self.finished.push(id, failed, Instant::now());
        self.leases.release(self.lease_owner(id));
        if self.active.is_empty() {
            self.inbox.release();
        }
        events.emit(match failed {
            None => Event::TransferComplete { transfer: id },
            Some(code) => Event::TransferFailed { transfer: id, code },
        });
    }

    fn lease_owner(&self, id: u32) -> u64 {
        self.owner ^ u64::from(id)
    }

    /// Ends a transfer for a transfer-fatal error and tells the sender.
    fn fail(&mut self, id: u32, code: Code, out: &mut Outbox, events: &mut Events) {
        out.push((None, error_frame(id, u32::MAX, code)));
        self.close(id, Some(code as u16), events);
    }

    pub fn is_active(&self, id: u32) -> bool {
        self.active.contains_key(&id)
    }

    /// A transfer is offered or arriving.
    pub fn in_progress(&self) -> bool {
        !self.active.is_empty()
    }

    /// A failed flush or rename waits for the next tick.
    pub fn retrying(&self) -> bool {
        !self.retry.is_empty()
    }

    pub fn abort(&mut self, id: u32, out: &mut Outbox, events: &mut Events) {
        let code = Code::Cancelled as u16;
        out.push((None, Message::new(id, 0, 0, Body::Abort { code })));
        self.close(id, Some(code), events);
    }

    pub fn on_message(
        &mut self,
        link: LinkId,
        msg: Message,
        out: &mut Outbox,
        events: &mut Events,
    ) -> Result<(), CoreError> {
        let id = msg.transfer;
        check_offered_id(id, &self.local, &self.peer)?;
        // An active id has none, so ordinary data does not look.
        if !self.active.contains_key(&id)
            && let Some(failed) = self.finished.get(id)
        {
            // Data for a completed transfer is a duplicate; for a failed one
            // the sender may not know yet.
            let silent = match msg.body {
                Body::Range(_) => failed.is_none(),
                Body::Abort { .. } | Body::Error { .. } => true,
                _ => false,
            };
            if !silent {
                out.push((Some(link), Self::late_reply(id, failed)));
            }
            return Ok(());
        }
        if let Some(rx) = self.active.get_mut(&id)
            && std::mem::take(&mut rx.orphaned)
            && !self.reacquire(id, out, events)
        {
            return Ok(());
        }
        match msg.body {
            Body::Offer {
                entries,
                bytes,
                title,
            } => {
                self.offer(link, id, entries, bytes, title, out, events);
            }
            Body::Manifest(entries) => self.manifest(link, id, msg.file, entries, out, events)?,
            Body::Range(data) => self.range(link, id, msg.file, msg.offset, &data, out, events)?,
            Body::Done(done) => self.done(link, id, msg.file, msg.offset, done, out, events)?,
            Body::Abort { code } => self.close(id, Some(code), events),
            Body::Error { code } => self.sender_error(link, id, msg.file, code, out, events),
            _ => return Err(CoreError::Violation("unexpected frame from an offerer")),
        }
        Ok(())
    }
}
