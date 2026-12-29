//! The private key file: 32 random bytes, sealed with a passphrase.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use lintel_crypto::Secret;
use lintel_crypto::vault::{open_with_passphrase, seal_with_passphrase};
use zeroize::Zeroizing;

const MIN_PASSPHRASE: usize = 12;
const MAX_FILE: u64 = 4096;

/// Never over an existing key, and never where git could pick it up.
pub fn may_write(out: &Path) -> Result<(), String> {
    if out.exists() {
        return Err(format!("{} exists already; it is left as it is", out.display()));
    }
    let full = std::path::absolute(out).map_err(|e| e.to_string())?;
    match full.ancestors().skip(1).find(|dir| dir.join(".git").exists()) {
        Some(repo) => Err(format!("{} is a git repository; keep the key outside it", repo.display())),
        None => Ok(()),
    }
}

/// Writes a fresh key and returns its public half.
pub fn create(out: &Path, passphrase: &str) -> Result<[u8; 32], String> {
    may_write(out)?;
    if passphrase.chars().count() < MIN_PASSPHRASE {
        return Err(format!("use {MIN_PASSPHRASE} characters or more"));
    }
    let seed = Secret::<32>::random().map_err(|e| e.to_string())?;
    let sealed = seal_with_passphrase(passphrase, seed.expose()).map_err(|e| e.to_string())?;
    let write = || -> std::io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(out)?;
        file.write_all(&sealed)?;
        file.sync_all()
    };
    write().map_err(|e| format!("{}: {e}", out.display()))?;
    // Read back: a key that cannot be opened must not become the release key.
    let again = open(out, passphrase)?;
    Ok(lintel_update::sign(&again, b"").0)
}

pub fn open(file: &Path, passphrase: &str) -> Result<Zeroizing<[u8; 32]>, String> {
    let size = std::fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?.len();
    if size > MAX_FILE {
        return Err(format!("{} is not a Lintel key", file.display()));
    }
    let sealed = std::fs::read(file).map_err(|e| e.to_string())?;
    let plain = open_with_passphrase(passphrase, &sealed).map_err(|e| match e.kind() {
        std::io::ErrorKind::Unsupported => e.to_string(),
        _ => "wrong passphrase, or a damaged key file".into(),
    })?;
    let mut seed = Zeroizing::new([0; 32]);
    if plain.len() != seed.len() {
        return Err(format!("{} is not a Lintel key", file.display()));
    }
    seed.copy_from_slice(&plain);
    Ok(seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_sealed_never_overwritten_and_never_in_a_repository() {
        let dir = crate::release::tests::folder("key");
        let file = dir.join("release.key");
        assert!(create(&file, "too short").is_err());
        let public = create(&file, "a long enough phrase").unwrap();
        let seed = open(&file, "a long enough phrase").unwrap();
        assert_eq!(lintel_update::sign(&seed, b"").0, public);
        let stored = std::fs::read(&file).unwrap();
        assert!(!stored.windows(32).any(|part| part == &seed[..]), "stored in the clear");
        assert!(open(&file, "another long phrase").is_err());
        assert!(create(&file, "a long enough phrase").is_err(), "overwritten");
        std::fs::create_dir(dir.join(".git")).unwrap();
        assert!(create(&dir.join("other.key"), "a long enough phrase").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
