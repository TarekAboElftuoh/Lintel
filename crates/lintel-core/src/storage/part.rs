//! One file being received: a part file in the inbox, renamed once verified,
//! or a handle the caller provides.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lintel_proto::RelPath;

use super::write::write_at;
use super::{Conflict, FileSink, Inbox, Pins, dirs, read_at};

/// Smallest file whose full length is reserved before its first byte.
const RESERVE_FROM: u64 = 8 << 20;

enum Target {
    /// Written beside the destination, then renamed.
    Part(PathBuf),
    /// Written straight into the caller's file; nothing is renamed.
    Sink(Arc<dyn FileSink>, u32),
}

/// A file being received. The handle opens lazily and may be released, so
/// many files do not hold many handles.
pub struct PartFile {
    rel: RelPath,
    target: Target,
    handle: Option<File>,
    /// Ancestor folders, held while `handle` is open.
    pins: Pins,
    created: bool,
    /// The announced length, reserved when the part file is made.
    size: u64,
}

impl PartFile {
    pub fn new(inbox: &Inbox, rel: RelPath, transfer: u32, index: u32) -> Self {
        // Named apart from the file: a long name plus a suffix could not exist.
        let part = inbox
            .path_of(&rel)
            .with_file_name(format!("~{transfer:08x}-{index}.lintel-part"));
        Self::with(rel, Target::Part(part))
    }

    /// File `index` of a transfer, written into what `sink` opens.
    pub fn in_sink(sink: Arc<dyn FileSink>, rel: RelPath, index: u32) -> Self {
        Self::with(rel, Target::Sink(sink, index))
    }

    fn with(rel: RelPath, target: Target) -> Self {
        Self {
            rel,
            target,
            handle: None,
            pins: Pins::new(),
            created: false,
            size: 0,
        }
    }

    /// Reserves `size` bytes when the part file is made: less fragmentation,
    /// and a full disk is found at once. A caller's file is left alone.
    pub fn expect(&mut self, size: u64) {
        self.size = size;
    }

    fn open(&mut self, inbox: &mut Inbox) -> io::Result<&mut File> {
        if self.handle.is_none() {
            let file = match &self.target {
                Target::Part(part) => {
                    self.pins = inbox.ensure_parent(&self.rel)?;
                    let file = open_part(part, self.created)?;
                    if !self.created && self.size >= RESERVE_FROM
                        && let Err(e) = file.set_len(self.size)
                    {
                        drop(file);
                        let _ = fs::remove_file(part);
                        return Err(e);
                    }
                    file
                }
                Target::Sink(sink, index) => sink.open(*index, &self.rel)?,
            };
            self.handle = Some(file);
            self.created = true;
        }
        self.handle
            .as_mut()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    pub fn write_at(&mut self, inbox: &mut Inbox, offset: u64, data: &[u8]) -> io::Result<()> {
        let file = self.open(inbox)?;
        write_at(file, offset, data)
    }

    pub fn read_at(&mut self, inbox: &mut Inbox, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        read_at(self.open(inbox)?, offset, len)
    }

    /// Releases the handle; the next access reopens it.
    pub fn close(&mut self) {
        self.handle = None;
        self.pins.clear();
    }

    pub fn discard(&mut self) {
        self.handle = None;
        if self.created {
            match &self.target {
                Target::Part(part) => {
                    let _ = fs::remove_file(part);
                }
                Target::Sink(sink, index) => sink.discard(*index, &self.rel),
            }
            self.created = false;
        }
        self.pins.clear();
    }

    /// Hands out the handle so that it can be flushed to disk elsewhere. A
    /// caller's file is first cut to `size`, dropping any older, longer tail.
    pub fn take_for_sync(&mut self, inbox: &mut Inbox, size: u64) -> io::Result<File> {
        let cut = matches!(self.target, Target::Sink(..));
        let file = self.open(inbox)?;
        if cut {
            file.set_len(size)?;
        }
        self.handle
            .take()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    /// Moves the verified, flushed file into place. `false` means it was
    /// skipped. It never sleeps: the caller retries an error later.
    pub fn commit(&mut self, inbox: &mut Inbox, conflict: Conflict) -> io::Result<bool> {
        self.handle = None;
        let part = match &self.target {
            Target::Part(part) => part,
            Target::Sink(..) => return Ok(true),
        };
        // The handle may be older than a swap of one of its folders.
        self.pins = inbox.ensure_parent(&self.rel)?;
        let dest = inbox.path_of(&self.rel);
        let dest = match conflict {
            Conflict::Replace => dest,
            Conflict::Skip => match reserve(&dest) {
                Ok(()) => dest,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    self.discard();
                    return Ok(false);
                }
                Err(e) => return Err(e),
            },
            Conflict::KeepBoth => reserve_unique(&dest)?,
        };
        let moved = fs::rename(part, &dest);
        if moved.is_err() && conflict != Conflict::Replace {
            // Our empty placeholder must not pass for the file.
            let _ = fs::remove_file(&dest);
        }
        if moved.is_ok() {
            self.pins.clear();
        }
        moved.map(|()| true)
    }
}

/// Creates the part file, or reopens it without following a link put there.
fn open_part(part: &Path, created: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    if !created {
        // Removing a link removes the link itself, never its target.
        match fs::remove_file(part) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        return options.create_new(true).open(part);
    }
    dirs::refuse_link(part)?;
    dirs::no_follow(&mut options);
    let file = options.open(part)?;
    if dirs::is_link(&file.metadata()?) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(file)
}

/// Claims a name so that a rename cannot silently overwrite someone's file.
fn reserve(path: &Path) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(drop)
}

fn reserve_unique(dest: &Path) -> io::Result<PathBuf> {
    let stem = dest
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let ext = dest
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()));
    let mut candidate = dest.to_owned();
    for n in 2..10_000u32 {
        match reserve(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let name = format!("{stem} ({n}){}", ext.as_deref().unwrap_or(""));
                candidate = dest.with_file_name(name);
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
