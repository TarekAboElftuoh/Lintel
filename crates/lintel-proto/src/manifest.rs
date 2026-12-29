//! Transfer manifest. Built one entry at a time, so sending can start mid-walk.

use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;

use crate::error::ManifestError;
use crate::path::RelPath;

/// Most entries in one transfer.
pub const MAX_ENTRIES: usize = 1_000_000;
/// Most distinct path-component nodes (files + folders) tracked in the trie.
pub const MAX_SEEN_NODES: usize = MAX_ENTRIES;
/// Most bytes of path storage (raw + folded + trie overhead) in one transfer.
/// With [`MAX_ENTRIES`] and [`MAX_SEEN_NODES`], this bounds peer-driven RAM.
pub const MAX_PATH_BYTES: usize = 64 << 20;
/// Approximate per-node heap/map overhead (`String` headers + `HashMap` bucket).
const NODE_OVERHEAD: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// `mtime_ms` is milliseconds since the Unix epoch.
    File { size: u64, mtime_ms: i64 },
    /// Listed so that empty folders survive.
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: RelPath,
    pub kind: EntryKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Node {
    File,
    /// `listed` is false when the folder is only implied by a child's path.
    Folder {
        listed: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TrieNode {
    id: u32,
    spelling: String,
    kind: Node,
}

/// The entries of one transfer. An entry's index is the frame header's `file`.
#[derive(Default)]
pub struct Manifest {
    transfer: u32,
    entries: Vec<Entry>,
    total_bytes: u64,
    path_bytes: usize,
    /// Component trie keyed by `(parent_id, nfc_case_folded_component)`.
    /// Root has `parent_id = 0`.
    seen: HashMap<(u32, String), TrieNode>,
}

impl Manifest {
    pub fn new(transfer: u32) -> Self {
        Self {
            transfer,
            ..Self::default()
        }
    }

    pub fn transfer(&self) -> u32 {
        self.transfer
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Number of distinct path-component nodes currently indexed.
    pub fn seen_nodes(&self) -> usize {
        self.seen.len()
    }

    /// Accounted path and trie memory bytes.
    pub fn path_bytes(&self) -> usize {
        self.path_bytes
    }

    /// Adds an entry and returns its index. A rejected entry changes nothing.
    pub fn push(&mut self, entry: Entry) -> Result<u32, ManifestError> {
        if self.entries.len() >= MAX_ENTRIES {
            return Err(ManifestError::TooManyEntries);
        }
        let size = match entry.kind {
            EntryKind::File { size, .. } => size,
            EntryKind::Folder => 0,
        };
        let total = self
            .total_bytes
            .checked_add(size)
            .ok_or(ManifestError::SizeOverflow)?;

        let leaf_kind = match entry.kind {
            EntryKind::File { .. } => Node::File,
            EntryKind::Folder => Node::Folder { listed: true },
        };

        let components: Vec<&str> = entry.path.components().collect();
        let leaf_idx = components.len() - 1;
        let mut parent_id = 0u32;
        let mut matched = true;
        let mut pending: Vec<(&str, String)> = Vec::new();
        let mut update_leaf_key: Option<(u32, String)> = None;
        let mut added_bytes = entry.path.as_str().len();

        for (idx, &raw) in components.iter().enumerate() {
            let is_leaf = idx == leaf_idx;
            let folded = fold_component(raw);
            if matched {
                let key = (parent_id, folded);
                match self.seen.get(&key) {
                    Some(node) if node.spelling != raw => {
                        return Err(ManifestError::CaseCollision);
                    }
                    Some(node) if !is_leaf => {
                        if node.kind == Node::File {
                            return Err(ManifestError::FileAsFolder);
                        }
                        parent_id = node.id;
                    }
                    Some(node) => match (node.kind, leaf_kind) {
                        // An implied folder may be listed once afterwards.
                        (Node::Folder { listed: false }, Node::Folder { listed: true }) => {
                            update_leaf_key = Some(key);
                        }
                        (Node::File, Node::Folder { .. }) | (Node::Folder { .. }, Node::File) => {
                            return Err(ManifestError::FileAsFolder);
                        }
                        _ => return Err(ManifestError::Duplicate),
                    },
                    None => {
                        matched = false;
                        added_bytes = added_bytes.saturating_add(node_cost(raw, &key.1));
                        pending.push((raw, key.1));
                    }
                }
            } else {
                added_bytes = added_bytes.saturating_add(node_cost(raw, &folded));
                pending.push((raw, folded));
            }
        }

        if self.seen.len().saturating_add(pending.len()) > MAX_SEEN_NODES {
            return Err(ManifestError::TooManyEntries);
        }
        let new_path_bytes = self.path_bytes.saturating_add(added_bytes);
        if new_path_bytes > MAX_PATH_BYTES {
            return Err(ManifestError::TooManyEntries);
        }

        if let Some(key) = update_leaf_key {
            if let Some(node) = self.seen.get_mut(&key) {
                node.kind = Node::Folder { listed: true };
            }
        } else {
            let pending_len = pending.len();
            for (i, (raw, folded)) in pending.into_iter().enumerate() {
                let id = (self.seen.len() + 1) as u32;
                let kind = if i + 1 == pending_len {
                    leaf_kind
                } else {
                    Node::Folder { listed: false }
                };
                self.seen.insert(
                    (parent_id, folded),
                    TrieNode {
                        id,
                        spelling: raw.to_owned(),
                        kind,
                    },
                );
                parent_id = id;
            }
        }

        self.total_bytes = total;
        self.path_bytes = new_path_bytes;
        let index = self.entries.len() as u32;
        self.entries.push(entry);
        Ok(index)
    }
}

/// Redacted: the entries and the index hold paths.
impl core::fmt::Debug for Manifest {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Manifest")
            .field("transfer", &self.transfer)
            .field("entries", &self.entries.len())
            .field("total_bytes", &self.total_bytes)
            .finish()
    }
}

fn node_cost(raw: &str, folded: &str) -> usize {
    raw.len()
        .saturating_add(folded.len())
        .saturating_add(NODE_OVERHEAD)
}

/// NFC normalization + full Unicode case folding so `ẞ`, `ß`, `ss` and NFC/NFD
/// equivalents (e.g. `café`) all collide identically across NTFS/F2FS/APFS.
fn fold_component(component: &str) -> String {
    component
        .nfc()
        .flat_map(char::to_lowercase)
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .nfc()
        .collect()
}
