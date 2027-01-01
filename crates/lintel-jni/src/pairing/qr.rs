//! The phone's side of QR pairing: it dials the PC whose key it scanned.

use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

use lintel_core::connect::with_deadline;
use lintel_core::{CoreError, Transport};
use lintel_crypto::Secret;
use lintel_crypto::handshake::QrInitiator;
use lintel_proto::{Pattern, TransportChannel};

use super::{paired, wire, with_mode};
use crate::bind::connect_bound;
use crate::context::{Context, Done, Role};

#[allow(clippy::too_many_arguments)]
async fn attempt(
    context: &Context,
    request: u32,
    kind: TransportChannel,
    addr: SocketAddr,
    pc_static: [u8; 32],
    psk: Secret<32>,
    source: Option<IpAddr>,
    net_handle: u64,
) -> Result<(), CoreError> {
    let keys = &context.local.keys;
    if pc_static == [0; 32] || pc_static == *keys.public() || psk.ct_matches(&[0; 32]) {
        return Err(CoreError::Violation("invalid pairing key"));
    }
    with_deadline(async {
        let mut io: Box<dyn Transport> = Box::new(connect_bound(source, net_handle, addr).await?);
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
#[allow(clippy::too_many_arguments)]
pub async fn qr(
    context: Context,
    request: u32,
    kind: TransportChannel,
    addr: SocketAddr,
    pc_static: [u8; 32],
    psk: Secret<32>,
    source: Option<IpAddr>,
    net_handle: u64,
) {
    let done = match *context.role {
        Role::Pairing => attempt(&context, request, kind, addr, pc_static, psk, source, net_handle).await,
        Role::Paired { .. } => Err(CoreError::Violation("already paired")),
    };
    context
        .finish(request, done.map(|()| Done::Paired), None)
        .await;
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use crate::codec::{Command, VERSION, command};

    #[test]
    fn qr_pair_bound_decodes_source_and_net_handle() {
        let mut buf = vec![VERSION, 25];
        buf.extend_from_slice(&7u32.to_be_bytes());
        buf.push(1);
        let addr = b"192.168.100.2:14970";
        buf.extend_from_slice(&(addr.len() as u16).to_be_bytes());
        buf.extend_from_slice(addr);
        buf.extend_from_slice(&[0x11; 32]);
        buf.extend_from_slice(&[0x22; 32]);
        let src = b"192.168.100.5";
        buf.extend_from_slice(&(src.len() as u16).to_be_bytes());
        buf.extend_from_slice(src);
        buf.extend_from_slice(&0x1122_3344_5566_7788u64.to_be_bytes());

        let Some(Command::QrPair { request, addr, source, net_handle, .. }) = command(&buf) else {
            panic!("expected QrPair");
        };
        assert_eq!(request, 7);
        assert_eq!(addr.ip(), IpAddr::V4(Ipv4Addr::new(192, 168, 100, 2)));
        assert_eq!(source, Some(IpAddr::V4(Ipv4Addr::new(192, 168, 100, 5))));
        assert_eq!(net_handle, 0x1122_3344_5566_7788);

        // Truncated net_handle must be rejected.
        buf.pop();
        assert!(command(&buf).is_none());
    }
}
