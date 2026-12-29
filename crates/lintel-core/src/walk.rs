//! Lists what to send. Links are skipped, so a walk cannot leave its roots.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use lintel_proto::RelPath;
use lintel_proto::manifest::MAX_ENTRIES;

use crate::storage::is_link;

/// One entry to send.
#[derive(Clone)]
pub struct Source {
    pub rel: RelPath,
    pub origin: Origin,
    /// `(size, mtime_ms)`, or `None` for a folder.
    pub file: Option<(u64, i64)>,
}

/// Where a file's bytes come from.
#[derive(Clone)]
pub enum Origin {
    Path(PathBuf),
    File(Arc<File>),
    /// The file is finished and its handle closed.
    Released,
}

pub(crate) fn stamp(meta: &fs::Metadata) -> (u64, i64) {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    (meta.len(), mtime)
}

/// Walks each root; its own name is the first path component.
pub fn walk(roots: &[PathBuf]) -> io::Result<Vec<Source>> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, String)> = Vec::new();
    for root in roots.iter().rev() {
        stack.push((root.clone(), name_of(root)?));
    }
    while let Some((path, rel)) = stack.pop() {
        let meta = fs::symlink_metadata(&path)?;
        // Junctions are reparse points that `is_symlink` does not report.
        if is_link(&meta) {
            continue;
        }
        let rel = RelPath::parse(&rel).map_err(|e| io::Error::other(e.to_string()))?;
        if out.len() >= MAX_ENTRIES {
            return Err(io::Error::other("too many entries"));
        }
        if meta.is_dir() {
            let mut children = fs::read_dir(&path)?.collect::<io::Result<Vec<_>>>()?;
            children.sort_by_key(|c| std::cmp::Reverse(c.file_name()));
            for child in children {
                let name = name_of(&child.path())?;
                stack.push((child.path(), format!("{}/{name}", rel.as_str())));
            }
            out.push(Source {
                rel,
                origin: Origin::Path(path),
                file: None,
            });
        } else if meta.is_file() {
            let file = Some(stamp(&meta));
            let origin = Origin::Path(path);
            out.push(Source { rel, origin, file });
        }
    }
    Ok(out)
}

fn name_of(path: &Path) -> io::Result<String> {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("unsupported file name"))
}
