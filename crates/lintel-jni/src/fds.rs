//! Android documents. To send, Kotlin's descriptors are held until the command
//! that names them. To receive, `lintel-core` needs a file the moment bytes
//! arrive, on its own thread, before Kotlin knows any name; so files land in a
//! private spool and are copied into the descriptor afterwards, off that thread.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use lintel_core::{Event, SendItem};
use lintel_proto::RelPath;

use crate::events::Notice;
use crate::notices::Notices;
use crate::spool::{Spool, State, lock};

/// Descriptors held for sends not yet commanded.
const MAX_STAGED: usize = 1024;

pub struct Fds {
    spool_dir: PathBuf,
    staged: Mutex<HashMap<(u32, u32), (File, u64)>>,
    spools: Mutex<HashMap<u32, Arc<Spool>>>,
}

impl Fds {
    pub fn new(spool_dir: PathBuf) -> Self {
        Self {
            spool_dir,
            staged: Mutex::default(),
            spools: Mutex::default(),
        }
    }

    /// Holds file `index` of send `request`. It must be a regular file.
    pub fn stage(&self, request: u32, index: u32, file: File) -> bool {
        let Ok(meta) = file.metadata() else {
            return false;
        };
        let mut staged = lock(&self.staged);
        if !meta.is_file() || staged.len() >= MAX_STAGED || staged.contains_key(&(request, index)) {
            return false;
        }
        staged.insert((request, index), (file, meta.len()));
        true
    }

    /// The items of send `request`, or `None` if one is missing. Either way
    /// nothing of the request stays held.
    pub fn take(&self, request: u32, names: Vec<RelPath>) -> Option<Vec<SendItem>> {
        let mut staged = lock(&self.staged);
        let items: Vec<_> = (0u32..)
            .zip(names)
            .map(|(index, path)| {
                let (file, size) = staged.remove(&(request, index))?;
                Some(SendItem::File { path, file, size })
            })
            .collect();
        staged.retain(|key, _| key.0 != request);
        items.into_iter().collect()
    }

    /// Drops all staged descriptors for `request`.
    pub fn cancel_staged(&self, request: u32) {
        lock(&self.staged).retain(|key, _| key.0 != request);
    }

    pub fn spool(&self, transfer: u32) -> Arc<Spool> {
        let mut spools = lock(&self.spools);
        if let Some(old) = spools.get(&transfer)
            && old.is_finished()
            && !old.has_saving()
            && let Some(stale) = spools.remove(&transfer)
        {
            stale.purge();
        }
        let spool = || Arc::new(Spool::new(transfer, self.spool_dir.clone()));
        Arc::clone(spools.entry(transfer).or_insert_with(spool))
    }

    fn prune(&self, transfer: u32, spool: &Arc<Spool>) {
        let mut spools = lock(&self.spools);
        if spools.get(&transfer).is_some_and(|s| Arc::ptr_eq(s, spool))
            && spool.is_finished()
            && lock(&spool.docs).is_empty()
            && let Some(done) = spools.remove(&transfer)
        {
            done.close();
        }
    }

    /// Turns the engine's verdicts into "file ready".
    pub fn observe(&self, event: &Event, notices: &Notices) {
        let (transfer, only) = match *event {
            Event::FileVerified { transfer, file } => (transfer, Some(file)),
            // Also covers a verdict the engine's queue dropped. A failed
            // transfer has discarded all but its committed files.
            Event::TransferComplete { transfer } | Event::TransferFailed { transfer, .. } => {
                (transfer, None)
            }
            _ => return,
        };
        let Some(spool) = lock(&self.spools).get(&transfer).cloned() else {
            return;
        };
        let empty = {
            let mut docs = lock(&spool.docs);
            if only.is_none() {
                spool.mark_finished();
            }
            for (&file, doc) in docs.iter_mut() {
                if only.is_none_or(|f| f == file) {
                    spool.ready(file, doc, notices);
                }
            }
            only.is_none() && docs.is_empty()
        };
        if empty {
            self.prune(transfer, &spool);
        }
    }

