//! Bounded-memory chunked upload into a flat inbox. One upload at a time.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use http_body_util::BodyExt;
use hyper::body::Body;
use lintel_proto::RelPath;
use tokio::fs::{File, OpenOptions};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;

use crate::PortalError;
use crate::auth::{hex, random_secret};
use crate::headers::percent_decode;

/// Most bytes one request may carry.
pub(crate) const MAX_CHUNK: u64 = 8 * 1024 * 1024;
/// Longest a whole chunk may take, so a trickle cannot outlive the session.
pub(crate) const CHUNK_DEADLINE: Duration = Duration::from_secs(120);
/// Longest pause inside a request body.
pub(crate) const READ_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UploadError {
    BadName,
    Exists,
    Busy,
    Sequence,
    TooLarge,
    Expired,
    Failed,
}

fn is_real_dir(meta: &std::fs::Metadata) -> bool {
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

/// An unfinished file. Dropping it removes only the `.part` staging file,
/// never touching `dest`.
struct Partial {
    name: String,
    total: u64,
    written: u64,
    file: Option<File>,
    part: PathBuf,
    dest: PathBuf,
    done: bool,
}

impl Drop for Partial {
    fn drop(&mut self) {
        self.file = None;
        if !self.done {
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

#[derive(Default)]
struct State {
    bytes: u64,
    files: u32,
    current: Option<Partial>,
}

pub(crate) struct Inbox {
    dir: PathBuf,
    max_bytes: u64,
    max_files: u32,
    state: Mutex<State>,
}

async fn create_new(path: &Path) -> Result<File, UploadError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    options.open(path).await.map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => UploadError::Exists,
        _ => UploadError::Failed,
    })
}

#[cfg(windows)]
async fn mark_of_the_web(path: &Path) -> Result<(), UploadError> {
    let mut ads = path.as_os_str().to_os_string();
    ads.push(":Zone.Identifier");
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    match options.open(&ads).await {
        Ok(mut stream) => {
            stream
                .write_all(b"[ZoneTransfer]\r\nZoneId=3\r\n")
                .await
                .map_err(|_| UploadError::Failed)?;
            stream.flush().await.map_err(|_| UploadError::Failed)?;
            Ok(())
        }
        Err(e) if matches!(e.kind(), io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput) => {
            Ok(())
        }
        Err(_) => Err(UploadError::Failed),
    }
}

impl Inbox {
    pub(crate) fn new(dir: PathBuf, max_bytes: u64, max_files: u32) -> Self {
        Self {
            dir,
            max_bytes,
            max_files,
            state: Mutex::default(),
        }
    }

    /// Verifies the inbox directory and opens a random `.part` staging file.
    async fn begin(&self, name: String, total: u64) -> Result<Partial, UploadError> {
        let dir_meta = tokio::fs::symlink_metadata(&self.dir)
            .await
            .map_err(|_| UploadError::Failed)?;
        if !is_real_dir(&dir_meta) {
            return Err(UploadError::Failed);
        }
        let path = RelPath::parse(&name).map_err(|_| UploadError::BadName)?;
        if path.components().count() != 1 {
            return Err(UploadError::BadName);
        }
        let dest = self.dir.join(path.as_str());
        if tokio::fs::symlink_metadata(&dest).await.is_ok() {
            return Err(UploadError::Exists);
        }
        let tag = random_secret().map_err(|_| UploadError::Failed)?;
        let part = self
            .dir
            .join(format!(".lintel-{}.part", &hex(tag.expose())[..24]));
        let file = create_new(&part).await?;
        Ok(Partial {
            name,
            total,
            written: 0,
            file: Some(file),
            part,
            dest,
            done: false,
        })
    }

    /// Writes one chunk; `true` once the file is complete. Any failure, or a
    /// dropped connection, discards only the `.part` file.
    pub(crate) async fn chunk<B>(
        &self,
        encoded_name: &str,
        offset: u64,
        total: u64,
        mut body: B,
        keep_alive: impl Fn() -> bool,
    ) -> Result<bool, UploadError>
    where
        B: Body<Data = bytes::Bytes> + Unpin,
    {
        let name = percent_decode(encoded_name).ok_or(UploadError::BadName)?;
        let mut state = self.state.try_lock().map_err(|_| UploadError::Busy)?;
        let mut partial = if offset == 0 {
            state.current = None;
            if state.files >= self.max_files || total > self.max_bytes - state.bytes {
                return Err(UploadError::TooLarge);
            }
            self.begin(name, total).await?
        } else {
            let fits = |p: &Partial| p.name == name && p.total == total && p.written == offset;
            if !state.current.as_ref().is_some_and(fits) {
                return Err(UploadError::Sequence);
            }
            state.current.take().ok_or(UploadError::Sequence)?
        };
        let mut received = 0u64;
        loop {
            let frame = tokio::time::timeout(READ_TIMEOUT, body.frame()).await;
            let Some(frame) = frame.map_err(|_| UploadError::Failed)? else {
                break;
            };
            let Ok(data) = frame.map_err(|_| UploadError::Failed)?.into_data() else {
                continue;
            };
            let len = data.len() as u64;
            received += len;
            if received > MAX_CHUNK
                || len > partial.total - partial.written
                || len > self.max_bytes - state.bytes
            {
                return Err(UploadError::TooLarge);
            }
            let file = partial.file.as_mut().ok_or(UploadError::Failed)?;
            file.write_all(&data)
                .await
                .map_err(|_| UploadError::Failed)?;
            partial.written += len;
            // Aborted data still counts, so retries cannot churn the disk.
            state.bytes += len;
            if !keep_alive() {
                return Err(UploadError::Expired);
            }
        }
        if partial.written < partial.total {
            state.current = Some(partial);
            return Ok(false);
        }
        let mut file = partial.file.take().ok_or(UploadError::Failed)?;
        file.flush().await.map_err(|_| UploadError::Failed)?;
        file.sync_all().await.map_err(|_| UploadError::Failed)?;
        drop(file);
        #[cfg(windows)]
        mark_of_the_web(&partial.part).await?;
        tokio::fs::hard_link(&partial.part, &partial.dest)
            .await
            .map_err(|e| match e.kind() {
                io::ErrorKind::AlreadyExists => UploadError::Exists,
                _ => UploadError::Failed,
            })?;
        let _ = tokio::fs::remove_file(&partial.part).await;
        partial.done = true;
        state.files += 1;
        Ok(true)
    }
}
