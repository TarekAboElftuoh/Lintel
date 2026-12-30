//! Where uploads land: a real folder, and under a name that is still free.

use std::io;
use std::path::{Path, PathBuf};

use crate::PortalError;

pub(crate) fn is_real_dir(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    meta.file_type().is_dir() && !meta.file_type().is_symlink()
}

/// Ensures `dir` is an existing non-symlink, non-reparse directory.
pub(crate) fn verify_inbox_dir(dir: &Path) -> Result<(), PortalError> {
    let meta = std::fs::symlink_metadata(dir)?;
    if !is_real_dir(&meta) {
        return Err(PortalError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "inbox must be a regular directory",
        )));
    }
    Ok(())
}

/// The `n`th name to try for `name`: `a.txt`, `a (2).txt`, `a (3).txt`.
pub(crate) fn numbered(name: &str, n: u32) -> String {
    if n < 2 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    }
}

/// Moves a finished `part` to the first free name. A hard link never replaces
/// what is there, however that got there in the meantime.
pub(crate) async fn land(part: &Path, dir: &Path, name: &str) -> io::Result<PathBuf> {
    for n in 1..1000 {
        let dest = dir.join(numbered(name, n));
        match tokio::fs::hard_link(part, &dest).await {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
            Ok(()) => {
                let _ = tokio::fs::remove_file(part).await;
                return Ok(dest);
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[test]
fn a_taken_name_gets_a_number_before_its_ending() {
    let names = ["a.txt", "a", ".env", "a.tar.gz"].map(|name| numbered(name, 2));
    assert_eq!(names, ["a (2).txt", "a (2)", ".env (2)", "a.tar (2).gz"]);
    assert_eq!(numbered("a.txt", 1), "a.txt");
}
