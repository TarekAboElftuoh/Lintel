//! What the user chose in Settings. Kept in the vault beside the pairings.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Missing fields come from vaults of earlier versions and take their default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReceivePrefs {
    pub trusted: bool,
    pub background: bool,
    pub clipboard: bool,
    pub skip: bool,
    /// English unless the user switched.
    pub arabic: bool,
    /// Where received files go; `None` is `Downloads\Lintel`.
    pub folder: Option<PathBuf>,
}

impl Default for ReceivePrefs {
    fn default() -> Self {
        Self { trusted: true, background: true, clipboard: false, skip: true, arabic: false, folder: None }
    }
}

/// Whether files can be written there now. Makes the folder if it is missing.
pub(crate) fn usable(folder: &Path) -> bool {
    if !folder.is_absolute() || std::fs::create_dir_all(folder).is_err() { return false; }
    let probe = folder.join(format!(".lintel-{}.tmp", std::process::id()));
    let written = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    written
}

/// The chosen folder, or `home` while it cannot be used (a drive that is away).
pub(crate) fn landing_folder(chosen: Option<&Path>, home: &Path) -> PathBuf {
    chosen.filter(|folder| usable(folder)).unwrap_or(home).to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vault_from_before_keeps_its_choices_and_is_english() {
        let old = r#"{"trusted":false,"background":false,"clipboard":true,"skip":false}"#;
        let prefs: ReceivePrefs = serde_json::from_str(old).unwrap();
        assert!(!prefs.trusted && !prefs.background && prefs.clipboard && !prefs.skip);
        assert!(!prefs.arabic && prefs.folder.is_none());
        assert_eq!(serde_json::from_str::<ReceivePrefs>("{}").unwrap(), ReceivePrefs::default());
    }

    #[test]
    fn a_folder_that_is_gone_falls_back_to_the_usual_one() {
        let home = std::env::temp_dir().join(format!("lintel-home-{}", std::process::id()));
        let chosen = home.join("Chosen");
        assert_eq!(landing_folder(Some(&chosen), &home), chosen);
        assert_eq!(std::fs::read_dir(&chosen).unwrap().count(), 0, "no probe is left");
        std::fs::write(home.join("file"), b"x").unwrap();
        assert_eq!(landing_folder(Some(&home.join("file")), &home), home);
        assert_eq!(landing_folder(Some(Path::new("relative")), &home), home);
        assert_eq!(landing_folder(None, &home), home);
        let _ = std::fs::remove_dir_all(home);
    }
}
