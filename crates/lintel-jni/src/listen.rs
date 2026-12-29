//! Incoming TCP connections. A source that keeps failing to authenticate waits
//! before it is served again (protocol §7).

use std::net::SocketAddr;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lintel_core::{CoreError, net};
use lintel_crypto::limits::MAX_HANDSHAKES;
use lintel_crypto::{Backoff, CryptoError, SourceKey};
use lintel_proto::TransportChannel;
use tokio::task::JoinSet;

use crate::context::{Context, Done};
use crate::events::Notice;

static BACKOFF: LazyLock<Mutex<Backoff<SourceKey>>> = LazyLock::new(Mutex::default);

fn backoff() -> MutexGuard<'static, Backoff<SourceKey>> {
    BACKOFF.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `from` may start a handshake now.
pub fn admitted(from: SocketAddr, now: Instant) -> bool {
    backoff().check(&from.into(), now).is_ok()
}

/// Records how a handshake from `from` went.
pub fn judge(from: SocketAddr, done: &Result<Done, CoreError>, now: Instant) {
    match done {
        // Our own limit or closed screen, or the users' "no": neither a failure
        // to authenticate nor a success.
        Err(CoreError::Crypto(CryptoError::Busy | CryptoError::PairingClosed))
        | Ok(Done::Unpaired) => {}
        Err(_) => {
            backoff().record_failure(from.into(), now);
        }
        Ok(_) => backoff().record_success(&from.into()),
    }
}

impl Context {
    pub async fn listen(self, request: u32, kind: TransportChannel, addr: SocketAddr) {
        let bound = net::listen(addr).and_then(|l| Ok((l.local_addr()?.port(), l)));
        let Ok((port, listener)) = bound else {
            return self.report(Notice::RequestFailed(request));
        };
        self.report(Notice::Listening(request, port));
        let mut handshakes = JoinSet::new();
        loop {
            tokio::select! {
                accepted = net::accept(&listener) => match accepted {
                    Ok((stream, from)) => {
                        // Dropped unanswered.
                        if handshakes.len() >= MAX_HANDSHAKES || !admitted(from, Instant::now()) {
                            continue;
                        }
                        let this = self.clone();
                        handshakes.spawn(async move {
                            let done = this.handshake(request, kind, Box::new(stream), false).await;
                            judge(from, &done, Instant::now());
                            // A stranger's failure and a lost glare are not news.
                            if let Ok(Done::Link(link)) = done {
                                this.bond(request, *link, Some(from.ip())).await;
                            }
                        });
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
                },
                Some(_) = handshakes.join_next() => {}
            }
        }
    }
}
