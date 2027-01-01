//! `XX` + Vaudenay commit-reveal SAS pairing (protocol §4).
//! Never exposes peer name before mutual Match confirmation.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use lintel_core::connect::{exchange_hello, with_deadline};
use lintel_core::error::CoreError;
use lintel_core::transport::{PRE_HELLO_MAX, SecureLink, Transport, read_record, write_record};
use lintel_crypto::handshake::{SAS_TTL, XxInitiator, XxResponder};
use lintel_crypto::sas::{SasInitiator, SasPending, SasResponder};
use lintel_crypto::{CryptoError, Secret};
use lintel_proto::{Pattern, Preface, Suite, TransportChannel};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

use crate::port::Channel;
use crate::runtime::pairing::{PairingContext, from_transport, make_prologue, read_msg, write_msg};

pub enum SasPrompt {
    Show {
        attempt_id: u64,
        code: String,
        channel: Channel,
        guest: bool,
        deadline: Instant,
        /// One answer; dropping it afterwards cancels the attempt.
        answer_tx: mpsc::Sender<bool>,
    },
    /// The attempt is over without a link: refused, timed out or broken.
    Ended {
        attempt_id: u64,
    },
    /// Our dial failed, possibly before any code existed.
    Unreachable {
        dial: u64,
    },
}

static NEXT_ATTEMPT: AtomicU64 = AtomicU64::new(1);

/// Answers an incoming `XX` + SAS pairing attempt.
pub async fn accept_sas(
    mut io: Box<dyn Transport>,
    preface: Preface,
    kind: TransportChannel,
    ctx: &PairingContext,
    sas_tx: mpsc::UnboundedSender<SasPrompt>,
) -> Result<(SecureLink, u64), CoreError> {
    let _turn = ctx.sas_gate.try_acquire().map_err(|_| CryptoError::Busy)?;
    let slot = ctx.slots.acquire()?;
    let prologue = make_prologue(preface, kind)?;
    let pending = with_deadline(async {
        let m1 = read_msg(&mut io).await?;
        let (resp, m2) = {
            let mut mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
            XxResponder::start(prologue, &ctx.keys, &m1, slot, &mut mode, Instant::now())?
        };
        write_msg(&mut io, &m2).await?;
        let m3 = read_msg(&mut io).await?;
        let xx = {
            let mut mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
            resp.finish(&m3, &mut mode, Instant::now())?
        };
        let commit = read_record(&mut io, PRE_HELLO_MAX).await?;
        let (sas, r_r) = {
            let mut mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
            SasResponder::start(xx, &commit, &mut mode, Instant::now())?
        };
        write_record(&mut io, &r_r).await?;
        let reveal = read_record(&mut io, PRE_HELLO_MAX).await?;
        let mut mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
        Ok(sas.verify(&reveal, &mut mode, Instant::now())?)
    })
    .await?;

    finish_sas(io, kind, preface.session_id, false, pending, ctx, sas_tx).await
}

/// Pairs over the stream that `connect` opens, using `XX` + Vaudenay
/// commit-reveal SAS.
pub async fn dial_sas<S: Transport>(
    connect: impl Future<Output = Result<S, CoreError>>,
    kind: TransportChannel,
    ctx: Arc<PairingContext>,
    sas_tx: mpsc::UnboundedSender<SasPrompt>,
) -> Result<(SecureLink, u64), CoreError> {
    let _turn = ctx.sas_gate.try_acquire().map_err(|_| CryptoError::Busy)?;
    let mut io: Box<dyn Transport> = Box::new(with_deadline(connect).await?);
    let session_id = *Secret::<16>::random()?.expose();
    let preface = Preface {
        pattern: Pattern::Xx,
        offered_suites: Suite::ALL_MASK,
        suite: Suite::ChaChaPoly,
        channel_type: kind.id(),
        session_id,
    };
    let prologue = make_prologue(preface, kind)?;
    let pending = with_deadline(async {
        io.write_all(&preface.encode()).await?;
        let (init, m1) = {
            let mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
            XxInitiator::start(prologue, &ctx.keys, &mode, Instant::now())?
        };
        write_msg(&mut io, &m1).await?;
        let m2 = read_msg(&mut io).await?;
        let (xx, m3) = {
            let mut mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
            init.read(&m2, &mut mode, Instant::now())?
        };
        write_msg(&mut io, &m3).await?;
        let (sas, commit) = {
            let mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
            SasInitiator::start(xx, &mode, Instant::now())?
        };
        write_record(&mut io, &commit).await?;
        let r_r = read_record(&mut io, PRE_HELLO_MAX).await?;
        let (pending, reveal) = {
            let mut mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
            sas.reveal(&r_r, &mut mode, Instant::now())?
        };
        write_record(&mut io, &reveal).await?;
        Ok(pending)
    })
    .await?;

    finish_sas(io, kind, session_id, true, pending, &ctx, sas_tx).await
}

async fn finish_sas(
    io: Box<dyn Transport>,
    kind: TransportChannel,
    session_id: [u8; 16],
    initiator: bool,
    pending: SasPending,
    ctx: &PairingContext,
    sas_tx: mpsc::UnboundedSender<SasPrompt>,
) -> Result<(SecureLink, u64), CoreError> {
    let attempt_id = NEXT_ATTEMPT.fetch_add(1, Ordering::Relaxed);
    let deadline = Instant::now() + SAS_TTL;
    let (answer_tx, mut answer_rx) = mpsc::channel(1);
    let _ = sas_tx.send(SasPrompt::Show {
        attempt_id,
        code: pending.code().to_string(),
        channel: from_transport(kind),
        guest: kind == TransportChannel::WebRtc,
        deadline,
        answer_tx,
    });
    // One absolute deadline covers both the local and the remote confirmation.
    let link = tokio::time::timeout_at(deadline.into(), async {
        if answer_rx.recv().await != Some(true) {
            if let Ok(mut mode) = ctx.mode.lock() {
                pending.reject(&mut mode);
            }
            return Err(CoreError::Violation("sas rejected"));
        }
        // Cancelling must free the turn at once, not after the deadline.
        tokio::select! {
            done = confirm_sas(io, kind, session_id, initiator, pending, ctx) => done,
            _ = answer_rx.recv() => Err(CoreError::Violation("sas rejected")),
        }
    })
    .await
    .unwrap_or(Err(CoreError::Deadline));
    if link.is_err() {
        let _ = sas_tx.send(SasPrompt::Ended { attempt_id });
    }
    link.map(|link| (link, attempt_id))
}

/// The local user said Match; waits for the peer's Match, then `HELLO`.
async fn confirm_sas(
    mut io: Box<dyn Transport>,
    kind: TransportChannel,
    session_id: [u8; 16],
    initiator: bool,
    pending: SasPending,
    ctx: &PairingContext,
) -> Result<SecureLink, CoreError> {
    let (confirmed, my_match) = {
        let mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
        pending.confirm(&mode, Instant::now())?
    };
    write_record(&mut io, &my_match).await?;
    let peer_match = read_record(&mut io, PRE_HELLO_MAX).await?;
    let est = {
        let mut mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
        confirmed.finish(&peer_match, &mut mode, Instant::now())?
    };
    exchange_hello(
        io,
        est.channel,
        kind,
        session_id,
        initiator,
        *ctx.keys.public(),
        est.remote_static,
        &ctx.identity(),
    )
    .await
}
