//! First-time pairing (protocol §3, §4): `XX` plus a commit-reveal six-digit
//! code both users confirm, or `XXpsk3` from the PC's QR code. A success is
//! reported with the peer's key; the connection is then closed, and a session
//! configured with that key connects with `IK`.

mod qr;
mod sas;
pub(crate) mod wire;

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use lintel_core::connect::exchange_hello;
use lintel_core::{CoreError, Transport};
use lintel_crypto::{Channel, PairingMode};
use lintel_proto::TransportChannel;
use tokio::sync::oneshot;

use crate::context::Context;
use crate::events::Notice;

pub use qr::qr;
pub use sas::sas;

/// The process's one pairing mode, and how many pairing screens are open. One
/// for the process, so that a new session cannot reset the hourly cap.
static SCREENS: LazyLock<Mutex<(PairingMode, usize)>> = LazyLock::new(Mutex::default);

fn screens() -> MutexGuard<'static, (PairingMode, usize)> {
    SCREENS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Uses the pairing mode. The lock is never held across an await.
fn with_mode<T>(f: impl FnOnce(&mut PairingMode) -> T) -> T {
    f(&mut screens().0)
}

/// A pairing screen the user has open.
pub struct Screen(());

impl Screen {
    /// `None` while the hourly failure cap is spent.
    pub fn open() -> Option<Self> {
        let mut screens = screens();
        screens.0.open(Instant::now()).ok()?;
        screens.1 += 1;
        Some(Self(()))
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let mut screens = screens();
        screens.1 -= 1;
        if screens.1 == 0 {
            screens.0.close();
        }
    }
}

/// The attempts waiting for the user's "Match" or "No match".
#[derive(Default)]
pub struct Decisions(Mutex<HashMap<u32, oneshot::Sender<bool>>>);

impl Decisions {
    fn lock(&self) -> MutexGuard<'_, HashMap<u32, oneshot::Sender<bool>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Unknown and finished attempts are ignored.
    pub fn decide(&self, attempt: u32, matched: bool) {
        if let Some(waiting) = self.lock().remove(&attempt) {
            let _ = waiting.send(matched);
        }
    }

    fn wait(&self, attempt: u32) -> oneshot::Receiver<bool> {
        let (tx, rx) = oneshot::channel();
        self.lock().insert(attempt, tx);
        rx
    }
}

/// Exchanges `HELLO` on the newly trusted channel and reports the peer.
#[allow(clippy::too_many_arguments)]
async fn paired(
    context: &Context,
    request: u32,
    kind: TransportChannel,
    io: Box<dyn Transport>,
    channel: Channel,
    session_id: [u8; 16],
    initiator: bool,
    peer: [u8; 32],
) -> Result<(), CoreError> {
    let local = &context.local;
    let public = *local.keys.public();
    if peer == [0; 32] || peer == public {
        return Err(CoreError::Violation("invalid peer key"));
    }
    let mut link = exchange_hello(
        io, channel, kind, session_id, initiator, public, peer, &local.me,
    )
    .await?;
    let name = std::mem::take(&mut link.peer.name);
    if !initiator {
        // Closing first could lose our HELLO, and so could Kotlin stopping the
        // session on event 19; the dialer hangs up once it has the HELLO.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), link.reader.recv()).await;
    }
    context.report(Notice::Paired {
        request,
        peer,
        name,
    });
    Ok(())
}
