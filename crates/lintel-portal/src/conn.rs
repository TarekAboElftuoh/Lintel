//! Connection slot accounting (per-IP pre-auth caps + reserved session slots)
//! and I/O idle/write-stall timeouts.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use lintel_crypto::SourceKey;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::{Sleep, sleep};

pub(crate) const MAX_PREAUTH_TOTAL: usize = 8;
pub(crate) const MAX_PREAUTH_PER_IP: usize = 2;
pub(crate) const RESERVED_SESSION_SLOTS: usize = 4;
pub(crate) const IDLE_KEEP_ALIVE: Duration = Duration::from_secs(15);
pub(crate) const WRITE_STALL_TIMEOUT: Duration = Duration::from_secs(30);

type IpCounts = Arc<Mutex<Vec<(SourceKey, usize)>>>;

pub(crate) struct SlotPool {
    preauth: Arc<Semaphore>,
    session: Arc<Semaphore>,
    per_ip: IpCounts,
}

pub(crate) struct SlotGuard {
    _permit: OwnedSemaphorePermit,
    ip_entry: Option<(IpCounts, SourceKey)>,
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        if let Some((list, key)) = self.ip_entry.take() {
            let mut counts = list.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(pos) = counts.iter().position(|(k, _)| *k == key) {
                counts[pos].1 = counts[pos].1.saturating_sub(1);
                if counts[pos].1 == 0 {
                    counts.swap_remove(pos);
                }
            }
        }
    }
}

impl SlotPool {
    pub(crate) fn new() -> Self {
        Self {
            preauth: Arc::new(Semaphore::new(MAX_PREAUTH_TOTAL)),
            session: Arc::new(Semaphore::new(RESERVED_SESSION_SLOTS)),
            per_ip: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Acquires a connection slot without blocking the accept loop.
    /// Approved session peers use reserved slots; others share per-IP capped slots.
    pub(crate) fn try_acquire(&self, peer: SocketAddr, is_approved_ip: bool) -> Option<SlotGuard> {
        if is_approved_ip {
            let permit = Arc::clone(&self.session).try_acquire_owned().ok()?;
            return Some(SlotGuard {
                _permit: permit,
                ip_entry: None,
            });
        }
        let permit = Arc::clone(&self.preauth).try_acquire_owned().ok()?;
        let key = SourceKey::from(peer);
        let mut counts = self.per_ip.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, count)) = counts.iter_mut().find(|(k, _)| *k == key) {
            if *count >= MAX_PREAUTH_PER_IP {
                return None;
            }
            *count += 1;
        } else {
            counts.push((key, 1));
        }
        Some(SlotGuard {
            _permit: permit,
            ip_entry: Some((Arc::clone(&self.per_ip), key)),
        })
    }
}

/// Wraps a TLS stream with a read-idle timeout and a write-stall timeout.
/// Write progress resets the read timer so long downloads are not cut short.
pub(crate) struct TimedIo<S> {
    inner: S,
    read_timeout: Duration,
    write_timeout: Duration,
    read_sleep: Option<Pin<Box<Sleep>>>,
    write_sleep: Option<Pin<Box<Sleep>>>,
}

impl<S> TimedIo<S> {
    pub(crate) fn new(inner: S, read_timeout: Duration, write_timeout: Duration) -> Self {
        Self {
            inner,
            read_timeout,
            write_timeout,
            read_sleep: None,
            write_sleep: None,
        }
    }
}

fn poll_deadline(
    slot: &mut Option<Pin<Box<Sleep>>>,
    duration: Duration,
    cx: &mut Context<'_>,
) -> Poll<io::Result<()>> {
    let timer = slot.get_or_insert_with(|| Box::pin(sleep(duration)));
    match timer.as_mut().poll(cx) {
        Poll::Ready(()) => Poll::Ready(Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "connection timed out",
        ))),
        Poll::Pending => Poll::Pending,
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for TimedIo<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        match Pin::new(&mut me.inner).poll_read(cx, buf) {
            Poll::Ready(res) => {
                me.read_sleep = None;
                Poll::Ready(res)
            }
            Poll::Pending => poll_deadline(&mut me.read_sleep, me.read_timeout, cx),
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for TimedIo<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let me = self.get_mut();
        match Pin::new(&mut me.inner).poll_write(cx, buf) {
            Poll::Ready(res) => {
                me.write_sleep = None;
                if matches!(res, Ok(n) if n > 0) {
                    me.read_sleep = None;
                }
                Poll::Ready(res)
            }
            Poll::Pending => match poll_deadline(&mut me.write_sleep, me.write_timeout, cx) {
                Poll::Ready(Err(err)) => Poll::Ready(Err(err)),
                _ => Poll::Pending,
            },
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        match Pin::new(&mut me.inner).poll_flush(cx) {
            Poll::Ready(res) => {
                me.write_sleep = None;
                Poll::Ready(res)
            }
            Poll::Pending => poll_deadline(&mut me.write_sleep, me.write_timeout, cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        match Pin::new(&mut me.inner).poll_shutdown(cx) {
            Poll::Ready(res) => {
                me.write_sleep = None;
                Poll::Ready(res)
            }
            Poll::Pending => poll_deadline(&mut me.write_sleep, me.write_timeout, cx),
        }
    }
}
