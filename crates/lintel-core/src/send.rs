//! Offering side of one transfer: a sans-I/O state machine apart from reading
//! its own source files. It keeps enough to resend every unanswered control
//! frame after a link dies.

mod acks;
mod hashing;
mod note;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::File;

use crate::error::{Code, CoreError};
use crate::events::Event;
use crate::session::{LinkId, Outbox, Ranges};
use crate::walk::Source;
use crate::wire::{Body, Done, Message, WireEntry};

pub use hashing::ReadError;

/// Manifest batch size that fits any channel, RFCOMM included.
const BATCH_BYTES: usize = 8_170;
/// Listed files still unfinished before the next batch waits, so the send
/// queue stays short however many files there are.
const MAX_OPEN_FILES: usize = 256;
const WHOLE_TRANSFER: u32 = u32::MAX;

#[derive(Default)]
struct TxFile {
    active: bool,
    finished: bool,
    /// Bytes the receiver has stored, and those it has digest-verified.
    stored: Ranges,
    verified: Ranges,
    digests: BTreeMap<u64, [u8; 32]>,
    queued: BTreeSet<u64>,
    root: Option<[u8; 32]>,
    failed: Option<Code>,
    /// `FileFailed` was raised.
    reported: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Offering,
    Sending,
    ManifestDone,
    TransferDone,
    Closed,
}

pub struct Sender {
    pub id: u32,
    title: String,
    sources: Vec<Source>,
    files: Vec<TxFile>,
    phase: Phase,
    /// `(first, count)` of the unacknowledged manifest batch.
    batch: Option<(u32, u32)>,
    listed: usize,
    unfinished: usize,
    /// Files not yet in an acknowledged manifest batch.
    unlisted: usize,
    total: u64,
    done: u64,
    hash_queue: VecDeque<(u32, u64)>,
    open: Option<(u32, File)>,
}

impl Sender {
    pub fn new(id: u32, title: String, sources: Vec<Source>) -> Self {
        let files = sources.iter().map(|_| TxFile::default()).collect();
        let unfinished = sources.iter().filter(|s| s.file.is_some()).count();
        let total = sources.iter().filter_map(|s| s.file).map(|f| f.0).sum();
        Self {
            id,
            title,
            sources,
            files,
            phase: Phase::Offering,
            batch: None,
            listed: 0,
            unfinished,
            unlisted: unfinished,
            total,
            done: 0,
            hash_queue: VecDeque::new(),
            open: None,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.phase == Phase::Closed
    }

    fn message(&self, file: u32, offset: u64, body: Body) -> Message {
        Message::new(self.id, file, offset, body)
    }

    pub fn offer(&self) -> Message {
        let body = Body::Offer {
            entries: self.sources.len() as u32,
            bytes: self.total,
            title: self.title.clone(),
        };
        self.message(0, 0, body)
    }

    fn batch_frame(&self, first: u32, count: u32) -> Message {
        let range = first as usize..(first + count) as usize;
        let entries = self.sources.get(range).unwrap_or_default();
        let entries = entries.iter().map(entry).collect();
        self.message(first, 0, Body::Manifest(entries))
    }

    /// Sends the next manifest batch, or closes out once everything is done.
    fn advance(&mut self, link: Option<LinkId>, out: &mut Outbox) {
        if self.phase != Phase::Sending || self.batch.is_some() {
            return;
        }
        if self.listed < self.sources.len() {
            if self.unfinished.saturating_sub(self.unlisted) >= MAX_OPEN_FILES {
                return;
            }
            let (first, mut size, mut count) = (self.listed, 0, 0);
            for source in &self.sources[first..] {
                size += entry(source).len();
                if count > 0 && size > BATCH_BYTES {
                    break;
                }
                count += 1;
            }
            self.batch = Some((first as u32, count));
            out.push((link, self.batch_frame(first as u32, count)));
        } else if self.unfinished == 0 {
            self.phase = Phase::ManifestDone;
            out.push((link, self.manifest_done()));
        }
    }

    fn manifest_done(&self) -> Message {
        let done = Done::Manifest(self.sources.len() as u32);
        self.message(0, 0, Body::Done(done))
    }

    /// Every idempotent control frame still waiting for an answer.
    pub fn outstanding(&self) -> Vec<Message> {
        let mut out = Vec::new();
        match self.phase {
            Phase::Offering => out.push(self.offer()),
            Phase::Sending => {
                if let Some((first, count)) = self.batch {
                    out.push(self.batch_frame(first, count));
                }
                for (index, file) in self.files.iter().enumerate() {
                    self.file_outstanding(index as u32, file, &mut out);
                }
            }
            Phase::ManifestDone => out.push(self.manifest_done()),
            Phase::TransferDone => {
                out.push(self.message(0, 0, Body::Done(Done::Transfer)));
            }
            Phase::Closed => {}
        }
        out
    }

    /// A manifest entry that no connected link can carry.
    pub fn too_large(&mut self, out: &mut Outbox, events: &mut crate::events::Events) {
        let code = Code::Limit;
        out.push((
            None,
            crate::session::error_frame(self.id, WHOLE_TRANSFER, code),
        ));
        self.fail(code as u16, events);
    }

    fn fail(&mut self, code: u16, events: &mut crate::events::Events) {
        self.phase = Phase::Closed;
        events.emit(Event::TransferFailed {
            transfer: self.id,
            code,
        });
    }

    /// The receiver's app restarted and knows nothing of what it had accepted.
    /// An offer without an answer is simply made again. True if this ended.
    pub fn receiver_restarted(&mut self, events: &mut crate::events::Events) -> bool {
        let lost = !matches!(self.phase, Phase::Offering | Phase::Closed);
        if lost {
            self.fail(Code::Timeout as u16, events);
        }
        lost
    }

    /// Cancels locally and tells the receiver.
    pub fn abort(&mut self, out: &mut Outbox, events: &mut crate::events::Events) {
        out.push((
            None,
            self.message(
                0,
                0,
                Body::Abort {
                    code: Code::Cancelled as u16,
                },
            ),
        ));
        self.fail(Code::Cancelled as u16, events);
    }

    pub(crate) fn violation() -> CoreError {
        CoreError::Violation("unexpected frame for a transfer")
    }
}

fn entry(source: &Source) -> WireEntry {
    WireEntry {
        path: source.rel.as_str().to_owned(),
        file: source.file,
    }
}
