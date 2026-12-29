//! The clear preface and handshake messages, as `lintel-core` frames them.

use lintel_core::transport::max_record_len;
use lintel_core::{CoreError, Transport};
use lintel_crypto::handshake::MAX_HANDSHAKE_MESSAGE;
use lintel_crypto::{Prologue, Record, Secret, SuiteSet};
use lintel_proto::message::PREFACE_LEN;
use lintel_proto::{Pattern, Preface, Suite, TransportChannel};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

/// Sends or checks the preface, and returns what both sides bind.
pub async fn preface(
    io: &mut Box<dyn Transport>,
    pattern: Pattern,
    kind: TransportChannel,
    initiator: bool,
) -> Result<(Prologue, [u8; 16]), CoreError> {
    let preface = if initiator {
        let preface = Preface {
            pattern,
            offered_suites: Suite::ALL_MASK,
            suite: Suite::ChaChaPoly,
            channel_type: kind.id(),
            session_id: *Secret::<16>::random()?.expose(),
        };
        io.write_all(&preface.encode()).await?;
        preface
    } else {
        let mut bytes = [0u8; PREFACE_LEN];
        io.read_exact(&mut bytes).await?;
        let preface = Preface::decode(&bytes)?;
        if preface.pattern != pattern || preface.channel_type != kind.id() {
            return Err(CoreError::Violation("preface"));
        }
        preface
    };
    let offered = SuiteSet::from_bits(preface.offered_suites)?;
    Ok((Prologue::new(preface, offered, kind)?, preface.session_id))
}

pub async fn send(io: &mut Box<dyn Transport>, message: &[u8]) -> Result<(), CoreError> {
    let len = u16::try_from(message.len()).map_err(|_| CoreError::Violation("handshake"))?;
    io.write_all(&[&len.to_be_bytes(), message].concat())
        .await?;
    Ok(io.flush().await?)
}

pub async fn receive(io: &mut Box<dyn Transport>) -> Result<Vec<u8>, CoreError> {
    let len = usize::from(io.read_u16().await?);
    if len > MAX_HANDSHAKE_MESSAGE {
        return Err(CoreError::Violation("handshake length"));
    }
    let mut out = vec![0; len];
    io.read_exact(&mut out).await?;
    Ok(out)
}

/// One record before `HELLO`.
pub async fn record<R: AsyncRead + Unpin>(
    reader: &mut R,
    kind: TransportChannel,
) -> Result<Record, CoreError> {
    lintel_core::transport::read_record(reader, max_record_len(kind, false)).await
}
