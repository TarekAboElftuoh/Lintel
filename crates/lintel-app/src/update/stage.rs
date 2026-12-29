//! The files of a swap, all beside the exe: `X.new`, `X.old` and `X.bad`.
//! Only renames touch the running exe, which Windows allows; a program file
//! in use can be renamed but not written or deleted.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use lintel_update::{Artifact, Hasher, Refused};

use super::Fault;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slots {
    pub exe: PathBuf,
    pub new: PathBuf,
    pub old: PathBuf,
    pub bad: PathBuf,
}

/// A checked file that nobody can write to while this lives.
pub struct Staged {
    slots: Slots,
    _held: File,
}

impl Slots {
    pub fn of(exe: &Path) -> Self {
        let beside = |end: &str| {
            let mut name = OsString::from(exe);
            name.push(end);
            PathBuf::from(name)
        };
        Self { exe: exe.to_path_buf(), new: beside(".new"), old: beside(".old"), bad: beside(".bad") }
    }

    /// For the guard, which runs from `X.old` and is told no path at all.
    pub fn of_guard(own: &Path) -> Option<Self> {
        let old = own.extension().is_some_and(|e| e == "old");
        old.then(|| Self::of(&own.with_extension("")))
    }

    /// Puts the previous exe back, whatever is in its place.
    pub fn restore(&self) -> io::Result<()> {
        if !self.old.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }
        if self.exe.exists() {
            let _ = fs::remove_file(&self.bad);
            fs::rename(&self.exe, &self.bad)?;
        }
        fs::rename(&self.old, &self.exe)?;
        let _ = fs::remove_file(&self.bad);
        Ok(())
    }

    /// Once this version runs well. The guard may need a moment to be gone.
    pub fn clean(&self) {
        for _ in 0..40 {
            let left = [&self.new, &self.old, &self.bad].into_iter().filter(|p| p.exists());
            if left.map(fs::remove_file).filter(Result::is_err).count() == 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

/// Readers and a rename are let in, writers are not.
fn hold(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
        options.share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0);
    }
    options.open(path)
}

/// Writes `X.new` while hashing, step by step, so a download can use it.
pub struct Writer {
    slots: Slots,
    wanted: Artifact,
    file: File,
    hasher: Hasher,
}

impl Writer {
    pub fn new(slots: Slots, wanted: Artifact) -> Result<Self, Fault> {
        let _ = fs::remove_file(&slots.new);
        let file = OpenOptions::new().write(true).create_new(true).open(&slots.new).map_err(|_| Fault::Disk)?;
        Ok(Self { slots, wanted, file, hasher: Hasher::default() })
    }

    /// Never writes more than the signed size.
    pub fn write(&mut self, bytes: &[u8]) -> Result<u64, Fault> {
        self.hasher.update(bytes);
        if self.hasher.seen() > self.wanted.size {
            return Err(Refused::Damaged.into());
        }
        self.file.write_all(bytes).map_err(|_| Fault::Disk)?;
        Ok(self.hasher.seen())
    }

    pub fn finish(self) -> Result<Staged, Fault> {
        let Self { slots, wanted, file, hasher } = self;
        let kept = hasher.check(&wanted).map_err(Fault::from).and_then(|()| {
            file.sync_all().map_err(|_| Fault::Disk)?;
            drop(file);
            // Read again through the handle that keeps writers out: what was
            // checked is then exactly what will run.
            let mut held = hold(&slots.new).map_err(|_| Fault::Disk)?;
            digest(&mut held)?.check(&wanted)?;
            Ok(held)
        });
        match kept {
            Ok(held) => Ok(Staged { slots, _held: held }),
            Err(fault) => {
                let _ = fs::remove_file(&slots.new);
                Err(fault)
            }
        }
    }
}

fn digest(source: &mut impl Read) -> Result<Hasher, Fault> {
    let (mut hasher, mut buffer) = (Hasher::default(), vec![0; 1 << 16]);
    loop {
        match source.read(&mut buffer).map_err(|_| Fault::Disk)? {
            0 => return Ok(hasher),
            count => hasher.update(buffer.get(..count).unwrap_or_default()),
        }
    }
}

pub fn copy(slots: Slots, wanted: &Artifact, source: &mut impl Read) -> Result<Staged, Fault> {
    let mut writer = Writer::new(slots.clone(), wanted.clone())?;
    let mut buffer = vec![0; 1 << 16];
    let copied = loop {
        match source.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(count) => {
                if let Err(fault) = writer.write(buffer.get(..count).unwrap_or_default()) { break Err(fault) }
            }
            Err(_) => break Err(Fault::Disk),
        }
    };
    if let Err(fault) = copied {
        drop(writer);
        let _ = fs::remove_file(&slots.new);
        return Err(fault);
    }
    writer.finish()
}

impl Staged {
    /// `X` to `X.old`, then `X.new` to `X`. A half-done swap is undone.
    pub fn swap(self) -> Result<Slots, Fault> {
        let slots = self.slots;
        if slots.old.exists() {
            fs::remove_file(&slots.old).map_err(|_| Fault::Disk)?;
        }
        fs::rename(&slots.exe, &slots.old).map_err(|_| Fault::Disk)?;
        if fs::rename(&slots.new, &slots.exe).is_err() {
            let _ = fs::rename(&slots.old, &slots.exe);
            return Err(Fault::Disk);
        }
        Ok(slots)
    }
}
