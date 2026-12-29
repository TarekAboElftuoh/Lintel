//! Streaming SHA-256 with a size bound, and strict lower-case hex.

use sha2::{Digest, Sha256};

use crate::{Artifact, Refused};

/// Feed the bytes that are being written, then ask whether they were right.
pub struct Hasher {
    sha: Sha256,
    seen: u64,
}

impl Default for Hasher {
    fn default() -> Self {
        Self { sha: Sha256::new(), seen: 0 }
    }
}

impl Hasher {
    pub fn update(&mut self, bytes: &[u8]) {
        self.sha.update(bytes);
        self.seen = self.seen.saturating_add(bytes.len() as u64);
    }

    pub fn seen(&self) -> u64 {
        self.seen
    }

    pub fn finish(self) -> (u64, [u8; 32]) {
        (self.seen, self.sha.finalize().into())
    }

    /// Size and hash must both be the signed ones.
    pub fn check(self, wanted: &Artifact) -> Result<(), Refused> {
        let (size, sha) = self.finish();
        if size == wanted.size && sha == wanted.sha256 { Ok(()) } else { Err(Refused::Damaged) }
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Exactly 64 lower-case hex digits, as `sha256sum` prints them.
pub fn unhex(text: &str) -> Option<[u8; 32]> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let text = text.as_bytes();
    if text.len() != 64 {
        return None;
    }
    let mut out = [0; 32];
    for (byte, [high, low]) in out.iter_mut().zip(text.as_chunks::<2>().0) {
        *byte = digit(*high)? << 4 | digit(*low)?;
    }
    Some(out)
}
