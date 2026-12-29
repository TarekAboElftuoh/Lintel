//! The phone's side of QR pairing: it dials the PC whose key it scanned.

use std::net::SocketAddr;
use std::time::Instant;

use lintel_core::connect::with_deadline;
use lintel_core::{CoreError, Transport, net};
use lintel_crypto::Secret;
use lintel_crypto::handshake::QrInitiator;
use lintel_proto::{Pattern, TransportChannel};

use super::{paired, wire, with_mode};
use crate::context::{Context, Done, Role};

async fn attempt(
    context: &Context,
    request: u32,
    kind: TransportChannel,
    addr: SocketAddr,
    pc_static: [u8; 32],
    psk: Secret<32>,
) -> Result<(), CoreError> {
    let keys = &context.local.keys;
    if pc_static == [0; 32] || pc_static == *keys.public() || psk.ct_matches(&[0; 32]) {
        return Err(CoreError::Violation("invalid pairing key"));
    }
    with_deadline(async {
        let mut io: Box<dyn Transport> = Box::new(net::connect(addr).await?);
        let (prologue, session_id) = wire::preface(&mut io, Pattern::XxPsk3, kind, true).await?;
        let (state, m1) =
            with_mode(|m| QrInitiator::start(prologue, keys, psk, pc_static, m, Instant::now()))?;
        wire::send(&mut io, &m1).await?;
        let m2 = wire::receive(&mut io).await?;
        let (done, m3) = with_mode(|m| state.read(&m2, m, Instant::now()))?;
        wire::send(&mut io, &m3).await?;
        let peer = done.remote_static;
        paired(
            context,
            request,
            kind,
            io,
            done.channel,
            session_id,
            true,
            peer,
        )
        .await
    })
    .await
}

/// Only a pairing screen may pair.
pub async fn qr(
    context: Context,
    request: u32,
    kind: TransportChannel,
    addr: SocketAddr,
    pc_static: [u8; 32],
    psk: Secret<32>,
) {
    let done = match *context.role {
        Role::Pairing => attempt(&context, request, kind, addr, pc_static, psk).await,
        Role::Paired { .. } => Err(CoreError::Violation("already paired")),
    };
    context
        .finish(request, done.map(|()| Done::Paired), None)
        .await;
}
