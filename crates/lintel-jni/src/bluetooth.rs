//! RFCOMM sockets live in Kotlin. Each link is an in-memory pipe: Kotlin pumps
//! one end, the handshake and then the engine own the other. A link whose pipe
//! is dead gives its number back by itself.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::watch;
use zeroize::Zeroizing;

use crate::session::{self, Session};

/// Bytes buffered each way, and the most one call moves.
pub const CAPACITY: usize = 64 * 1024;
const MAX_LINKS: usize = 4;
/// How long a call waits for room before returning 0.
const IDLE: Duration = Duration::from_millis(50);
/// How long a call waits for bytes to send. Closing the link ends it at once.
const REST: Duration = Duration::from_secs(10);

pub struct Pipe {
    write: tokio::sync::Mutex<WriteHalf<DuplexStream>>,
    read: tokio::sync::Mutex<ReadHalf<DuplexStream>>,
    closed: watch::Sender<bool>,
}

#[derive(Default)]
pub struct Pipes(Mutex<HashMap<u32, Arc<Pipe>>>);

/// What the handshake task holds to drop its own link. Weak, so that closing
/// the link still ends the stream.
pub struct PipeRef {
    pipes: Arc<Pipes>,
    link: u32,
    pipe: Weak<Pipe>,
}

impl PipeRef {
    pub fn evict(&self) {
        if let Some(pipe) = self.pipe.upgrade() {
            self.pipes.evict(self.link, &pipe);
        }
    }
}

impl Pipes {
    fn lock(&self) -> MutexGuard<'_, HashMap<u32, Arc<Pipe>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` if stopped, the link number is in use or there are too many.
    /// `stopped` is asked under the lock that `clear` takes.
    pub fn open(
        self: &Arc<Self>,
        link: u32,
        stopped: impl FnOnce() -> bool,
    ) -> Option<(DuplexStream, PipeRef)> {
        let mut pipes = self.lock();
        if stopped() || pipes.len() >= MAX_LINKS || pipes.contains_key(&link) {
            return None;
        }
        let (kotlin, engine) = tokio::io::duplex(CAPACITY);
        let (read, write) = tokio::io::split(kotlin);
        let pipe = Arc::new(Pipe {
            write: tokio::sync::Mutex::new(write),
            read: tokio::sync::Mutex::new(read),
            closed: watch::Sender::new(false),
        });
        let handle = PipeRef {
            pipes: Arc::clone(self),
            link,
            pipe: Arc::downgrade(&pipe),
        };
        pipes.insert(link, pipe);
        Some((engine, handle))
    }

    pub fn close(&self, link: u32) -> bool {
        // A call waiting for bytes holds the pipe, so it is told to let go.
        let gone = self.lock().remove(&link);
        gone.inspect(|pipe| {
            pipe.closed.send_replace(true);
        })
        .is_some()
    }

    pub fn clear(&self) {
        self.lock().clear();
    }

    fn get(&self, link: u32) -> Option<Arc<Pipe>> {
        self.lock().get(&link).cloned()
    }

    /// Removes `link` only while it is still this pipe.
    fn evict(&self, link: u32, pipe: &Arc<Pipe>) {
        let mut pipes = self.lock();
        if pipes.get(&link).is_some_and(|p| Arc::ptr_eq(p, pipe)) {
            pipes.remove(&link);
        }
    }
}

enum Pumped {
    /// Moved this many bytes; 0 after `IDLE`.
    Moved(usize),
    /// The other end is gone.
    Dead,
    Stopped,
}

impl Session {
    fn pump(&self, wait: Duration, io: impl Future<Output = std::io::Result<usize>>) -> Pumped {
        let mut cancelled = self.cancel.subscribe();
        self.runtime.block_on(async {
            tokio::select! {
                biased;
                _ = cancelled.wait_for(|&stopped| stopped) => Pumped::Stopped,
                done = tokio::time::timeout(wait, io) => match done {
                    Ok(Ok(n)) if n > 0 => Pumped::Moved(n),
                    Ok(_) => Pumped::Dead,
                    Err(_) => Pumped::Moved(0),
                },
            }
        })
    }

    fn moved(&self, link: u32, pipe: &Arc<Pipe>, pumped: Pumped) -> Option<usize> {
        match pumped {
            Pumped::Moved(n) => Some(n),
            Pumped::Dead => {
                self.pipes.evict(link, pipe);
                None
            }
            Pumped::Stopped => None,
        }
    }
}

/// Takes what fits of `data`: the count may be short or 0, so the caller offers
/// the rest again. `None` if the session or link is gone, and then `data` is
/// never asked for.
pub fn received(id: u64, link: u32, data: impl FnOnce() -> Zeroizing<Vec<u8>>) -> Option<usize> {
    let session = session::get(id)?;
    let pipe = session.pipes.get(link)?;
    let data = data();
    if data.is_empty() {
        return Some(0);
    }
    let pumped = session.pump(IDLE, async { pipe.write.lock().await.write(&data).await });
    session.moved(link, &pipe, pumped)
}

/// Up to `max` bytes to write to the socket; empty if there are none yet.
pub fn to_send(id: u64, link: u32, max: usize) -> Option<Zeroizing<Vec<u8>>> {
    let session = session::get(id)?;
    let pipe = session.pipes.get(link)?;
    let mut out = Zeroizing::new(vec![0; max.min(CAPACITY)]);
    if out.is_empty() {
        return Some(out);
    }
    let mut closed = pipe.closed.subscribe();
    let pumped = session.pump(REST, async {
        tokio::select! {
            _ = closed.wait_for(|&gone| gone) => Ok(0),
            done = async { pipe.read.lock().await.read(&mut out).await } => done,
        }
    });
    let count = session.moved(link, &pipe, pumped)?;
    out.truncate(count);
    Some(out)
}
