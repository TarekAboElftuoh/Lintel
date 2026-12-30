//! The state of one incoming transfer.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use lintel_proto::Manifest;

use super::entries::Listed;
use super::file::RxFile;
use crate::error::Code;
use crate::events::{Event, Events};
use crate::storage::{Conflict, FileSink};

pub(super) enum Slot {
    Folder,
    File(Box<RxFile>),
    /// Never written: the code that says why.
    Skipped(Code),
}

pub(super) struct Rx {
    pub(super) conflict: Option<Conflict>,
    /// Set if the caller provides the files instead of the inbox.
    pub(super) sink: Option<Arc<dyn FileSink>>,
    pub(super) manifest: Manifest,
    pub(super) entries: Vec<(Listed, Slot)>,
    /// Top folders this transfer leases.
    pub(super) tops: BTreeSet<String>,
    pub(super) unfinished: usize,
    pub(super) manifest_complete: bool,
    pub(super) transfer_done: bool,
    /// When the peer app restarted, if it has not mentioned this since.
    pub(super) orphaned: Option<Instant>,
    /// `OFFER.bytes`; 0 means unknown, so the manifest says.
    pub(super) offered: u64,
    pub(super) done: u64,
}

impl Rx {
    /// Drops the handles and partial data of every file not committed.
    pub(super) fn discard_unfinished(&mut self) {
        for (_, slot) in &mut self.entries {
            if let Slot::File(f) = slot
                && !f.committed
            {
                f.part.discard();
            }
        }
    }

    pub(super) fn total(&self) -> u64 {
        match self.offered {
            0 => self.manifest.total_bytes(),
            bytes => bytes,
        }
    }

    /// Counts bytes that need no more work, and says so.
    pub(super) fn progress(&mut self, transfer: u32, new: u64, events: &mut Events) {
        if new > 0 {
            self.done = self.done.saturating_add(new);
            events.emit(Event::Progress {
                transfer,
                done: self.done,
                total: self.total(),
            });
        }
    }
}
