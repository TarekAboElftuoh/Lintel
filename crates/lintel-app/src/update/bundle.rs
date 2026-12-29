//! A release that lies in a folder: the exe or the Portable zip, with
//! `manifest.json` and `manifest.sig` beside it. The folder may have been
//! copied by hand or sent by a paired device; both are only couriers.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use lintel_update::{
    Artifact, Hasher, Keyring, MANIFEST_NAME, MAX_MANIFEST, Refused, SIGNATURE_LEN, SIGNATURE_NAME,
    TARGET_WINDOWS, open,
};

use super::{Fault, zip};

/// Folders looked at in the inbox.
const MAX_LOOK: usize = 512;

/// What this copy accepts.
#[derive(Clone)]
pub struct Gate {
    pub keys: Keyring,
    pub installed: u64,
    /// The newest build that ever ran well here.
    pub highest: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Net,
    Exe(PathBuf),
    /// The zip and what the manifest says about it.
    Zip(PathBuf, Artifact),
}

/// A release whose manifest passed every check. Its file did not yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub build: u64,
    pub exe: Artifact,
    pub source: Source,
}

/// Signature, then contents, then version, then platform.
pub fn admit(raw: &[u8], signature: &[u8], gate: &Gate) -> Result<(Release, Option<Artifact>), Fault> {
    let manifest = open(raw, signature, &gate.keys)?;
    manifest.newer(gate.installed, gate.highest)?;
    let exe = manifest.file(TARGET_WINDOWS, "exe")?.clone();
    let zip = manifest.file(TARGET_WINDOWS, "portable-zip").ok().cloned();
    Ok((Release { version: manifest.version().into(), build: manifest.build(), exe, source: Source::Net }, zip))
}

fn read(path: &Path, most: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(most as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > most { Err(io::ErrorKind::InvalidData.into()) } else { Ok(bytes) }
}

/// `picked` is the exe, the zip, one of the two manifest files, or the folder.
pub fn from_path(picked: &Path, gate: &Gate) -> Result<Release, Fault> {
    let folder = if picked.is_dir() { picked } else { picked.parent().ok_or(Fault::Beside)? };
    let raw = read(&folder.join(MANIFEST_NAME), MAX_MANIFEST).map_err(|_| Fault::Beside)?;
    // One byte more is read, so a longer file is refused and not cut.
    let signature = read(&folder.join(SIGNATURE_NAME), SIGNATURE_LEN).map_err(|_| Fault::Beside)?;
    let (mut release, zip) = admit(&raw, &signature, gate)?;
    let is = |kind: &str| picked.extension().is_some_and(|e| e.eq_ignore_ascii_case(kind));
    release.source = if is("exe") {
        Source::Exe(picked.to_path_buf())
    } else if is("zip") {
        Source::Zip(picked.to_path_buf(), zip.ok_or(Refused::WrongTarget)?)
    } else {
        // The signed name is a plain file name, so it stays in the folder.
        let zip = zip.map(|zip| (folder.join(&zip.name), zip)).filter(|(path, _)| path.is_file());
        match (folder.join(&release.exe.name), zip) {
            (exe, _) if exe.is_file() => Source::Exe(exe),
            (_, Some((path, zip))) => Source::Zip(path, zip),
            _ => return Err(Fault::Beside),
        }
    };
    Ok(release)
}

/// The newest acceptable release among the received files.
pub fn find(inbox: &Path, gate: &Gate) -> Option<Release> {
    let folders = fs::read_dir(inbox).ok()?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    let folders = folders.take(MAX_LOOK).map(|e| e.path());
    std::iter::once(inbox.to_path_buf()).chain(folders)
        .filter_map(|folder| from_path(&folder, gate).ok())
        .max_by_key(|release| release.build)
}

/// The exe out of a zip whose own size and hash are the signed ones.
pub fn unpack(path: &Path, wanted: &Artifact, exe: &Artifact) -> Result<Vec<u8>, Fault> {
    let most = usize::try_from(wanted.size).map_err(|_| Refused::Damaged)?;
    let bytes = read(path, most).map_err(|_| Refused::Damaged)?;
    let mut hasher = Hasher::default();
    hasher.update(&bytes);
    hasher.check(wanted)?;
    Ok(zip::extract(&bytes, "Lintel.exe", exe.size).ok_or(Refused::Damaged)?)
}
