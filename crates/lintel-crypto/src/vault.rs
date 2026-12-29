//! Passphrase-protected sealing (D3, D4): ChaCha20-Poly1305 under an Argon2id key,
//! fresh 32-byte random salt per save, and wiped key and work memory.
//! Plaintext vaults are never accepted or written.

use std::io;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use snow::params::CipherChoice;
use zeroize::Zeroizing;

use crate::resolver::zeroizing;
use crate::secret::Secret;

/// Marks a passphrase-protected blob of any format version.
const FAMILY: &[u8; 4] = b"LNTP";
/// Format `v2`: Argon2id with the parameters below. They belong to the version
/// and are never read from the file. `v1` (iterated BLAKE3) was never released.
pub const MAGIC: &[u8; 5] = b"LNTP\x02";
const SALT_LEN: usize = 32;
const TAG_LEN: usize = 16;
const HEADER_LEN: usize = MAGIC.len() + SALT_LEN;
// RFC 9106, second recommended profile: 64 MiB, 3 passes, 4 lanes.
const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;
const LANES: u32 = 4;

/// True when `data` is a passphrase blob, of a known version or not.
pub fn is_passphrase_blob(data: &[u8]) -> bool {
    data.starts_with(FAMILY)
}

fn derive_key(passphrase: &str, salt: &[u8; SALT_LEN]) -> io::Result<Secret<32>> {
    let failed = |e: argon2::Error| io::Error::other(format!("argon2id: {e}"));
    let params = Params::new(MEMORY_KIB, PASSES, LANES, Some(32)).map_err(failed)?;
    // Allocated here so that it can be wiped, and so that no memory is an error.
    let mut work = Zeroizing::new(Vec::new());
    work.try_reserve_exact(params.block_count())
        .map_err(|_| io::Error::from(io::ErrorKind::OutOfMemory))?;
    work.resize(params.block_count(), Block::default());
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(passphrase.as_bytes(), salt, &mut key[..], &mut work[..])
        .map_err(failed)?;
    Ok(Secret::take_from(&mut key))
}

/// Seals `plain` with a non-empty `passphrase` and a fresh random 32-byte salt.
pub fn seal_with_passphrase(passphrase: &str, plain: &[u8]) -> io::Result<Vec<u8>> {
    if passphrase.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty portable passphrase refused",
        ));
    }
    let salt = Secret::<SALT_LEN>::random().map_err(|e| io::Error::other(e.to_string()))?;
    let key = derive_key(passphrase, salt.expose())?;
    let mut cipher = zeroizing()
        .resolve_cipher(&CipherChoice::ChaChaPoly)
        .ok_or_else(|| io::Error::other("chacha unavailable"))?;
    cipher.set(key.expose());

    let mut out = Vec::with_capacity(HEADER_LEN + plain.len() + TAG_LEN);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(salt.expose());
    let aad = out.clone();
    let start = out.len();
    out.resize(start + plain.len() + TAG_LEN, 0);
    let written = cipher.encrypt(0, &aad, plain, &mut out[start..]);
    out.truncate(start + written);
    Ok(out)
}

/// Opens a passphrase-protected vault blob; fails on wrong passphrase or tampering.
pub fn open_with_passphrase(passphrase: &str, sealed: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
    if is_passphrase_blob(sealed) && sealed.get(FAMILY.len()).is_some_and(|v| *v != MAGIC[4]) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unsupported passphrase vault format version",
        ));
    }
    if passphrase.is_empty() || !sealed.starts_with(MAGIC) || sealed.len() < HEADER_LEN + TAG_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid portable vault",
        ));
    }
    let mut salt = [0u8; SALT_LEN];
    salt.copy_from_slice(&sealed[MAGIC.len()..HEADER_LEN]);
    let aad = &sealed[..HEADER_LEN];
    let body = &sealed[HEADER_LEN..];

    let key = derive_key(passphrase, &salt)?;
    let mut cipher = zeroizing()
        .resolve_cipher(&CipherChoice::ChaChaPoly)
        .ok_or_else(|| io::Error::other("chacha unavailable"))?;
    cipher.set(key.expose());

    let mut plain = Zeroizing::new(vec![0u8; body.len() - TAG_LEN]);
    let written = cipher
        .decrypt(0, aad, body, &mut plain)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "wrong passphrase or corrupted vault"))?;
    plain.truncate(written);
    Ok(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_tamper_rejection() {
        let msg = b"{\"private_key\":[1,2,3]}";
        let sealed = seal_with_passphrase("correct-horse-battery", msg).unwrap();
        assert!(is_passphrase_blob(&sealed));
        let opened = open_with_passphrase("correct-horse-battery", &sealed).unwrap();
        assert_eq!(&opened[..], msg);

        assert!(open_with_passphrase("wrong-passphrase", &sealed).is_err());
        assert!(seal_with_passphrase("", msg).is_err());

        let mut tampered = sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(open_with_passphrase("correct-horse-battery", &tampered).is_err());

        let mut salted = sealed.clone();
        salted[MAGIC.len()] ^= 0x01;
        assert!(open_with_passphrase("correct-horse-battery", &salted).is_err());
        for cut in [0, 4, MAGIC.len(), HEADER_LEN, HEADER_LEN + TAG_LEN - 1] {
            assert!(open_with_passphrase("correct-horse-battery", &sealed[..cut]).is_err());
        }
    }

    #[test]
    fn other_format_versions_are_named_as_such() {
        for version in [0x01, 0x03] {
            let mut old = seal_with_passphrase("correct-horse-battery", b"x").unwrap();
            old[4] = version;
            assert!(is_passphrase_blob(&old), "must never be taken for a DPAPI blob");
            let err = open_with_passphrase("correct-horse-battery", &old).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::Unsupported);
        }
    }

    #[test]
    fn the_key_is_argon2id_with_the_stated_parameters() {
        let salt = [7u8; SALT_LEN];
        let params = Params::new(65_536, 3, 4, Some(32)).unwrap();
        let mut expected = [0u8; 32];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(b"correct-horse-battery", &salt, &mut expected)
            .unwrap();
        assert_eq!(derive_key("correct-horse-battery", &salt).unwrap().expose(), &expected);
    }
}
