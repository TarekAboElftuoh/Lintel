use std::fs::File;

use super::{Sender, TxFile};
use crate::error::{Code, CoreError};
use crate::integrity::{file_root, leaf_count, leaf_hash, leaf_range};
use crate::scheduler::{Scheduler, Span};
use crate::session::{Outbox, error_frame};
use crate::storage::read_at;
use crate::walk::{Origin, stamp};
use crate::wire::{Body, Done, Message, ack};

/// Leaves hashed per call, so one large file cannot stall the engine.
const LEAVES_PER_POLL: usize = 4;

pub struct ReadError(pub Code);

impl Sender {
    pub(super) fn now_hint(&self, sched: &Scheduler) -> u64 {
        sched.clock()
    }

    /// Makes a listed file's missing bytes available to the links.
    pub(super) fn activate(&mut self, index: u32, sched: &mut Scheduler, out: &mut Outbox) {
        let Some((size, _)) = self.sources.get(index as usize).and_then(|s| s.file) else {
            return;
        };
        let file = &mut self.files[index as usize];
        if file.active || file.finished {
            return;
        }
        file.active = true;
        for (offset, len) in file.stored.gaps(0, size) {
            sched.push(Span {
                transfer: self.id,
                file: index,
                offset,
                len,
            });
        }
        for leaf in 0..leaf_count(size) {
            self.queue_leaf(index, leaf);
        }
        self.try_root(index, out);
    }

    /// Reads file bytes, refusing a source that changed since it was listed.
    fn read(&mut self, index: u32, offset: u64, len: usize) -> Result<Vec<u8>, ReadError> {
        let failed = |e: std::io::Error| ReadError(CoreError::disk_code(&e));
        let source = self
            .sources
            .get(index as usize)
            .ok_or(ReadError(Code::Disk))?;
        let file = match &source.origin {
            Origin::Path(path) => {
                if self.open.as_ref().is_none_or(|(i, _)| *i != index) {
                    let file = File::open(path).map_err(failed)?;
                    self.open = Some((index, file));
                }
                self.open.as_ref().map(|(_, file)| file)
            }
            Origin::File(file) => Some(&**file),
            Origin::Released => None,
        };
        let Some(file) = file else {
            return Err(ReadError(Code::Disk));
        };
        let meta = file.metadata().map_err(failed)?;
        if Some(stamp(&meta)) != source.file {
            return Err(ReadError(Code::SourceChanged));
        }
        read_at(file, offset, len).map_err(failed)
    }

    /// Closes a caller's file that needs no more reading.
    pub(super) fn release_source(&mut self, index: u32) {
        if let Some(source) = self.sources.get_mut(index as usize)
            && matches!(source.origin, Origin::File(_))
        {
            source.origin = Origin::Released;
        }
    }

    /// The data for a span the scheduler handed out.
    pub fn read_span(&mut self, span: Span) -> Result<Vec<u8>, ReadError> {
        self.read(span.file, span.offset, span.len as usize)
    }

    pub fn file_failed(&mut self, index: u32, code: Code, sched: &mut Scheduler, out: &mut Outbox) {
        let size = self.sources.get(index as usize).and_then(|s| s.file);
        let Some(file) = self.files.get_mut(index as usize) else {
            return;
        };
        file.failed = Some(code);
        self.release_source(index);
        let (transfer, len) = (self.id, size.map_or(0, |f| f.0));
        sched.cancel(Span {
            transfer,
            file: index,
            offset: 0,
            len,
        });
        out.push((None, error_frame(transfer, index, code)));
    }

    /// Hashes queued leaves and sends their `DONE`s. True if more remain.
    pub fn poll(&mut self, sched: &mut Scheduler, out: &mut Outbox) -> bool {
        for _ in 0..LEAVES_PER_POLL {
            let Some((index, leaf)) = self.hash_queue.pop_front() else {
                break;
            };
            let size = self.sources[index as usize].file.map_or(0, |f| f.0);
            let file = &mut self.files[index as usize];
            file.queued.remove(&leaf);
            let Some((start, len)) = leaf_range(size, leaf) else {
                continue;
            };
            if file.finished || file.failed.is_some() {
                continue;
            }
            match self.read(index, start, len as usize) {
                Ok(bytes) => {
                    let digest = leaf_hash(&bytes);
                    let file = &mut self.files[index as usize];
                    file.digests.insert(leaf, digest);
                    if !file.verified.covers(start, len) {
                        let done = Body::Done(Done::Leaf(digest));
                        out.push((None, self.message(index, start, done)));
                    }
                    self.try_root(index, out);
                }
                Err(ReadError(code)) => self.file_failed(index, code, sched, out),
            }
        }
        !self.hash_queue.is_empty()
    }

    /// Sends `DONE scope=2` once every leaf is hashed and verified.
    pub(super) fn try_root(&mut self, index: u32, out: &mut Outbox) {
        let size = self.sources[index as usize].file.map_or(0, |f| f.0);
        let file = &mut self.files[index as usize];
        let ready = file.active
            && !file.finished
            && file.root.is_none()
            && file.verified.covers(0, size)
            && file.digests.len() as u64 == leaf_count(size);
        if ready {
            let root = file_root(file.digests.values());
            file.root = Some(root);
            out.push((None, self.message(index, 0, Body::Done(Done::File(root)))));
        }
    }

    pub(super) fn file_outstanding(&self, index: u32, file: &TxFile, out: &mut Vec<Message>) {
        if !file.active || file.finished {
            return;
        }
        if let Some(code) = file.failed {
            out.push(error_frame(self.id, index, code));
        } else if let Some(root) = file.root {
            out.push(self.message(index, 0, Body::Done(Done::File(root))));
        } else {
            let size = self.sources[index as usize].file.map_or(0, |f| f.0);
            for (&leaf, &digest) in &file.digests {
                if let Some((start, len)) = leaf_range(size, leaf)
                    && !file.verified.covers(start, len)
                {
                    out.push(self.message(index, start, Body::Done(Done::Leaf(digest))));
                }
            }
        }
    }

    /// `ACK(2)` can make the root sendable without any new hashing.
    pub fn verified_changed(&mut self, msg: &Message, out: &mut Outbox) {
        if matches!(
            msg.body,
            Body::Ack {
                status: ack::VERIFIED,
                ..
            }
        ) && (msg.file as usize) < self.files.len()
        {
            self.try_root(msg.file, out);
        }
    }
}