    /// Claims a ready file. The returned job copies it into `to` and reports.
    pub fn save(
        self: &Arc<Self>,
        transfer: u32,
        file: u32,
        to: File,
        notices: Arc<Notices>,
    ) -> Option<impl FnOnce() + Send + use<>> {
        let spool = lock(&self.spools).get(&transfer)?.clone();
        let mut docs = lock(&spool.docs);
        let doc = docs.get_mut(&file).filter(|d| d.state == State::Ready)?;
        doc.state = State::Saving;
        drop(docs);
        let fds = Arc::clone(self);
        Some(move || {
            let from = spool.at(file);
            let ok = copy(&from, to).is_ok();
            let empty = {
                let mut docs = lock(&spool.docs);
                if ok {
                    docs.remove(&file);
                    let _ = fs::remove_file(from);
                } else if let Some(doc) = docs.get_mut(&file) {
                    // Kept, so that Kotlin can try another document.
                    doc.state = State::Ready;
                }
                ok && docs.is_empty() && spool.is_finished()
            };
            if empty {
                fds.prune(transfer, &spool);
            }
            notices.push(Notice::FileSaved(transfer, file, ok));
        })
    }

    /// Renames a ready file to `to`, a new name on the same filesystem, so that
    /// its bytes are not written twice. `false` leaves it spooled, to be copied.
    pub fn move_to(&self, transfer: u32, file: u32, to: &Path) -> bool {
        let Some(spool) = lock(&self.spools).get(&transfer).cloned() else {
            return false;
        };
        let empty = {
            let mut docs = lock(&spool.docs);
            let ready = docs.get(&file).is_some_and(|d| d.state == State::Ready);
            if !ready || !move_no_replace(&spool.at(file), to) {
                return false;
            }
            docs.remove(&file);
            docs.is_empty() && spool.is_finished()
        };
        if empty {
            self.prune(transfer, &spool);
        }
        true
    }

    /// Removes one spooled file (on Skip or cancel) and deletes it from disk.
    pub fn discard(&self, transfer: u32, file: u32) {
        let Some(spool) = lock(&self.spools).get(&transfer).cloned() else {
            return;
        };
        let empty = {
            let mut docs = lock(&spool.docs);
            if docs.get(&file).is_some_and(|d| d.state != State::Saving) {
                docs.remove(&file);
                let _ = fs::remove_file(spool.at(file));
            }
            docs.is_empty() && spool.is_finished()
        };
        if empty {
            self.prune(transfer, &spool);
        }
    }

    /// Drops everything held, partial and unsaved files included.
    pub fn clear(&self) {
        lock(&self.staged).clear();
        lock(&self.spools).drain().for_each(|(_, s)| s.close());
        let _ = fs::remove_dir_all(&self.spool_dir);
    }
}

/// Moves `from` to `to` without overwriting an existing path or symlink.
/// Uses atomic `hard_link` + `remove_file`; falls back to `rename` only when
/// the filesystem forbids hard links (Android FUSE shared storage).
fn move_no_replace(from: &Path, to: &Path) -> bool {
    match fs::hard_link(from, to) {
        Ok(()) => {
            let _ = fs::remove_file(from);
            true
        }
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported
            ) =>
        {
            fs::symlink_metadata(to).is_err() && fs::rename(from, to).is_ok()
        }
        Err(_) => false,
    }
}

/// `to` may be a pipe, so it is only cut and flushed if it is a file.
fn copy(from: &Path, mut to: File) -> io::Result<()> {
    let written = io::copy(&mut File::open(from)?, &mut to)?;
    to.flush()?;
    if to.metadata()?.is_file() {
        to.set_len(written)?;
        to.sync_all()?;
    }
    Ok(())
}
