//! Resume state. Bonded ranges land out of order, so received data is an extent
//! map, and the resume offset only advances over digest-verified leaves.

use crate::error::ResumeError;
use crate::path::RelPath;

/// Unit of integrity checking.
pub const LEAF_SIZE: u64 = 1 << 20;
/// Most separate ranges a sender may leave open in one file.
pub const MAX_EXTENTS: usize = 4096;

/// Sorted, merged, half-open byte ranges within `0..size`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtentMap {
    size: u64,
    ranges: Vec<(u64, u64)>,
}

impl ExtentMap {
    pub fn new(size: u64) -> Self {
        Self {
            size,
            ranges: Vec::new(),
        }
    }

    pub fn ranges(&self) -> &[(u64, u64)] {
        &self.ranges
    }

    fn end_of(&self, start: u64, len: u64) -> Result<u64, ResumeError> {
        start
            .checked_add(len)
            .filter(|&end| end <= self.size)
            .ok_or(ResumeError::OutOfBounds)
    }

    /// Records a range. Duplicates and overlaps merge.
    pub fn insert(&mut self, start: u64, len: u64) -> Result<(), ResumeError> {
        self.merge(start, len, MAX_EXTENTS)
    }

    fn merge(&mut self, start: u64, len: u64, cap: usize) -> Result<(), ResumeError> {
        let mut end = self.end_of(start, len)?;
        if len == 0 {
            return Ok(());
        }
        let mut start = start;
        // Ranges [first, last) overlap or touch the new one.
        let first = self.ranges.partition_point(|r| r.1 < start);
        let last = self.ranges.partition_point(|r| r.0 <= end);
        if first < last {
            start = start.min(self.ranges[first].0);
            end = end.max(self.ranges[last - 1].1);
        } else if self.ranges.len() >= cap {
            return Err(ResumeError::TooFragmented);
        }
        self.ranges.splice(first..last, [(start, end)]);
        Ok(())
    }

    fn remove(&mut self, start: u64, end: u64, cap: usize) -> Result<(), ResumeError> {
        if start >= end {
            return Ok(());
        }
        let first = self.ranges.partition_point(|r| r.1 <= start);
        let last = self.ranges.partition_point(|r| r.0 < end);
        if first >= last {
            return Ok(());
        }
        let left = (self.ranges[first].0 < start).then_some((self.ranges[first].0, start));
        let right = (self.ranges[last - 1].1 > end).then_some((end, self.ranges[last - 1].1));
        if first + 1 == last && left.is_some() && right.is_some() && self.ranges.len() >= cap {
            return Err(ResumeError::TooFragmented);
        }
        let remnants = left.into_iter().chain(right);
        self.ranges.splice(first..last, remnants);
        Ok(())
    }

    pub fn covers(&self, start: u64, len: u64) -> bool {
        let Ok(end) = self.end_of(start, len) else {
            return false;
        };
        if len == 0 {
            return true;
        }
        let idx = self.ranges.partition_point(|r| r.0 <= start);
        idx > 0 && self.ranges[idx - 1].1 >= end
    }

    /// Length of the unbroken run starting at byte 0.
    pub fn prefix_len(&self) -> u64 {
        match self.ranges.first() {
            Some(&(0, end)) => end,
            _ => 0,
        }
    }
}

/// Identifies the source file. Any difference means: restart this file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeKey {
    /// The peer's static public key.
    pub peer: [u8; 32],
    pub transfer: u32,
    pub path: RelPath,
    pub size: u64,
    pub mtime_ms: i64,
}

/// Receive progress of one file.
#[derive(Debug, Clone)]
pub struct FileResume {
    key: ResumeKey,
    received: ExtentMap,
    verified: ExtentMap,
}

impl FileResume {
    pub fn new(key: ResumeKey) -> Self {
        let received = ExtentMap::new(key.size);
        let verified = ExtentMap::new(key.size);
        Self {
            key,
            received,
            verified,
        }
    }

    pub fn matches(&self, offered: &ResumeKey) -> bool {
        self.key == *offered
    }

    pub fn received(&self) -> &ExtentMap {
        &self.received
    }

    pub fn verified(&self) -> &ExtentMap {
        &self.verified
    }

    /// Records that these bytes were written to our copy. Leaves they touch lose
    /// their verification and must be hashed again. Use [`Self::record_if_new`]
    /// on multi-channel retransmits so duplicate ranges do not unverify leaves.
    pub fn record(&mut self, start: u64, len: u64) -> Result<(), ResumeError> {
        let end = self.received.end_of(start, len)?;
        if len > 0 {
            // Before the insert: the bytes changed even if tracking them fails.
            let first = start - start % LEAF_SIZE;
            let last = end.div_ceil(LEAF_SIZE).saturating_mul(LEAF_SIZE);
            self.verified.remove(first, last, MAX_EXTENTS)?;
        }
        self.received.insert(start, len)
    }

    /// Skips ranges already covered by `received` (returning `Ok(false)`) so
    /// normal multi-channel duplicate packets do not invalidate verified leaves.
    /// Otherwise records the range and returns `Ok(true)`.
    pub fn record_if_new(&mut self, start: u64, len: u64) -> Result<bool, ResumeError> {
        let _end = self.received.end_of(start, len)?;
        if len == 0 || self.received.covers(start, len) {
            return Ok(false);
        }
        self.record(start, len)?;
        Ok(true)
    }

    /// Byte range `(start, len)` of a leaf; the last one may be short.
    pub fn leaf_range(&self, index: u64) -> Result<(u64, u64), ResumeError> {
        let start = index
            .checked_mul(LEAF_SIZE)
            .filter(|&s| s < self.key.size)
            .ok_or(ResumeError::OutOfBounds)?;
        Ok((start, LEAF_SIZE.min(self.key.size - start)))
    }

    /// Marks a leaf verified if `actual` (hashed from our copy) equals `expected`.
    /// On mismatch the leaf is forgotten so that it is sent again.
    /// The digests are not secret, so a plain comparison is enough.
    pub fn verify_leaf(
        &mut self,
        index: u64,
        expected: &[u8; 32],
        actual: &[u8; 32],
    ) -> Result<(), ResumeError> {
        let (start, len) = self.leaf_range(index)?;
        if !self.received.covers(start, len) {
            return Err(ResumeError::LeafIncomplete);
        }
        if expected != actual {
            let end = start + len;
            self.received.remove(start, end, MAX_EXTENTS)?;
            self.verified.remove(start, end, MAX_EXTENTS)?;
            return Err(ResumeError::DigestMismatch);
        }
        self.verified.merge(start, len, MAX_EXTENTS)
    }

    /// Highest byte offset a sender may safely resume from.
    pub fn verified_offset(&self) -> u64 {
        self.verified.prefix_len()
    }

    /// Validates a peer's requested resume offset.
    pub fn check_offset(&self, offset: u64) -> Result<u64, ResumeError> {
        if offset > self.key.size {
            Err(ResumeError::OutOfBounds)
        } else if offset > self.verified_offset() {
            Err(ResumeError::Unverified)
        } else {
            Ok(offset)
        }
    }

    /// All leaves verified. The root digest check is the engine's job.
    pub fn is_complete(&self) -> bool {
        self.verified_offset() == self.key.size
    }
}
