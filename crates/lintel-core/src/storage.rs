//! Bounded-memory file I/O. Every folder below the inbox is opened and checked
//! so a symlink or junction cannot redirect a write.
//!
//! On Windows the folder handles are held without delete sharing, so a checked
//! folder cannot be swapped. Elsewhere the check is not race-free.

mod dirs;
mod part;
mod sink;
mod write;
#[cfg(test)]
mod tests;

use std::io::{self, Read, Seek, SeekFrom};

pub(crate) use dirs::is_link;
pub use dirs::{Inbox, Pins};
pub use part::PartFile;
pub use sink::FileSink;

/// What to do when the destination exists (the `ACCEPT` byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Conflict {
    KeepBoth = 1,
    Skip = 2,
    Replace = 3,
}

impl Conflict {
    pub fn from_wire(v: u8) -> Option<Self> {
        [Self::KeepBoth, Self::Skip, Self::Replace]
            .into_iter()
            .find(|c| *c as u8 == v)
    }
}

pub fn read_at(mut file: impl Read + Seek, offset: u64, len: usize) -> io::Result<Vec<u8>> {
    let mut out = vec![0; len];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut out)?;
    Ok(out)
}
