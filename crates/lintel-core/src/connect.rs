//! `IK` reconnect and the `HELLO` exchange over a stream, under one 5 s
//! deadline (protocol §2, §3, §6). QR and `SAS` pairing flows live elsewhere;
//! they can finish with [`exchange_hello`].

use std::sync::{Arc, Mutex};
use std::time::Instant;

use lintel_crypto::handshake::{HANDSHAKE_DEADLINE, IkInitiator, IkResponder, PairedPeers};
use lintel_crypto::{
    Channel, HandshakeSlots, Prologue, Secret, StaticKeypair, SuiteSet, has_aes_hw, preferred_suite,
};
use lintel_proto::message::{PREFACE_LEN, caps};
use lintel_proto::{Pattern, Preface, Suite, TransportChannel};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::CoreError;
use crate::transport::{
    LinkReader, LinkWriter, SecureLink, Transport, max_record_len, read_record,
};
use crate::wire::{Body, Hello, Message};

/// Capabilities advertised by a v2 endpoint on this CPU.
pub fn local_caps() -> u32 {
    caps::PATHS | caps::CADENCE | caps::PICTURE | if has_aes_hw() { caps::AES_HW } else { 0 }
}

/// What this side says about itself in `HELLO`.
#[derive(Clone)]
pub struct Identity {
    /// Random per app run, never zero.
    pub group_id: [u8; 16],
    pub caps: u32,
    pub name: String,
}

impl Identity {
    /// Selects AES-256-GCM only when both this identity and the peer advertise `AES_HW`.
    pub fn suite_for(&self, peer_aes_hw: bool) -> Suite {
        preferred_suite(self.caps & caps::AES_HW != 0, peer_aes_hw)
    }

    fn hello(&self, session_id: [u8; 16], kind: TransportChannel) -> Message {
        Message::bare(Body::Hello(Hello {
            session_id,
            channel_type: kind.id(),
            group_id: self.group_id,
            caps: self.caps,
            name: self.name.clone(),
        }))
    }
}

/// Runs `work` under the handshake deadline.
pub async fn with_deadline<T>(
    work: impl Future<Output = Result<T, CoreError>>,
) -> Result<T, CoreError> {
    tokio::time::timeout(HANDSHAKE_DEADLINE, work)
        .await
        .map_err(|_| CoreError::Deadline)?
}

async fn write_message(io: &mut Box<dyn Transport>, message: &[u8]) -> Result<(), CoreError> {
    let len = u16::try_from(message.len()).map_err(|_| CoreError::Violation("handshake"))?;
    let mut out = len.to_be_bytes().to_vec();
    out.extend_from_slice(message);
    io.write_all(&out).await?;
    Ok(io.flush().await?)
}

async fn read_message(io: &mut Box<dyn Transport>) -> Result<Vec<u8>, CoreError> {
    let len = usize::from(io.read_u16().await?);
    if len > lintel_crypto::handshake::MAX_HANDSHAKE_MESSAGE {
        return Err(CoreError::Violation("handshake length"));
    }
    let mut out = vec![0; len];
    io.read_exact(&mut out).await?;
    Ok(out)
}

fn prologue(preface: Preface, kind: TransportChannel) -> Result<Prologue, CoreError> {
    let offered = SuiteSet::from_bits(preface.offered_suites)?;
    Ok(Prologue::new(preface, offered, kind)?)
}

struct Parts {
    reader: LinkReader,
    writer: LinkWriter,
}

fn halves(io: Box<dyn Transport>, channel: Channel, kind: TransportChannel) -> Parts {
    let channel = Arc::new(channel);
    let (r, w) = tokio::io::split(io);
    Parts {
        reader: LinkReader::new(r, Arc::clone(&channel), kind),
        writer: LinkWriter::new(w, channel, kind),
    }
}

/// The peer's `HELLO`, checked against this connection.
fn check_hello(
    messages: Vec<Message>,
    session_id: &[u8; 16],
    kind: TransportChannel,
) -> Result<Hello, CoreError> {
    match <[Message; 1]>::try_from(messages) {
        Ok([Message { body: Body::Hello(h), .. }])
            if h.session_id == *session_id && h.channel_type == kind.id() => Ok(h),
        _ => Err(CoreError::Violation("HELLO expected")),
    }
}

