//! Receive targets the caller provides, such as Android `content://` documents.

use std::fs::File;
use std::io;

use lintel_proto::RelPath;

/// Where an accepted transfer's files go instead of the inbox. Paths are
/// validated, but no file system rule of the inbox applies: no conflict
/// handling, lease or rename.
///
/// It is called on the engine's thread, so it must return quickly and must not
/// wait for the engine.
pub trait FileSink: Send + Sync {
    /// The target of file `index`, open for reading and writing, seekable and
    /// not truncated (Android mode `"rw"`; a pipe will not do). The engine may
    /// release the handle and ask again, and must get the same document. An
    /// error skips the file; `AlreadyExists` reports it as existing.
    fn open(&self, index: u32, path: &RelPath) -> io::Result<File>;

    /// A folder entry.
    fn folder(&self, _path: &RelPath) -> io::Result<()> {
        Ok(())
    }

    /// File `index` was opened and will not be completed: delete the partial
    /// document here. A flush already running may still hold a handle for a
    /// moment.
    fn discard(&self, _index: u32, _path: &RelPath) {}
}
