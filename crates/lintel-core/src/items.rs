//! What a transfer is made from: paths, or files the caller already opened.

use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use lintel_proto::RelPath;
use lintel_proto::manifest::MAX_ENTRIES;

use crate::walk::{Origin, Source, stamp, walk};

/// One thing to send.
pub enum SendItem {
    /// A file or folder, listed by walking it.
    Path(PathBuf),
    /// An open file, such as one behind an Android `content://` descriptor. It
    /// must be a seekable regular file of exactly `size` bytes. The engine owns
    /// it and closes it once the peer is done with the file.
    File {
        path: RelPath,
        file: File,
        size: u64,
    },
}

pub(crate) fn collect(items: Vec<SendItem>) -> io::Result<Vec<Source>> {
    let mut out = Vec::new();
    for item in items {
        match item {
            SendItem::Path(root) => out.extend(walk(&[root])?),
            SendItem::File { path, file, size } => {
                let meta = file.metadata()?;
                if !meta.is_file() || meta.len() != size {
                    let why = "not a regular file of the declared size";
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
                }
                out.push(Source {
                    rel: path,
                    origin: Origin::File(Arc::new(file)),
                    file: Some(stamp(&meta)),
                });
            }
        }
        if out.len() > MAX_ENTRIES {
            return Err(io::Error::other("too many entries"));
        }
    }
    Ok(out)
}
