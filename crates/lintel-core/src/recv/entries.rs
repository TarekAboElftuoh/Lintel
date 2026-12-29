//! Manifest entries: lease, budget, list and report.

use std::time::Instant;

use lintel_proto::manifest::MAX_PATH_BYTES;
use lintel_proto::{Entry, EntryKind, ManifestError, RelPath};

use super::{Receiver, RxFile, Slot};
use crate::error::{Code, CoreError};
use crate::events::{Event, Events};
use crate::session::{LinkId, Outbox, error_frame};
use crate::storage::{Conflict, Inbox, PartFile};
use crate::wire::{Body, Message, WireEntry, ack};

/// Memory one entry costs besides the manifest's own path accounting.
const ENTRY_COST: usize = 96;

/// What is kept of a listed entry: enough to check a repeat of it, without
/// holding a second copy of an untrusted path.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Listed {
    digest: [u8; 32],
    pub file: Option<(u64, i64)>,
}

impl Listed {
    pub fn of(wire: &WireEntry) -> Self {
        let mut hash = blake3::Hasher::new();
        if let Some((size, mtime)) = wire.file {
            hash.update(&[1]);
            hash.update(&size.to_be_bytes());
            hash.update(&mtime.to_be_bytes());
        } else {
            hash.update(&[2]);
        }
        hash.update(wire.path.as_bytes());
        Self {
            digest: *hash.finalize().as_bytes(),
            file: wire.file,
        }
    }
}

/// Why `Skip` leaves a file alone, if it does. The folders are checked first,
/// so a planted link cannot be used to ask what lies outside.
fn taken(inbox: &mut Inbox, path: &RelPath) -> Option<Code> {
    if let Err(e) = inbox.ensure_parent(path) {
        return Some(CoreError::disk_code(&e));
    }
    let there = inbox.path_of(path).symlink_metadata().is_ok();
    there.then_some(Code::Exists)
}

impl Receiver {
    /// Path memory of all this peer's transfers (§7).
    fn path_memory(&self) -> usize {
        let cost = |rx: &super::Rx| rx.manifest.path_bytes() + rx.entries.len() * ENTRY_COST;
        self.active.values().map(cost).sum()
    }

    /// Lists one entry. `Err` is transfer-fatal; a bad entry is only skipped.
    pub(super) fn add_entry(
        &mut self,
        id: u32,
        wire: &WireEntry,
        events: &mut Events,
    ) -> Result<(), Code> {
        let owner = self.lease_owner(id);
        let used = self.path_memory();
        let Some(rx) = self.active.get_mut(&id) else {
            return Ok(());
        };
        let index = rx.entries.len() as u32;
        let kind = match wire.file {
            Some((size, mtime_ms)) => EntryKind::File { size, mtime_ms },
            None => EntryKind::Folder,
        };
        let path = RelPath::parse(&wire.path).ok();
        // Lease first, so a `Busy` entry leaves no trace and can be retried.
        if let Some(path) = &path
            && rx.sink.is_none()
        {
            let top = path.components().next().unwrap_or_default();
            if !rx.tops.contains(top) {
                let root = self.inbox.root();
                if !self.leases.acquire(root, top, owner, Instant::now()) {
                    return Err(Code::Busy);
                }
                rx.tops.insert(top.to_owned());
            }
        }
        if used.saturating_add(wire.len() + ENTRY_COST) > MAX_PATH_BYTES {
            return Err(Code::Limit);
        }
        let listed = match path {
            None => None,
            Some(path) => match rx.manifest.push(Entry {
                path: path.clone(),
                kind,
            }) {
                Ok(_) => Some(path),
                Err(ManifestError::TooManyEntries | ManifestError::SizeOverflow) => {
                    return Err(Code::Limit);
                }
                Err(_) => None,
            },
        };
        let name = listed.as_ref().map_or("", RelPath::as_str).to_owned();
        let size = wire.file.map_or(0, |f| f.0);
        let slot = match listed {
            None => Slot::Skipped(Code::InvalidPath),
            Some(path) => match wire.file {
                None => {
                    let made = match &rx.sink {
                        Some(sink) => sink.folder(&path),
                        None => self.inbox.ensure_dir(&path),
                    };
                    made.map_or_else(
                        |e| Slot::Skipped(CoreError::disk_code(&e)),
                        |()| Slot::Folder,
                    )
                }
                Some((size, mtime_ms)) => {
                    let skip = rx.sink.is_none() && rx.conflict == Some(Conflict::Skip);
                    let refused = skip.then(|| taken(&mut self.inbox, &path)).flatten();
                    if let Some(code) = refused {
                        Slot::Skipped(code)
                    } else {
                        rx.unfinished += 1;
                        let part = match &rx.sink {
                            Some(sink) => PartFile::in_sink(sink.clone(), path.clone(), index),
                            None => PartFile::new(&self.inbox, path.clone(), id, index),
                        };
                        let key = (self.peer, id, path, size, mtime_ms);
                        Slot::File(Box::new(RxFile::new(part, key)))
                    }
                }
            },
        };
        // A refused path is in no manifest total, so it counts as done only
        // against a total the offer declared.
        let counted = !name.is_empty() || rx.offered != 0;
        let skipped = match slot {
            Slot::Skipped(code) => Some(code),
            _ => None,
        };
        rx.entries.push((Listed::of(wire), slot));
        if let Some(code) = skipped {
            events.emit(Event::FileFailed {
                transfer: id,
                file: index,
                path: name,
                code: code as u16,
            });
            if counted {
                rx.progress(id, size, events);
            }
        }
        Ok(())
    }

    /// Before `ACK(4)`: skipped files, committed files and verified extents.
    pub(super) fn report_entries(
        &self,
        link: LinkId,
        id: u32,
        first: usize,
        n: usize,
        out: &mut Outbox,
    ) {
        let Some(rx) = self.active.get(&id) else {
            return;
        };
        for (index, (listed, slot)) in rx.entries.iter().enumerate().skip(first).take(n) {
            let index = index as u32;
            let mut reply = |offset, len, status| {
                let body = Body::Ack { len, status };
                out.push((Some(link), Message::new(id, index, offset, body)));
            };
            match slot {
                Slot::Skipped(code) if listed.file.is_some() => {
                    reply(0, 0, ack::SKIPPED);
                    out.push((Some(link), error_frame(id, index, *code)));
                }
                Slot::Skipped(code) => out.push((Some(link), error_frame(id, index, *code))),
                Slot::File(f) if f.committed => {
                    reply(0, listed.file.map_or(0, |f| f.0), ack::COMMITTED);
                }
                Slot::File(f) => {
                    for &(start, end) in f.resume.verified().ranges() {
                        reply(start, end - start, ack::VERIFIED);
                    }
                }
                Slot::Folder => {}
            }
        }
    }
}
