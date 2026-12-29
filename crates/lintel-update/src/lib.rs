//! Decides whether a release may be installed. No I/O: callers pass bytes in.
//!
//! The order is fixed: signature over the raw manifest bytes first, parsing
//! second, then version and target, then the size and SHA-256 of the file.
//! Whoever delivered the files (GitHub, a disk, a paired device) is a courier
//! and never an authority.
#![forbid(unsafe_code)]

mod digest;
mod keys;
mod manifest;

pub use digest::{Hasher, hex, unhex};
pub use keys::{Keyring, sign, signed_bytes};
pub use manifest::{Artifact, Manifest, build_number, open};

/// The Rust half reads its own version here, so there is one source of truth.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const APP_ID: &str = "online.ta13.lintel";
pub const MANIFEST_NAME: &str = "manifest.json";
pub const SIGNATURE_NAME: &str = "manifest.sig";
/// `manifest.sig` is exactly these raw bytes.
pub const SIGNATURE_LEN: usize = 64;
pub const MAX_MANIFEST: usize = 64 * 1024;
/// Far above any real build; bounds what a download may write.
pub const MAX_ARTIFACT: u64 = 256 * 1024 * 1024;

pub const TARGET_WINDOWS: &str = "windows-x64";
pub const TARGET_ANDROID: &str = "android-arm64";

/// Why a release is not installed. The numbers cross the JNI boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refused {
    /// This build has no release key yet, so it trusts nothing.
    NoKey = 1,
    BadSignature = 2,
    /// Signed, but not a manifest this version understands.
    BadManifest = 3,
    /// Nothing in it for this platform and kind of file.
    WrongTarget = 4,
    /// The installed build itself.
    UpToDate = 5,
    /// Older than the installed build, or than one that already ran here.
    Downgrade = 6,
    /// The file is not the one that was signed.
    Damaged = 7,
    /// The installed build must take an earlier update first.
    NeedsStep = 8,
}

/// The build number of this very version, 0 if it is not `x.y.z`.
pub fn installed_build() -> u64 {
    build_number(VERSION).unwrap_or(0)
}
