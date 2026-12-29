//! One file being received: extents, leaf digests, retries and held `DONE`s.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;

use lintel_proto::resume::LEAF_SIZE;
use lintel_proto::{FileResume, RelPath, ResumeKey};

use crate::integrity::{MAX_LEAF_RETRIES, leaf_count, leaf_hash, leaf_range};
use crate::session::Ranges;
use crate::storage::{Inbox, PartFile};

/// Early `DONE`s held per file.
const MAX_HELD: usize = 4096;

pub(super) type Key = ([u8; 32], u32, RelPath, u64, i64);

pub(super) struct RxFile {
    pub size: u64,
    pub name: String,
    pub resume: FileResume,
    pub part: PartFile,
    pub digests: BTreeMap<u64, [u8; 32]>,
    retries: HashMap<u64, u8>,
    /// Failed leaves whose bytes have not started to arrive again.
    rejected: HashSet<u64>,
    /// Failed attempts to move the verified file into place.
    pub commit_tries: u8,
    pub durable: Durable,
    pub held_leaves: BTreeMap<u64, [u8; 32]>,
    pub held_root: Option<[u8; 32]>,
    pub committed: bool,
}

/// Whether the verified bytes are flushed to disk.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Durable {
    No,
    Syncing,
    Yes,
}

pub(super) enum Leaf {
    Verified,
    Resend,
    GiveUp,
}

impl RxFile {
    pub fn new(mut part: PartFile, key: Key) -> Self {
        part.expect(key.3);
        let (peer, transfer, path, size, mtime_ms) = key;
        let name = path.as_str().to_owned();
        let key = ResumeKey {
            peer,
            transfer,
            path,
            size,
            mtime_ms,
        };
        Self {
            size,
            name,
            resume: FileResume::new(key),
            part,
            digests: BTreeMap::new(),
            retries: HashMap::new(),
            rejected: HashSet::new(),
            commit_tries: 0,
            durable: Durable::No,
            held_leaves: BTreeMap::new(),
            held_root: None,
            committed: false,
        }
    }

    /// Writes only the bytes not held yet, so duplicates cannot unverify a
    /// leaf. Returns how many were new. `None` means outside the file.
    pub fn write(
        &mut self,
        inbox: &mut Inbox,
        offset: u64,
        data: &[u8],
    ) -> io::Result<Option<u64>> {
        let len = data.len() as u64;
        if offset.checked_add(len).is_none_or(|end| end > self.size) {
            return Ok(None);
        }
        let mut have = Ranges::default();
        for &(start, end) in self.resume.received().ranges() {
            have.insert(start, end - start);
        }
        let mut new = 0;
        for (start, n) in have.gaps(offset, len) {
            let from = (start - offset) as usize;
            self.part
                .write_at(inbox, start, &data[from..from + n as usize])?;
            self.resume
                .record(start, n)
                .map_err(|_| io::Error::other("too many ranges"))?;
            for leaf in start / LEAF_SIZE..=(start + n - 1) / LEAF_SIZE {
                self.rejected.remove(&leaf);
            }
            new += n;
        }
        Ok(Some(new))
    }

    pub fn is_verified(&self, leaf: u64) -> bool {
        leaf_range(self.size, leaf)
            .is_some_and(|(start, len)| self.resume.verified().covers(start, len))
    }

    pub fn is_received(&self, leaf: u64) -> bool {
        leaf_range(self.size, leaf)
            .is_some_and(|(start, len)| self.resume.received().covers(start, len))
    }

    /// The leaf failed its digest and has not arrived again.
    pub fn was_rejected(&self, leaf: u64) -> bool {
        self.rejected.contains(&leaf)
    }

    pub fn hold_leaf(&mut self, leaf: u64, digest: [u8; 32]) {
        if self.held_leaves.len() < MAX_HELD {
            self.held_leaves.insert(leaf, digest);
        }
    }

    /// Held leaves that `offset..offset + len` may have completed.
    pub fn ready_leaves(&mut self, offset: u64, len: u64) -> Vec<(u64, [u8; 32])> {
        let last = offset.saturating_add(len.max(1) - 1) / LEAF_SIZE;
        let ready: Vec<_> = self
            .held_leaves
            .range(offset / LEAF_SIZE..=last)
            .filter(|(i, _)| self.is_received(**i))
            .map(|(i, d)| (*i, *d))
            .collect();
        for (leaf, _) in &ready {
            self.held_leaves.remove(leaf);
        }
        ready
    }

    /// Hashes our own copy of a fully received leaf against the sender's.
    pub fn verify(
        &mut self,
        inbox: &mut Inbox,
        leaf: u64,
        expected: &[u8; 32],
    ) -> io::Result<Leaf> {
        let Some((start, len)) = leaf_range(self.size, leaf) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let actual = leaf_hash(&self.part.read_at(inbox, start, len as usize)?);
        if self.resume.verify_leaf(leaf, expected, &actual).is_ok() {
            self.digests.insert(leaf, actual);
            return Ok(Leaf::Verified);
        }
        let tries = self.retries.entry(leaf).or_insert(0);
        *tries += 1;
        self.rejected.insert(leaf);
        Ok(if *tries > MAX_LEAF_RETRIES {
            Leaf::GiveUp
        } else {
            Leaf::Resend
        })
    }

    pub fn all_verified(&self) -> bool {
        self.resume.is_complete() && self.digests.len() as u64 == leaf_count(self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_leaf_is_resent_three_times_then_given_up() {
        let dir = std::env::temp_dir().join(format!("lintel-leaf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut inbox = Inbox::new(dir.clone());
        let path = RelPath::parse("a.bin").unwrap();
        let part = PartFile::new(&inbox, path.clone(), 1, 0);
        let mut file = RxFile::new(part, ([0; 32], 1, path, 3, 0));
        for attempt in 0..=MAX_LEAF_RETRIES {
            assert_eq!(file.write(&mut inbox, 0, b"abc").unwrap(), Some(3));
            assert_eq!(file.write(&mut inbox, 0, b"abc").unwrap(), Some(0));
            let outcome = file.verify(&mut inbox, 0, &[0; 32]).unwrap();
            let gave_up = matches!(outcome, Leaf::GiveUp);
            assert_eq!(gave_up, attempt == MAX_LEAF_RETRIES);
            assert!(file.was_rejected(0) && !file.is_received(0));
        }
        // Once bytes arrive again, an early `DONE` is held, not refused.
        file.write(&mut inbox, 0, b"a").unwrap();
        assert!(!file.was_rejected(0));
        assert_eq!(file.write(&mut inbox, 2, b"xy").unwrap(), None);
        file.part.discard();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
