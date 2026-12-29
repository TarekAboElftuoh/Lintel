//! Commitment and code derivation.

use std::fmt;
use std::time::Instant;

use zeroize::Zeroize;

use crate::error::CryptoError;
use crate::handshake::XxSession;
use crate::secret::Secret;
use crate::transport::Record;

const COMMIT_DOMAIN: &[u8] = b"Lintel-SAS-Commit-v2";
const SAS_DOMAIN: &[u8] = b"Lintel-SAS-v2";

/// The code both screens show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SasCode(pub(super) u32);

impl fmt::Display for SasCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:03} {:03}", self.0 / 1000, self.0 % 1000)
    }
}

pub(super) fn commitment(xx: &XxSession, r_i: &[u8]) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new_keyed(&xx.hash);
    for part in [
        COMMIT_DOMAIN,
        &xx.initiator_static,
        &xx.responder_static,
        r_i,
    ] {
        hasher.update(part);
    }
    let hash = hasher.finalize();
    hasher.zeroize();
    hash
}

pub(super) fn derive_code(xx: &XxSession, r_i: &[u8; 32], r_r: &[u8; 32]) -> SasCode {
    let mut hasher = blake3::Hasher::new();
    for part in [
        SAS_DOMAIN,
        &xx.hash,
        &xx.initiator_static,
        &xx.responder_static,
        r_i,
        r_r,
    ] {
        hasher.update(part);
    }
    let digest = *hasher.finalize().as_bytes();
    hasher.zeroize();
    let mut head = [0u8; 8];
    head.copy_from_slice(&digest[..8]);
    SasCode((u64::from_be_bytes(head) % 1_000_000) as u32)
}

/// Opens a record that must hold exactly 32 bytes.
pub(super) fn open32(
    xx: &XxSession,
    record: &Record,
    now: Instant,
) -> Result<Secret<32>, CryptoError> {
    let plaintext = xx.channel.open(record, now)?;
    let mut bytes: [u8; 32] = plaintext
        .as_slice()
        .try_into()
        .map_err(|_| CryptoError::Protocol)?;
    Ok(Secret::take_from(&mut bytes))
}