/// Exchanges `HELLO` on an already authenticated channel, initiator first.
#[allow(clippy::too_many_arguments)]
pub async fn exchange_hello(
    io: Box<dyn Transport>,
    channel: Channel,
    kind: TransportChannel,
    session_id: [u8; 16],
    initiator: bool,
    local_static: [u8; 32],
    peer_static: [u8; 32],
    me: &Identity,
) -> Result<SecureLink, CoreError> {
    let Parts { mut reader, mut writer } = halves(io, channel, kind);
    let mine = me.hello(session_id, kind);
    // QR and SAS callers come here directly, so the deadline is applied here.
    with_deadline(async move {
        if initiator {
            writer.send(&mine).await?;
        }
        let messages = reader.recv_max(max_record_len(kind, false)).await?;
        let peer = check_hello(messages, &session_id, kind)?;
        if !initiator {
            writer.send(&mine).await?;
        }
        Ok(SecureLink { reader, writer, peer_static, local_static, initiator, peer })
    })
    .await
}

/// Whether a failed [`dial_ik`] ended in silence, as at the edge of a radio's
/// range. A device that refuses closes the connection instead.
pub fn went_silent(error: &CoreError) -> bool {
    use std::io::ErrorKind::{HostUnreachable, NetworkDown, NetworkUnreachable, TimedOut};
    match error {
        CoreError::Deadline => true,
        CoreError::Io(e) => matches!(
            e.kind(),
            TimedOut | HostUnreachable | NetworkUnreachable | NetworkDown
        ),
        _ => false,
    }
}

/// Dials a paired peer using `ChaChaPoly` (safe default for unknown/v1 peers).
pub async fn dial_ik(
    io: Box<dyn Transport>,
    kind: TransportChannel,
    keys: &StaticKeypair,
    peer_static: [u8; 32],
    me: &Identity,
) -> Result<SecureLink, CoreError> {
    dial_ik_with_suite(io, kind, keys, peer_static, me, Suite::ChaChaPoly).await
}

/// Dials a paired peer using the chosen AEAD `suite` (`AesGcm` only when both peers have AES-HW).
pub async fn dial_ik_with_suite(
    mut io: Box<dyn Transport>,
    kind: TransportChannel,
    keys: &StaticKeypair,
    peer_static: [u8; 32],
    me: &Identity,
    suite: Suite,
) -> Result<SecureLink, CoreError> {
    with_deadline(async move {
        let session_id = *Secret::<16>::random()?.expose();
        let preface = Preface {
            pattern: Pattern::Ik,
            offered_suites: Suite::ALL_MASK,
            suite,
            channel_type: kind.id(),
            session_id,
        };
        io.write_all(&preface.encode()).await?;
        let prologue = prologue(preface, kind)?;
        let (state, m1) = IkInitiator::start(prologue, keys, peer_static, Instant::now())?;
        write_message(&mut io, &m1).await?;
        let m2 = read_message(&mut io).await?;
        let done = state.read(&m2, Instant::now())?;
        exchange_hello(io, done.channel, kind, session_id, true, *keys.public(), peer_static, me)
            .await
    })
    .await
}

/// Answers a paired peer on a listener that accepts `kind`. Nothing is sent
/// before the peer's `HELLO` proves the handshake is not a replay.
pub async fn accept_ik(
    mut io: Box<dyn Transport>,
    kind: TransportChannel,
    keys: &StaticKeypair,
    peers: &Mutex<PairedPeers>,
    slots: &HandshakeSlots,
    me: &Identity,
) -> Result<SecureLink, CoreError> {
    let slot = slots.acquire()?;
    with_deadline(async move {
        let mut bytes = [0u8; PREFACE_LEN];
        io.read_exact(&mut bytes).await?;
        let preface = Preface::decode(&bytes)?;
        if preface.pattern != Pattern::Ik || preface.channel_type != kind.id() {
            return Err(CoreError::Violation("preface"));
        }
        let m1 = read_message(&mut io).await?;
        let prologue = prologue(preface, kind)?;
        let (pending, m2) = {
            let mut peers = peers.lock().map_err(|_| CoreError::Closed)?;
            IkResponder::accept(prologue, keys, &mut peers, &m1, slot, Instant::now())?
        };
        write_message(&mut io, &m2).await?;
        let record = read_record(&mut io, max_record_len(kind, false)).await?;
        let (done, plain) = pending.confirm(&record, Instant::now())?;
        let messages = Message::decode_record(&plain, kind)?;
        let peer = check_hello(messages, &preface.session_id, kind)?;
        let Parts { reader, mut writer } = halves(io, done.channel, kind);
        writer.send(&me.hello(preface.session_id, kind)).await?;
        let (peer_static, local_static) = (done.remote_static, *keys.public());
        Ok(SecureLink { reader, writer, peer_static, local_static, initiator: false, peer })
    })
    .await
}
