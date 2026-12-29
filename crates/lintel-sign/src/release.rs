//! A folder with the files of one release and its `manifest.json`.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use lintel_update::{
    Artifact, Hasher, Keyring, MANIFEST_NAME, MAX_MANIFEST, Manifest, SIGNATURE_LEN, SIGNATURE_NAME, hex, open,
};

fn read(path: &Path, most: usize) -> Result<Vec<u8>, String> {
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut bytes = Vec::new();
    File::open(path).map_err(failed)?.take(most as u64 + 1).read_to_end(&mut bytes).map_err(failed)?;
    if bytes.len() > most { Err(format!("{} is too large", path.display())) } else { Ok(bytes) }
}

/// The exact bytes: they are signed as they are, never written again.
pub fn load(dir: &Path) -> Result<Vec<u8>, String> {
    read(&dir.join(MANIFEST_NAME), MAX_MANIFEST)
}

/// The same reader that Lintel uses, so what it would refuse is not signed.
fn parsed(raw: &[u8]) -> Result<Manifest, String> {
    let (public, signature) = lintel_update::sign(&[1; 32], raw);
    open(raw, &signature, &Keyring::of(&[public])).map_err(|_| format!("{MANIFEST_NAME} is not a manifest that Lintel accepts"))
}

fn matches(dir: &Path, file: &Artifact) -> Result<(), String> {
    let path = dir.join(&file.name);
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut source = File::open(&path).map_err(failed)?;
    let (mut hasher, mut buffer) = (Hasher::default(), vec![0; 1 << 16]);
    loop {
        match source.read(&mut buffer).map_err(failed)? {
            0 => break,
            count => hasher.update(buffer.get(..count).unwrap_or_default()),
        }
    }
    hasher.check(file).map_err(|_| format!("{} does not match {MANIFEST_NAME}", file.name))
}

fn checked(dir: &Path, manifest: &Manifest) -> Result<String, String> {
    if manifest.files().is_empty() {
        return Err(format!("{MANIFEST_NAME} lists no files"));
    }
    let mut shown = format!("Lintel {} (build {})", manifest.version(), manifest.build());
    for file in manifest.files() {
        matches(dir, file)?;
        shown += &format!("\n  {}  {} bytes  {}", file.name, file.size, hex(&file.sha256));
    }
    Ok(shown)
}

/// Checks every listed file and says what is about to be signed.
pub fn describe(dir: &Path, raw: &[u8]) -> Result<String, String> {
    checked(dir, &parsed(raw)?)
}

pub fn sign(dir: &Path, raw: &[u8], seed: &[u8; 32]) -> Result<[u8; 32], String> {
    let (public, signature) = lintel_update::sign(seed, raw);
    std::fs::write(dir.join(SIGNATURE_NAME), signature).map_err(|e| e.to_string())?;
    Ok(public)
}

pub fn verify(dir: &Path, keys: &Keyring) -> Result<String, String> {
    let (raw, signature) = (load(dir)?, read(&dir.join(SIGNATURE_NAME), SIGNATURE_LEN)?);
    let manifest = open(&raw, &signature, keys).map_err(|why| format!("refused: {why:?}"))?;
    Ok(format!("Good signature. {}", checked(dir, &manifest)?))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn folder(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lintel-sign-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_folder_is_signed_and_any_later_change_is_seen() {
        let dir = folder("release");
        std::fs::write(dir.join("Lintel.exe"), b"payload").unwrap();
        let mut hasher = Hasher::default();
        hasher.update(b"payload");
        let sha = hex(&hasher.finish().1);
        let raw = format!(
            r#"{{"schema":1,"app":"online.ta13.lintel","version":"2.0.0","build":2000000,"released":"2027-02-01",
            "files":[{{"target":"windows-x64","kind":"exe","name":"Lintel.exe","size":7,"sha256":"{sha}"}}]}}"#
        );
        std::fs::write(dir.join(MANIFEST_NAME), &raw).unwrap();

        let bytes = load(&dir).unwrap();
        assert!(describe(&dir, &bytes).unwrap().contains("2.0.0"));
        let public = sign(&dir, &bytes, &[3; 32]).unwrap();
        let keys = Keyring::of(&[public]);
        assert!(verify(&dir, &keys).is_ok());
        assert_eq!(load(&dir).unwrap(), raw.as_bytes(), "the signed file was rewritten");
        assert!(verify(&dir, &Keyring::of(&[lintel_update::sign(&[4; 32], b"").0])).is_err());

        std::fs::write(dir.join("Lintel.exe"), b"Payload").unwrap();
        assert!(verify(&dir, &keys).is_err() && describe(&dir, &bytes).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
