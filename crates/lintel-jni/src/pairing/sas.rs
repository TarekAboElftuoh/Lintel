//! `XX`, commit-reveal, then both users compare the code (protocol §4).

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Instant;

use lintel_core::connect::with_deadline;
use lintel_core::transport::write_record;
use lintel_core::{CoreError, Transport};
use lintel_crypto::CryptoError;
use lintel_crypto::handshake::{Established, XxInitiator, XxResponder, XxSession};
use lintel_crypto::sas::{SasInitiator, SasPending, SasResponder};
use lintel_proto::{Pattern, TransportChannel};
use tokio::sync::{Semaphore, oneshot};

use super::{paired, wire, with_mode};
use crate::context::{Context, Done, SLOTS};
use crate::events::Notice;

/// Unauthenticated comparisons at once in the process.
static OPEN: Semaphore = Semaphore::const_new(4);
static ATTEMPTS: AtomicU32 = AtomicU32::new(1);

async fn xx(
    context: &Context,
    io: &mut Box<dyn Transport>,
    kind: TransportChannel,
    initiator: bool,
) -> Result<(XxSession, [u8; 16]), CoreError> {
    let keys = &context.local.keys;
    let (prologue, session_id) = wire::preface(io, Pattern::Xx, kind, initiator).await?;
    let xx = if initiator {
        let (state, m1) = with_mode(|m| XxInitiator::start(prologue, keys, m, Instant::now()))?;
        wire::send(io, &m1).await?;
        let m2 = wire::receive(io).await?;
        let (xx, m3) = with_mode(|m| state.read(&m2, m, Instant::now()))?;
        wire::send(io, &m3).await?;
        xx
    } else {
        let m1 = wire::receive(io).await?;
        let slot = SLOTS.acquire()?;
        let (state, m2) =
            with_mode(|m| XxResponder::start(prologue, keys, &m1, slot, m, Instant::now()))?;
        wire::send(io, &m2).await?;
        let m3 = wire::receive(io).await?;
        with_mode(|m| state.finish(&m3, m, Instant::now()))?
    };
    Ok((xx, session_id))
}

async fn commit_reveal(
    io: &mut Box<dyn Transport>,
    kind: TransportChannel,
    xx: XxSession,
    initiator: bool,
) -> Result<SasPending, CoreError> {
    if initiator {
        let (state, commit) = with_mode(|m| SasInitiator::start(xx, m, Instant::now()))?;
        write_record(io, &commit).await?;
        let r_r = wire::record(io, kind).await?;
        let (pending, reveal) = with_mode(|m| state.reveal(&r_r, m, Instant::now()))?;
        write_record(io, &reveal).await?;
        Ok(pending)
    } else {
        let commit = wire::record(io, kind).await?;
        let (state, r_r) = with_mode(|m| SasResponder::start(xx, &commit, m, Instant::now()))?;
        write_record(io, &r_r).await?;
        let reveal = wire::record(io, kind).await?;
        Ok(with_mode(|m| state.verify(&reveal, m, Instant::now()))?)
    }
}

/// Waits for our user and the peer's `Match`, in either order. `None` if our
/// user said the codes differ.
async fn confirm(
    io: Box<dyn Transport>,
    kind: TransportChannel,
    pending: SasPending,
    mut decision: oneshot::Receiver<bool>,
) -> Result<Option<(Box<dyn Transport>, Established)>, CoreError> {
    let (mut reader, mut writer) = tokio::io::split(io);
    let (peer, confirmed) = {
        // Polled to the end: reading a record cannot be cancelled and resumed.
        let theirs = wire::record(&mut reader, kind);
        tokio::pin!(theirs);
        let mut early = None;
        let matched = loop {
            tokio::select! {
                answer = &mut decision => break answer.unwrap_or(false),
                record = &mut theirs, if early.is_none() => early = Some(record?),
            }
        };
        if !matched {
            with_mode(|m| pending.reject(m));
            return Ok(None);
        }
        let (confirmed, ours) = with_mode(|m| pending.confirm(m, Instant::now()))?;
        write_record(&mut writer, &ours).await?;
        let peer = match early {
            Some(record) => record,
            None => theirs.await?,
        };
        (peer, confirmed)
    };
    let done = with_mode(|m| confirmed.finish(&peer, m, Instant::now()))?;
    Ok(Some((reader.unsplit(writer), done)))
}

/// A code on screen. Dropped unpaired, also by an abort, it is withdrawn.
struct Shown<'a> {
    context: &'a Context,
    attempt: u32,
    request: u32,
    channel: u8,
    paired: bool,
}

impl Shown<'_> {
    fn notice(&self, code: Option<String>) -> Notice {
        Notice::Sas {
            attempt: self.attempt,
            request: self.request,
            channel: self.channel,
            code,
        }
    }
}

impl Drop for Shown<'_> {
    fn drop(&mut self) {
        self.context.decisions.decide(self.attempt, false);
        if !self.paired {
            self.context.report(self.notice(None));
        }
    }
}

/// `Err` before a code was shown; after that the attempt ends with event 17.
pub async fn sas(
    context: &Context,
    request: u32,
    kind: TransportChannel,
    mut io: Box<dyn Transport>,
    initiator: bool,
) -> Result<Done, CoreError> {
    let _open = OPEN.try_acquire().map_err(|_| CryptoError::Busy)?;
    let (deadline, session_id, pending) = with_deadline(async {
        let (xx, session_id) = xx(context, &mut io, kind, initiator).await?;
        let deadline = xx.deadline();
        let pending = commit_reveal(&mut io, kind, xx, initiator).await?;
        Ok((deadline, session_id, pending))
    })
    .await?;
    let attempt = ATTEMPTS.fetch_add(1, Relaxed);
    let decision = context.decisions.wait(attempt);
    let code = pending.code().to_string();
    let mut shown = Shown {
        context,
        attempt,
        request,
        channel: kind.id(),
        paired: false,
    };
    context.report(shown.notice(Some(code)));
    let outcome = async {
        let confirming = confirm(io, kind, pending, decision);
        let confirmed = tokio::time::timeout_at(deadline.into(), confirming)
            .await
            .map_err(|_| CoreError::Deadline)??;
        let Some((io, done)) = confirmed else {
            return Ok(false);
        };
        let peer = done.remote_static;
        paired(
            context,
            request,
            kind,
            io,
            done.channel,
            session_id,
            initiator,
            peer,
        )
        .await?;
        Ok::<_, CoreError>(true)
    }
    .await;
    shown.paired = matches!(outcome, Ok(true));
    Ok(if shown.paired {
        Done::Paired
    } else {
        Done::Unpaired
    })
}
