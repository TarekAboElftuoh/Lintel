//! Single source of truth for Windows installed vs. Portable paths (blueprint §3.6).
//!
//! Portable mode activates when `portable.marker` (or `portable.txt`) sits beside the exe.
//! Everything then lives under `<exe_dir>\Lintel-data\`; read-only folders fail loudly
//! rather than silently falling back to `%LOCALAPPDATA%`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Marker filenames checked beside the executable.
pub const PORTABLE_MARKERS: [&str; 2] = ["portable.marker", "portable.txt"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    pub portable: bool,
    pub data_dir: PathBuf,
    pub vault: PathBuf,
    pub inbox: PathBuf,
    pub temp_dir: PathBuf,
    pub pipe_name: String,
}

impl AppPaths {
    /// Detects installed vs. portable paths for the current executable.
    pub fn detect() -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        Self::detect_from(&exe)
    }

    /// Detects paths relative to `exe`. Verifies writability in portable mode.
    pub fn detect_from(exe: &Path) -> io::Result<Self> {
        let exe_dir = exe.parent().unwrap_or_else(|| Path::new("."));
        let portable = PORTABLE_MARKERS.iter().any(|m| exe_dir.join(m).is_file());
        if portable {
            let data_dir = exe_dir.join("Lintel-data");
            ensure_writable(&data_dir)?;
            let inbox = data_dir.join("Received");
            let temp_dir = data_dir.join("tmp");
            let pipe_name = portable_pipe_name(&data_dir);
            Ok(Self {
                portable: true,
                vault: data_dir.join("vault.dpapi"),
                data_dir,
                inbox,
                temp_dir,
                pipe_name,
            })
        } else {
            let data_dir = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("Lintel");
            let inbox = std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("Downloads")
                .join("Lintel");
            Ok(Self {
                portable: false,
                vault: data_dir.join("vault.dpapi"),
                data_dir,
                inbox,
                temp_dir: std::env::temp_dir(),
                pipe_name: crate::runtime::shell::handoff_pipe_name(),
            })
        }
    }
}

fn ensure_writable(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let probe = dir.join(".lintel-write-probe");
    fs::write(&probe, b"ok")?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

/// Hashes `data_dir` with FNV-1a 64-bit so portable instances never collide with
/// installed copies or with other portable folders on the same PC.
pub fn portable_pipe_name(data_dir: &Path) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in data_dir.to_string_lossy().to_ascii_lowercase().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!(r"\\.\pipe\Lintel-SendHandoff-v1-p-{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lintel-paths-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_portable_marker_and_isolates_paths_and_pipe() {
        let dir = temp_dir("marker");
        let exe = dir.join("Lintel.exe");
        fs::write(&exe, b"").unwrap();
        fs::write(dir.join("portable.marker"), b"").unwrap();

        let paths = AppPaths::detect_from(&exe).unwrap();
        assert!(paths.portable);
        assert_eq!(paths.data_dir, dir.join("Lintel-data"));
        assert_eq!(paths.vault, dir.join("Lintel-data").join("vault.dpapi"));
        assert_eq!(paths.inbox, dir.join("Lintel-data").join("Received"));
        assert_eq!(paths.temp_dir, dir.join("Lintel-data").join("tmp"));
        assert!(paths.pipe_name.contains("-p-"));
        assert_ne!(paths.pipe_name, crate::runtime::shell::handoff_pipe_name());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_portable_txt_and_installed_default() {
        let dir = temp_dir("txt");
        let exe = dir.join("Lintel.exe");
        fs::write(&exe, b"").unwrap();

        let installed = AppPaths::detect_from(&exe).unwrap();
        assert!(!installed.portable);
        assert_eq!(installed.pipe_name, crate::runtime::shell::handoff_pipe_name());

        fs::write(dir.join("portable.txt"), b"").unwrap();
        let portable = AppPaths::detect_from(&exe).unwrap();
        assert!(portable.portable);

        let _ = fs::remove_dir_all(&dir);
    }
}
