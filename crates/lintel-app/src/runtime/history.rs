//! Finished transfers, newest first: who, what, how much, and where it is.
//! Bounded, wrapped with DPAPI, and apart from the vault, so that damage here
//! can never cost a pairing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use lintel_proto::RelPath;
use serde::{Deserialize, Serialize};

use crate::port::LiveHistory;
use crate::raise::{self, Call};
use crate::runtime::dpapi::{protect, unprotect};
use crate::runtime::store::StoredPeer;

const MAX: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub id: u64,
    /// The name is looked up by this key, so a rename shows here too.
    pub peer: [u8; 32],
    /// For a device that is no longer paired.
    pub name: String,
    pub title: String,
    /// Items sent beside the one in `title`.
    pub more: u32,
    pub bytes: u64,
    pub received: bool,
    pub at: u64,
    /// What was sent, or where the received item should be.
    pub paths: Vec<PathBuf>,
}

pub(crate) struct History {
    file: PathBuf,
    done: Vec<Entry>,
    running: HashMap<([u8; 32], u32), Entry>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Where the core will put `title`. The peer chose that text, so it must be one
/// plain name; when it is taken already, the new item gets another name.
pub(crate) fn landing(inbox: &Path, title: &str) -> Option<PathBuf> {
    let name = RelPath::parse(title).ok().filter(|p| !p.as_str().contains('/'))?;
    let path = inbox.join(name.as_str());
    (!path.exists()).then_some(path)
}

impl History {
    pub fn load(file: PathBuf) -> Self {
        let read = || -> Option<Vec<Entry>> {
            let plain = unprotect(&fs::read(&file).ok()?).ok()?;
            serde_json::from_slice(&plain).ok()
        };
        let done = read().unwrap_or_default();
        Self { file, done, running: HashMap::new() }
    }

    fn save(&self) -> io::Result<()> {
        let plain = serde_json::to_vec(&self.done).map_err(io::Error::other)?;
        let tmp = self.file.with_extension("dpapi.tmp");
        fs::write(&tmp, protect(&plain)?)?;
        fs::rename(&tmp, &self.file)
    }

    pub fn begin(&mut self, peer: [u8; 32], transfer: u32, entry: Entry) {
        self.running.insert((peer, transfer), Entry { peer, ..entry });
    }

    pub fn measured(&mut self, peer: [u8; 32], transfer: u32, bytes: u64) {
        if let Some(entry) = self.running.get_mut(&(peer, transfer)) { entry.bytes = bytes; }
    }

    /// Declined, failed or cancelled.
    pub fn drop_running(&mut self, peer: [u8; 32], transfer: u32) {
        self.running.remove(&(peer, transfer));
    }

    /// The device is gone for good.
    pub fn drop_all_running(&mut self, peer: &[u8; 32]) {
        self.running.retain(|(key, _), _| key != peer);
    }

    pub fn finish(&mut self, peer: [u8; 32], transfer: u32, name: &str) {
        let Some(mut entry) = self.running.remove(&(peer, transfer)) else { return };
        entry.id = self.done.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        (entry.at, entry.name) = (now(), name.to_string());
        if entry.received { raise::ask(Call::Arrived(entry.title.clone())); }
        self.done.insert(0, entry);
        self.done.truncate(MAX);
        // A list that could not be written is still right until the app closes.
        let _ = self.save();
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.done.iter().find(|e| e.id == id)
    }

    pub fn clear(&mut self) {
        self.done.clear();
        if fs::remove_file(&self.file).is_err() && self.file.exists() { let _ = self.save(); }
    }

    pub fn rows(&self, peers: &[StoredPeer]) -> Vec<LiveHistory> {
        let name = |e: &Entry| peers.iter().find(|p| p.static_key == e.peer).map_or(&e.name, |p| &p.name).clone();
        self.done.iter().map(|e| LiveHistory {
            id: e.id,
            name: name(e),
            title: e.title.clone(),
            more: e.more,
            bytes: e.bytes,
            received: e.received,
            at: e.at,
            again: !e.received && !e.paths.is_empty(),
        }).collect()
    }
}
