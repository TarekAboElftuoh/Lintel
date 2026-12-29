//! What the in-app browser knows: places to start from, folder listings, and
//! one selection of files and folders kept while moving between folders.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub folder: bool,
    pub bytes: u64,
}

/// A quick start. `key` is its string key; drives share one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub key: &'static str,
    pub path: PathBuf,
}

/// Hidden and system entries, and reparse points, which the engine skips.
#[cfg(windows)]
fn unlisted(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & (0x2 | 0x4 | 0x400) != 0
}

#[cfg(not(windows))]
fn unlisted(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

/// Sorts "report 2" before "report 10", in any letter case.
fn natural(name: &str) -> Vec<(u64, String)> {
    let mut parts = vec![(0u64, String::new())];
    let mut digits = false;
    for c in name.chars().flat_map(char::to_lowercase) {
        let digit = c.to_digit(10).map(u64::from);
        if digit.is_some() && !digits { parts.push((0, String::new())); }
        digits = digit.is_some();
        if let Some((number, text)) = parts.last_mut() {
            match digit {
                Some(d) => *number = number.saturating_mul(10).saturating_add(d),
                None => text.push(c),
            }
        }
    }
    parts
}

/// Folders first, then by name. Reads only the listing, never a file.
pub fn list(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut out: Vec<(Vec<(u64, String)>, Entry)> = fs::read_dir(dir)?
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(|m| !unlisted(m))?;
            if !meta.is_dir() && !meta.is_file() {
                return None;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let bytes = if meta.is_file() { meta.len() } else { 0 };
            Some((natural(&name), Entry { path: e.path(), name, folder: meta.is_dir(), bytes }))
        })
        .collect();
    out.sort_by(|(a, x), (b, y)| y.folder.cmp(&x.folder).then_with(|| a.cmp(b)));
    Ok(out.into_iter().map(|(_, entry)| entry).collect())
}

/// The picked paths. None of them lies inside another one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection(Vec<PathBuf>);

impl Selection {
    pub fn paths(&self) -> &[PathBuf] {
        &self.0
    }

    /// Picked itself, or inside a picked folder.
    pub fn holds(&self, path: &Path) -> bool {
        self.0.iter().any(|p| path.starts_with(p))
    }

    /// Something inside `folder` is picked, but not all of it.
    pub fn partly(&self, folder: &Path) -> bool {
        !self.holds(folder) && self.0.iter().any(|p| p.starts_with(folder))
    }

    pub fn add(&mut self, path: PathBuf) {
        if !self.holds(&path) {
            self.0.retain(|p| !p.starts_with(&path));
            self.0.push(path);
        }
    }

    pub fn toggle(&mut self, path: &Path) {
        if self.holds(path) {
            self.remove(path);
        } else {
            self.add(path.to_path_buf());
        }
    }

    /// Takes `path` out. Inside a picked folder, everything else there stays.
    fn remove(&mut self, path: &Path) {
        let Some(at) = self.0.iter().position(|p| path.starts_with(p)) else { return };
        let mut dir = self.0.remove(at);
        while dir != path {
            let mut next = None;
            for entry in list(&dir).unwrap_or_default() {
                if path.starts_with(&entry.path) {
                    next = Some(entry.path);
                } else {
                    self.0.push(entry.path);
                }
            }
            let Some(inner) = next else { return };
            dir = inner;
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// The user's own folders, wherever they were moved to, then the drives.
#[cfg(windows)]
pub fn places() -> Vec<Place> {
    use windows::Win32::Storage::FileSystem::GetLogicalDrives;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures,
        FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    };

    let known = [
        ("browse.desktop", FOLDERID_Desktop),
        ("browse.downloads", FOLDERID_Downloads),
        ("browse.documents", FOLDERID_Documents),
        ("browse.pictures", FOLDERID_Pictures),
        ("browse.videos", FOLDERID_Videos),
    ];
    let mut out: Vec<Place> = known
        .into_iter()
        .filter_map(|(key, id)| {
            // SAFETY: the returned string is copied, then freed exactly once.
            let path = unsafe {
                let raw = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
                let text = raw.to_string();
                CoTaskMemFree(Some(raw.0.cast()));
                PathBuf::from(text.ok()?)
            };
            Some(Place { key, path })
        })
        .collect();
    // SAFETY: no arguments, no pointers.
    let mask = unsafe { GetLogicalDrives() };
    out.extend((0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| Place {
        key: "browse.drive",
        path: PathBuf::from(format!("{}:\\", char::from(b'A' + i))),
    }));
    out
}

#[cfg(not(windows))]
pub fn places() -> Vec<Place> {
    vec![Place { key: "browse.drive", path: PathBuf::from("/") }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lintel-browse-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Zoo/inner")).unwrap();
        fs::create_dir_all(dir.join("alpha")).unwrap();
        for (name, body) in [("b.txt", "bb"), ("A.txt", "a"), ("Zoo/z1", "1"), ("Zoo/inner/z2", "2")] {
            fs::write(dir.join(name), body).unwrap();
        }
        dir
    }

    #[test]
    fn folders_come_first_and_sizes_are_read() {
        let dir = fixture("list");
        let listed = list(&dir).unwrap();
        let names: Vec<_> = listed.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["alpha", "Zoo", "A.txt", "b.txt"]);
        assert_eq!((listed[0].folder, listed[3].bytes), (true, 2));
        assert!(list(&dir.join("missing")).is_err());
        assert_eq!(crate::drop::data::tree_size(&dir), 5);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn numbers_sort_by_value() {
        let mut names = ["report 10", "Report 2", "report", "a9b2", "a9b10", "10", "9"];
        names.sort_by_key(|n| natural(n));
        assert_eq!(names, ["9", "10", "a9b2", "a9b10", "report", "Report 2", "report 10"]);
    }

    #[test]
    fn files_and_folders_mix_and_a_folder_takes_in_its_contents() {
        let mut picked = Selection::default();
        let zoo = Path::new("d").join("Zoo");
        picked.toggle(&zoo.join("z1"));
        picked.toggle(Path::new("d/b.txt"));
        assert!(picked.partly(&zoo) && !picked.holds(&zoo));
        // Never sent twice: the folder replaces the file picked inside it.
        picked.toggle(&zoo);
        assert_eq!(picked.paths(), [PathBuf::from("d/b.txt"), zoo.clone()]);
        assert!(picked.holds(&zoo.join("inner")) && !picked.partly(&zoo));
        // `Zoo2` only shares a prefix of the name.
        assert!(!picked.holds(Path::new("d/Zoo2")));
    }

    #[test]
    fn one_entry_can_leave_a_picked_folder() {
        let dir = fixture("leave");
        let mut picked = Selection::default();
        picked.add(dir.clone());
        picked.toggle(&dir.join("Zoo").join("z1"));
        assert!(!picked.holds(&dir.join("Zoo/z1")) && !picked.holds(&dir));
        for kept in ["alpha", "A.txt", "b.txt", "Zoo/inner/z2"] {
            assert!(picked.holds(&dir.join(kept)), "{kept}");
        }
        let _ = fs::remove_dir_all(dir);
    }
}
