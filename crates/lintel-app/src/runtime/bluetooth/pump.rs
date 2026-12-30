//! Joins a blocking stream socket to an async byte stream. Tokio cannot poll
//! `AF_BTH`, so each link has one receiving and one sending thread.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::sync::{Arc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use socket2::Socket;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::runtime::Handle;
use tokio::sync::oneshot;

use super::ffi::wait_readable;

/// Eight records: Windows fills the radio's packets better from large writes
/// (measured on RFCOMM: 142 kB/s in 8 KiB, 167-175 in 32 to 64 KiB).
const CHUNK: usize = 64 * 1024;
const PIPE: usize = 64 * 1024;
/// How soon the receiving thread notices that the link was closed.
const POLL: Duration = Duration::from_secs(1);
/// A peer that takes nothing for this long is gone.
const SEND_TIMEOUT: Duration = Duration::from_secs(30);

/// Returns the engine's end of the link, and a handle that stays upgradable
/// while the socket is open. Dropping the stream closes the socket.
pub(crate) fn bridge(socket: Socket) -> io::Result<(DuplexStream, Weak<Socket>)> {
    socket.set_nonblocking(false)?;
    // Best effort: not every provider has the option.
    let _ = socket.set_write_timeout(Some(SEND_TIMEOUT));
    let socket = Arc::new(socket);
    let alive = Arc::downgrade(&socket);
    let (engine, ours) = tokio::io::duplex(PIPE);
    let (mut from_engine, mut to_engine) = tokio::io::split(ours);
    let closing = Arc::new(AtomicBool::new(false));
    let runtime = Handle::current();

    let (rx_socket, rx_closing, rx_runtime) = (socket.clone(), closing.clone(), runtime.clone());
    std::thread::Builder::new().name("lintel-bt-rx".into()).spawn(move || {
        let mut buf = vec![0u8; CHUNK];
        while !rx_closing.load(Ordering::Acquire) {
            match wait_readable(&rx_socket, POLL) {
                Ok(false) => continue,
                Ok(true) => {}
                Err(_) => break,
            }
            let n = match (&*rx_socket).read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            if rx_runtime.block_on(to_engine.write_all(&buf[..n])).is_err() {
                break;
            }
        }
        let _ = rx_socket.shutdown(Shutdown::Both);
        // With split halves, only an explicit shutdown reads as end of stream.
        let _ = rx_runtime.block_on(to_engine.shutdown());
    })?;

    let (stop_rx, rx_stopped) = (socket.clone(), closing.clone());
    let sender = std::thread::Builder::new().name("lintel-bt-tx".into()).spawn(move || {
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = match runtime.block_on(from_engine.read(&mut buf)) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            if (&*socket).write_all(&buf[..n]).is_err() {
                break;
            }
        }
        closing.store(true, Ordering::Release);
        let _ = socket.shutdown(Shutdown::Both);
    });
    if let Err(e) = sender {
        // The receiving thread is already running and must be told to stop.
        rx_stopped.store(true, Ordering::Release);
        let _ = stop_rx.shutdown(Shutdown::Both);
        return Err(e);
    }

    Ok((engine, alive))
}

/// Runs blocking `work` on a thread that runtime shutdown does not wait for.
pub(crate) async fn off_runtime<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = oneshot::channel();
    std::thread::Builder::new()
        .name("lintel-bt-call".into())
        .spawn(move || {
            let _ = tx.send(work());
        })
        .ok()?;
    rx.await.ok()
}
