//! `manifest.json` as the release workflow writes it, and which file of it
//! this device may install.

use serde::Deserialize;

use crate::{APP_ID, Keyring, MAX_ARTIFACT, MAX_MANIFEST, Refused, unhex};

const SCHEMA: u32 = 1;
const MAX_FILES: usize = 32;
const MAX_NAME: usize = 120;

#[derive(Deserialize)]
struct RawManifest {
    schema: u32,
    app: String,
    version: String,
    build: u64,
    #[serde(default)]
    min_from_build: u64,
    files: Vec<RawFile>,
}

#[derive(Deserialize)]
struct RawFile {
    target: String,
    kind: String,
    name: String,
    size: u64,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    pub target: String,
    pub kind: String,
    /// A plain ASCII file name, safe to join to a folder or a URL.
    pub name: String,
    pub size: u64,
    pub sha256: [u8; 32],
}

/// Only [`open`] makes one, so holding it means the signature was good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    version: String,
    build: u64,
    min_from_build: u64,
    files: Vec<Artifact>,
}

/// `major * 1_000_000 + minor * 1_000 + patch`, also Android's `versionCode`.
pub fn build_number(version: &str) -> Option<u64> {
    let mut parts = version.split('.').map(|part| {
        let plain = !part.is_empty() && part.len() <= 4 && part.bytes().all(|b| b.is_ascii_digit());
        let padded = part.len() > 1 && part.starts_with('0');
        part.parse::<u64>().ok().filter(|_| plain && !padded)
    });
    let (major, minor, patch) = (parts.next()??, parts.next()??, parts.next()??);
    // `versionCode` ends at 2_100_000_000.
    let fits = parts.next().is_none() && major < 2_100 && minor < 1_000 && patch < 1_000;
    fits.then_some(major * 1_000_000 + minor * 1_000 + patch)
}

fn plain_name(name: &str) -> bool {
    let safe = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_');
    !name.is_empty() && name.len() <= MAX_NAME && name.bytes().all(safe) && !name.starts_with('.') && !name.contains("..")
}

/// Checks the signature over the raw bytes, and only then reads them.
pub fn open(raw: &[u8], signature: &[u8], keys: &Keyring) -> Result<Manifest, Refused> {
    if raw.len() > MAX_MANIFEST {
        return Err(Refused::BadManifest);
    }
    keys.verify(raw, signature)?;
    read(raw).ok_or(Refused::BadManifest)
}

fn read(raw: &[u8]) -> Option<Manifest> {
    let raw: RawManifest = serde_json::from_slice(raw).ok()?;
    let known = raw.schema == SCHEMA && raw.app == APP_ID;
    let numbered = raw.build > 0 && build_number(&raw.version) == Some(raw.build);
    if !known || !numbered || raw.files.len() > MAX_FILES {
        return None;
    }
    let files = raw.files.into_iter().map(|file| {
        let sound = plain_name(&file.name) && file.size > 0 && file.size <= MAX_ARTIFACT;
        let sha256 = unhex(&file.sha256).filter(|_| sound)?;
        Some(Artifact { target: file.target, kind: file.kind, name: file.name, size: file.size, sha256 })
    });
    let files: Vec<Artifact> = files.collect::<Option<_>>()?;
    // One file per target and kind, or a check could be made on the wrong one.
    let twice = files.iter().enumerate().any(|(at, file)| {
        files.iter().skip(at + 1).any(|other| (&other.target, &other.kind) == (&file.target, &file.kind))
    });
    (!twice).then_some(Manifest { version: raw.version, build: raw.build, min_from_build: raw.min_from_build, files })
}

impl Manifest {
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn build(&self) -> u64 {
        self.build
    }

    pub fn files(&self) -> &[Artifact] {
        &self.files
    }

    /// `highest` is the newest build that ever ran well here. It is allowed
    /// again, so that a failed start can be tried once more.
    pub fn newer(&self, installed: u64, highest: u64) -> Result<(), Refused> {
        if self.build == installed {
            Err(Refused::UpToDate)
        } else if self.build < installed || self.build < highest {
            Err(Refused::Downgrade)
        } else if installed < self.min_from_build {
            Err(Refused::NeedsStep)
        } else {
            Ok(())
        }
    }

    /// The one file for this platform, whatever the version.
    pub fn file(&self, target: &str, kind: &str) -> Result<&Artifact, Refused> {
        self.files.iter().find(|f| f.target == target && f.kind == kind).ok_or(Refused::WrongTarget)
    }
}
