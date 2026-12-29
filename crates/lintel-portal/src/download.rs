//! Explicitly offered files, addressed by random ID, never by path.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use hyper::body::{Body, Frame, SizeHint};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;

use crate::PortalError;
use crate::auth::{hex, random_secret};

const READ_SIZE: u64 = 64 * 1024;
/// A reader this slow loses the download.
const STALL: Duration = Duration::from_secs(30);

pub(crate) struct Offer {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) size: u64,
    path: PathBuf,
}

fn is_regular(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    meta.file_type().is_file() && !meta.file_type().is_symlink()
}

fn regular_file(path: &Path) -> Option<u64> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    is_regular(&meta).then_some(meta.len())
}

async fn open_regular(path: &Path) -> Option<(tokio::fs::File, u64)> {
    let mut options = tokio::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(not(windows))]
    {
        let meta = tokio::fs::symlink_metadata(path).await.ok()?;
        if !is_regular(&meta) {
            return None;
        }
    }
    let file = options.open(path).await.ok()?;
    let meta = file.metadata().await.ok()?;
    is_regular(&meta).then_some((file, meta.len()))
}

pub(crate) fn offers(paths: Vec<PathBuf>) -> Result<Vec<Offer>, PortalError> {
    paths
        .into_iter()
        .map(|path| {
            let size = regular_file(&path).ok_or(PortalError::BadOffer)?;
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(PortalError::BadOffer)?
                .to_owned();
            let id = hex(random_secret()?.expose())[..32].to_owned();
            Ok(Offer {
                id,
                name,
                size,
                path,
            })
        })
        .collect()
}

/// Response body: a buffer, or a file streamed two blocks at a time.
pub(crate) enum PortalBody {
    Full(Option<Bytes>),
    File {
        blocks: mpsc::Receiver<Bytes>,
        remaining: u64,
    },
}

impl PortalBody {
    pub(crate) fn full(data: impl Into<Bytes>) -> Self {
        Self::Full(Some(data.into()))
    }

    /// `progress` runs after each block the client accepts; `false` stops.
    pub(crate) async fn file(
        offer: &Offer,
        progress: impl Fn(Instant) -> bool + Send + 'static,
    ) -> Option<(Self, u64)> {
        let (mut file, length) = open_regular(&offer.path).await?;
        let (sender, blocks) = mpsc::channel(2);
        tokio::spawn(async move {
            let mut left = length;
            while left > 0 {
                let mut block = vec![0; left.min(READ_SIZE) as usize];
                let Ok(read @ 1..) = file.read(&mut block).await else {
                    break;
                };
                block.truncate(read);
                left -= read as u64;
                if sender.send_timeout(block.into(), STALL).await.is_err() {
                    break;
                }
                if !progress(Instant::now()) {
                    break;
                }
            }
        });
        let body = Self::File {
            blocks,
            remaining: length,
        };
        Some((body, length))
    }
}

impl Body for PortalBody {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        match self.get_mut() {
            Self::Full(data) => Poll::Ready(data.take().map(|d| Ok(Frame::data(d)))),
            Self::File { blocks, remaining } => blocks.poll_recv(cx).map(|block| match block {
                Some(block) => {
                    *remaining = remaining.saturating_sub(block.len() as u64);
                    Some(Ok(Frame::data(block)))
                }
                // A short file must not look like a complete download.
                None if *remaining > 0 => Some(Err(std::io::ErrorKind::UnexpectedEof.into())),
                None => None,
            }),
        }
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(match self {
            Self::Full(data) => data.as_ref().map_or(0, |d| d.len() as u64),
            Self::File { remaining, .. } => *remaining,
        })
    }
}
