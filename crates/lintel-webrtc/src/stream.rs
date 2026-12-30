//! `AsyncRead + AsyncWrite` adapter implementing `lintel_core::transport::Transport`.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf};

/// Duplex buffer size (256 KiB) bridging the `str0m` UDP task and `lintel-core`.
pub const STREAM_BUF_BYTES: usize = 256 * 1024;

/// Reliable, ordered byte stream over a `str0m` `"lintel-v2"` WebRTC DataChannel.
/// Automatically satisfies `lintel_core::transport::Transport`.
pub struct WebRtcStream {
    inner: DuplexStream,
}

impl WebRtcStream {
    pub(crate) fn pair() -> (Self, DuplexStream) {
        let (app_end, driver_end) = tokio::io::duplex(STREAM_BUF_BYTES);
        (Self { inner: app_end }, driver_end)
    }
}

impl AsyncRead for WebRtcStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for WebRtcStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
