//! Noise TCP accept loop: on-link only, capped pre-auth, per-source backoff.
//! A failed `accept` never ends the listener; only its adapter going away does.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use lintel_core::SecureLink;
use lintel_core::error::CoreError;
use lintel_crypto::CryptoError;
use lintel_crypto::limits::MAX_HANDSHAKES;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;

use crate::runtime::net_if::LocalInterface;
use crate::runtime::pairing::{self, LinkOrigin, PairingContext};
use crate::runtime::sas::SasPrompt;

pub(crate) type LinkSender = mpsc::UnboundedSender<(SecureLink, LinkOrigin, Option<IpAddr>)>;

/// Whether `from` may start a handshake now.
fn admitted(ctx: &PairingContext, from: SocketAddr) -> bool {
    let mut backoff = ctx.backoff.lock().unwrap_or_else(PoisonError::into_inner);
    backoff.check(&from.into(), Instant::now()).is_ok()
}

/// Our own limits, a closed pairing screen and the user's "No match" are not
/// authentication failures.
pub(crate) fn blameless(error: &CoreError) -> bool {
    matches!(
        error,
        CoreError::Crypto(CryptoError::Busy | CryptoError::PairingClosed)
            | CoreError::Violation("sas rejected")
    )
}

/// Records how a handshake from `from` went.
fn judge(ctx: &PairingContext, from: SocketAddr, failed: Option<&CoreError>) {
    let mut backoff = ctx.backoff.lock().unwrap_or_else(PoisonError::into_inner);
    match failed {
        Some(e) if blameless(e) => {}
        Some(_) => {
            backoff.record_failure(from.into(), Instant::now());
        }
        None => backoff.record_success(&from.into()),
    }
}

pub(crate) async fn serve(
    listener: TcpListener,
    iface: LocalInterface,
    ctx: Arc<PairingContext>,
    link_tx: LinkSender,
    sas_tx: mpsc::UnboundedSender<SasPrompt>,
    mut stop: oneshot::Receiver<()>,
) {
    let kind = pairing::to_transport(iface.channel);
    let mut handshakes = JoinSet::new();
    loop {
        tokio::select! {
            _ = &mut stop => break,
            accepted = lintel_core::net::accept(&listener) => match accepted {
                Ok((stream, from)) => {
                    // Dropped unanswered.
                    if !iface.on_link(from.ip())
                        || handshakes.len() >= MAX_HANDSHAKES
                        || !admitted(&ctx, from)
                    {
                        continue;
                    }
                    let (ctx, link_tx, sas_tx) = (ctx.clone(), link_tx.clone(), sas_tx.clone());
                    let local_ip = iface.ip;
                    handshakes.spawn(async move {
                        let done = pairing::accept_connection(stream, kind, ctx.clone(), sas_tx).await;
                        judge(&ctx, from, done.as_ref().err());
                        if let Ok((link, origin)) = done {
                            ctx.remember(from.ip(), link.peer_static);
                            let _ = link_tx.send((link, origin, Some(local_ip)));
                        }
                    });
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            },
            Some(_) = handshakes.join_next() => {}
        }
    }
    // Handshakes already under way finish, so a shown SAS code stays answerable.
    drop(listener);
    while handshakes.join_next().await.is_some() {}
}
