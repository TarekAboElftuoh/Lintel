use std::collections::HashMap;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lintel_proto::RelPath;

/// `(O_NOFOLLOW, O_DIRECTORY)`; std exposes neither and the values differ by
/// target. Where unknown (0), the checks below still refuse links.
#[cfg(unix)]
const FLAGS: (i32, i32) = if cfg!(any(target_os = "linux", target_os = "android")) {
    if cfg!(any(target_arch = "arm", target_arch = "aarch64")) {
        (0x8000, 0x4000)
    } else if cfg!(any(
        target_arch = "x86",
        target_arch = "x86_64",
        target_arch = "riscv64"
    )) {
        (0x20000, 0x10000)
    } else {
        (0, 0)
    }
} else if cfg!(target_vendor = "apple") {
    (0x100, 0x10_0000)
} else {
    (0, 0)
};

/// Unpinned folder handles kept cached.
const MAX_HELD: usize = 256;

pub(crate) fn is_link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT: symlinks, junctions and the rest.
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

pub(super) fn refuse_link(path: &Path) -> io::Result<()> {
    if is_link(&fs::symlink_metadata(path)?) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

/// Opens a link itself, or fails, rather than what it points to.
pub(super) fn no_follow(options: &mut OpenOptions) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT.
        options.custom_flags(0x0020_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(FLAGS.0);
    }
}

fn hold(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Share read and write, not delete: the folder cannot be swapped.
        // BACKUP_SEMANTICS opens folders; OPEN_REPARSE_POINT does not follow.
        options
            .share_mode(0x1 | 0x2)
            .custom_flags(0x0200_0000 | 0x0020_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(FLAGS.0 | FLAGS.1);
    }
    let handle = options.open(path)?;
    let meta = handle.metadata()?;
    if is_link(&meta) || !meta.is_dir() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    still_there(path, &handle)?;
    Ok(handle)
}

/// Refuses a `path` that is now a link or no longer the folder `held`.
fn still_there(path: &Path, held: &File) -> io::Result<()> {
    let now = fs::symlink_metadata(path)?;
    let same = !is_link(&now) && now.is_dir();
    #[cfg(unix)]
    let same = {
        use std::os::unix::fs::MetadataExt;
        let held = held.metadata()?;
        same && held.dev() == now.dev() && held.ino() == now.ino()
    };
    #[cfg(not(unix))]
    let _ = held;
    if same {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

/// The receive folder. The user chose it, so it is trusted; nothing below is.
pub struct Inbox {
    root: PathBuf,
    held: HashMap<PathBuf, Arc<File>>,
}

/// Keeps a file's ancestor folders held for as long as it lives.
pub type Pins = Vec<Arc<File>>;

impl Inbox {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            held: HashMap::new(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path_of(&self, rel: &RelPath) -> PathBuf {
        let mut path = self.root.clone();
        path.extend(rel.components());
        path
    }

    /// Creates, checks and holds each folder. Cached ones are checked again.
    fn ensure(&mut self, parts: &[&str]) -> io::Result<Pins> {
        let mut path = self.root.clone();
        // Never made yet on a new install, or deleted since.
        if !path.is_dir() {
            fs::create_dir_all(&path)?;
        }
        let mut pins = Pins::with_capacity(parts.len());
        for part in parts {
            path.push(part);
            if let Some(handle) = self.held.get(&path) {
                still_there(&path, handle)?;
                pins.push(Arc::clone(handle));
                continue;
            }
            match fs::create_dir(&path) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
            let handle = Arc::new(hold(&path)?);
            if self.held.len() >= MAX_HELD {
                // Pinned handles belong to a live write or to this walk.
                self.held.retain(|_, h| Arc::strong_count(h) > 1);
            }
            self.held.insert(path.clone(), Arc::clone(&handle));
            pins.push(handle);
        }
        Ok(pins)
    }

    pub fn ensure_dir(&mut self, rel: &RelPath) -> io::Result<()> {
        let parts: Vec<&str> = rel.components().collect();
        self.ensure(&parts).map(drop)
    }

    pub fn ensure_parent(&mut self, rel: &RelPath) -> io::Result<Pins> {
        let parts: Vec<&str> = rel.components().collect();
        self.ensure(&parts[..parts.len().saturating_sub(1)])
    }

    /// Drops cached folder handles once a transfer ends; pins stay valid.
    pub fn release(&mut self) {
        self.held.clear();
    }
}
