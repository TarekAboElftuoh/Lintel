//! Passphrase-protected portable vault encryption (D3): ChaCha20-Poly1305 with
//! iterated BLAKE3 key derivation, fresh 32-byte random salt per save, and zeroized keys.
//! Plaintext vaults are never accepted or written.

use std::io;

use snow::params::CipherChoice;
use zeroize::Zeroizing;

use crate::resolver::zeroizing;
use crate::secret::Secret;

/// Magic header identifying a passphrase-protected portable vault (`v1`).
pub const MAGIC: &[u8; 5] = b"LNTP\x01";
const SALT_LEN: usize = 32;
const TAG_LEN: usize = 16;
const HEADER_LEN: usize = MAGIC.len() + SALT_LEN;
const CONTEXT: &str = "Lintel-Portable-Vault-v1";

#[cfg(test)]
const KDF_ROUNDS: u32 = 1_000;
#[cfg(not(test))]
const KDF_ROUNDS: u32 = 200_000;

/// True when `data` begins with the portable passphrase vault magic header.
pub fn is_passphrase_blob(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

fn derive_key(passphrase: &str, salt: &[u8; SALT_LEN]) -> Secret<32> {
    let mut seed = Zeroizing::new(Vec::with_capacity(passphrase.len() + salt.len()));
    seed.extend_from_slice(passphrase.as_bytes());
    seed.extend_from_slice(salt);
    let mut cur = Zeroizing::new(blake3::derive_key(CONTEXT, &seed));
    for _ in 0..KDF_ROUNDS {
        let next = blake3::keyed_hash(&cur, salt);
        cur.copy_from_slice(next.as_bytes());
    }
    Secret::take_from(&mut cur)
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
    let key = derive_key(passphrase, salt.expose());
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
    if passphrase.is_empty() || !is_passphrase_blob(sealed) || sealed.len() < HEADER_LEN + TAG_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid portable vault",
        ));
    }
    let mut salt = [0u8; SALT_LEN];
    salt.copy_from_slice(&sealed[MAGIC.len()..HEADER_LEN]);
    let aad = &sealed[..HEADER_LEN];
    let body = &sealed[HEADER_LEN..];

    let key = derive_key(passphrase, &salt);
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
    }
}
