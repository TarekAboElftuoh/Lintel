//! Where received documents wait: a private file each, which `lintel-core`
//! writes as `FileSink`, in a directory named after this process.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use lintel_core::FileSink;
use lintel_crypto::Secret;
use lintel_proto::RelPath;

use crate::events::Notice;
use crate::notices::Notices;

/// Names the spools of this process apart from those a killed one left.
static PROCESS: LazyLock<Option<String>> = LazyLock::new(random);

fn random() -> Option<String> {
    let bytes = *Secret::<8>::random().ok()?.expose();
    Some(format!("{:016x}", u64::from_be_bytes(bytes)))
}

/// A new spool directory under `inbox`, after removing those of earlier
/// processes. Sessions of this one may be using theirs.
pub fn spool_dir(inbox: &Path) -> Option<PathBuf> {
    let process = PROCESS.as_deref()?;
    for entry in fs::read_dir(inbox).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let stale = name.to_str().and_then(owner).is_some_and(|o| o != process);
        // A link is not followed: its type is not a directory.
        if stale && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Some(inbox.join(format!(".spool-{process}-{}", random()?)))
}

/// The process part of exactly `.spool-<16 hex>-<16 hex>`.
fn owner(name: &str) -> Option<&str> {
    let (process, session) = name.strip_prefix(".spool-")?.split_once('-')?;
    let hex = |s: &str| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit());
    (hex(process) && hex(session)).then_some(process)
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum State {
    Arriving,
    Ready,
    Saving,
}

pub(crate) struct Doc {
    path: String,
    pub(crate) state: State,
}

/// The spool of one incoming transfer.
pub struct Spool {
    transfer: u32,
    dir: PathBuf,
    pub(crate) docs: Mutex<HashMap<u32, Doc>>,
    /// Set on stop: the engine may still be writing for a moment.
    closed: AtomicBool,
    /// Set when the transfer finishes (complete or failed).
    finished: AtomicBool,
}

impl Spool {
    pub(crate) fn new(transfer: u32, dir: PathBuf) -> Self {
        Self {
            transfer,
            dir,
            docs: Mutex::default(),
            closed: AtomicBool::new(false),
            finished: AtomicBool::new(false),
        }
    }

    /// Nothing is created from here on.
    pub(crate) fn close(&self) {
        // Under the lock, so that an open in progress finishes first.
        let _docs = lock(&self.docs);
        self.closed.store(true, Relaxed);
    }

    pub(crate) fn mark_finished(&self) {
        self.finished.store(true, Relaxed);
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.finished.load(Relaxed)
    }

    pub(crate) fn has_saving(&self) -> bool {
        lock(&self.docs).values().any(|d| d.state == State::Saving)
    }

    /// Closes the spool and removes all remaining spooled files on disk.
    pub(crate) fn purge(&self) {
        let mut docs = lock(&self.docs);
        self.closed.store(true, Relaxed);
        for &file in docs.keys() {
            let _ = fs::remove_file(self.at(file));
        }
        docs.clear();
    }
}

impl Spool {
    pub(crate) fn at(&self, file: u32) -> PathBuf {
        self.dir.join(format!("{:08x}-{file}", self.transfer))
    }

    /// Announces `file` if it is still arriving.
    pub(crate) fn ready(&self, file: u32, doc: &mut Doc, notices: &Notices) {
        if doc.state == State::Arriving
            && let Ok(meta) = fs::metadata(self.at(file))
        {
            doc.state = State::Ready;
            notices.push(Notice::FileReady {
                transfer: self.transfer,
                file,
                size: meta.len(),
                path: doc.path.clone(),
            });
        }
    }
}

impl FileSink for Spool {
    fn open(&self, index: u32, path: &RelPath) -> io::Result<File> {
        let mut docs = lock(&self.docs);
        if self.closed.load(Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let first = !docs.contains_key(&index);
        fs::create_dir_all(&self.dir)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(first)
            .open(self.at(index))?;
        docs.entry(index).or_insert_with(|| Doc {
            path: path.as_str().to_owned(),
            state: State::Arriving,
        });
        Ok(file)
    }

    fn discard(&self, index: u32, _path: &RelPath) {
        if lock(&self.docs).remove(&index).is_some() {
            let _ = fs::remove_file(self.at(index));
        }
    }
}
