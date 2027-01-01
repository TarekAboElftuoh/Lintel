//! QR `XXpsk3` payload + responder, `IK` reconnect, and the preface dispatcher of every transport.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use lintel_core::connect::{Identity, accept_ik, exchange_hello, with_deadline};
use lintel_core::error::CoreError;
use lintel_core::transport::{SecureLink, Transport};
use lintel_crypto::handshake::{MAX_HANDSHAKE_MESSAGE, PairedPeers, QrOffer, QrResponder};
use lintel_crypto::{Backoff, HandshakeSlots, PairingMode, SourceKey, Prologue, Secret, StaticKeypair, SuiteSet};
use lintel_proto::message::PREFACE_LEN;
use lintel_proto::{Pattern, Preface, TransportChannel};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Semaphore, mpsc};

use crate::runtime::own_net::Ticket;
use crate::port::Channel;
use crate::runtime::net_if::LocalInterface;
use crate::runtime::prefixed::PrefixedStream;
use crate::runtime::sas::{SasPrompt, accept_sas};

pub fn to_transport(c: Channel) -> TransportChannel {
    match c {
        Channel::Wifi => TransportChannel::WifiLan,
        Channel::Usb => TransportChannel::Usb,
        Channel::Direct => TransportChannel::WifiDirect,
        Channel::Bluetooth => TransportChannel::BluetoothRfcomm,
    }
}

pub fn from_transport(c: TransportChannel) -> Channel {
    match c {
        TransportChannel::WifiLan | TransportChannel::WebRtc => Channel::Wifi,
        TransportChannel::Usb => Channel::Usb,
        TransportChannel::WifiDirect => Channel::Direct,
        TransportChannel::BluetoothRfcomm => Channel::Bluetooth,
    }
}

/// Encodes protocol §3 QR payload (raw bytes for QR Byte Mode).
pub(crate) fn build_qr_payload(
    pc_static: &[u8; 32],
    psk: &Secret<32>,
    ifaces: &[LocalInterface],
    port: u16,
    own: Option<&Ticket>,
) -> Option<Vec<u8>> {
    let mut addrs: Vec<IpAddr> = ifaces
        .iter()
        .map(|i| i.ip)
        .filter(|ip| !ip.is_loopback())
        .take(16)
        .collect();
    if own.is_some() {
        // The phone finds this PC on its own network. The code needs an address
        // all the same: with none, the phone's own, where nobody answers.
        addrs.retain(IpAddr::is_ipv4);
        addrs.truncate(1);
        if addrs.is_empty() { addrs.push(IpAddr::from([192, 168, 49, 1])); }
    }
    let port = if own.is_some() { port.max(1) } else { port };
    if addrs.is_empty() || port == 0 {
        return None;
    }
    let mut out = Vec::with_capacity(1 + 32 + 32 + 1 + 1 + addrs.len() * 19 + 2);
    out.push(1); // ver = 1
    out.extend_from_slice(pc_static);
    out.extend_from_slice(psk.expose());
    out.push(u8::from(lintel_crypto::has_aes_hw())); // aes_hw
    out.push(addrs.len() as u8);
    for ip in addrs {
        match ip {
            IpAddr::V4(v4) => {
                out.push(4);
                out.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                out.push(6);
                out.extend_from_slice(&v6.octets());
            }
        }
        out.extend_from_slice(&port.to_be_bytes());
    }
    for part in own.map_or(["", ""], |t| [&t.ssid, &t.passphrase]) {
        out.push(part.len() as u8);
        out.extend_from_slice(part.as_bytes());
    }
    Some(out)
}

/// Shared pairing state accessed by the accept loops and runtime actor.
pub struct PairingContext {
    pub keys: Arc<StaticKeypair>,
    /// Read it with [`Self::identity`]: its group changes with the engines.
    pub identity: Mutex<Identity>,
    pub peers: Arc<Mutex<PairedPeers>>,
    pub slots: Arc<HandshakeSlots>,
    pub mode: Arc<Mutex<PairingMode>>,
    pub qr_offer: Arc<Mutex<Option<QrOffer>>>,
    /// One SAS attempt at a time: a second one cannot replace the shown code.
    pub sas_gate: Semaphore,
    /// Delays a source that keeps failing to authenticate (protocol §7).
    pub backoff: Mutex<Backoff<SourceKey>>,
    /// Who authenticated from which address, so a connected device is not
    /// listed a second time by its anonymous beacon.
    pub known_ips: Mutex<HashMap<IpAddr, [u8; 32]>>,
}

impl PairingContext {
    /// What this PC says about itself in the next `HELLO`.
    pub(crate) fn identity(&self) -> Identity {
        self.identity.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// A new group, as after a restart: peers forget the ids of the old engines.
    pub(crate) fn regroup(&self) -> bool {
        let Ok(fresh) = Secret::<16>::random() else { return false };
        self.identity.lock().unwrap_or_else(|e| e.into_inner()).group_id = *fresh.expose();
        true
    }

    pub(crate) fn remember(&self, ip: IpAddr, peer: [u8; 32]) {
        if let Ok(mut known) = self.known_ips.lock() { known.insert(ip, peer); }
    }
}

/// How a new link was authenticated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkOrigin {
    /// Reconnect of an already paired peer.
    Ik,
    Qr,
    /// Fresh SAS pairing, carrying the attempt the user answered.
    Sas(u64),
    /// The same with a browser, which stays a guest.
    Guest(u64),
}

pub(crate) async fn write_msg(io: &mut Box<dyn Transport>, msg: &[u8]) -> Result<(), CoreError> {
    let len = u16::try_from(msg.len()).map_err(|_| CoreError::Violation("handshake"))?;
    let mut out = Vec::with_capacity(2 + msg.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(msg);
    io.write_all(&out).await?;
    Ok(io.flush().await?)
}

pub(crate) async fn read_msg(io: &mut Box<dyn Transport>) -> Result<Vec<u8>, CoreError> {
    let len = usize::from(io.read_u16().await?);
    if len > MAX_HANDSHAKE_MESSAGE {
        return Err(CoreError::Violation("handshake length"));
    }
    let mut out = vec![0u8; len];
    io.read_exact(&mut out).await?;
    Ok(out)
}

pub(crate) fn make_prologue(
    preface: Preface,
    kind: TransportChannel,
) -> Result<Prologue, CoreError> {
    let offered = SuiteSet::from_bits(preface.offered_suites)?;
    Ok(Prologue::new(preface, offered, kind)?)
}

/// Dispatches an incoming TCP or RFCOMM connection by its 27-byte `Preface`.
pub async fn accept_connection<S: Transport>(
    mut stream: S,
    kind: TransportChannel,
    ctx: Arc<PairingContext>,
    sas_tx: mpsc::UnboundedSender<SasPrompt>,
) -> Result<(SecureLink, LinkOrigin), CoreError> {
    let mut prefix = [0u8; PREFACE_LEN];
    with_deadline(async {
        stream.read_exact(&mut prefix).await?;
        Ok(())
    })
    .await?;
    let preface = Preface::decode(&prefix)?;
    if preface.channel_type != kind.id() {
        return Err(CoreError::Violation("channel mismatch"));
    }
    match preface.pattern {
        // A browser has no stored identity and no QR secret: only the compared code lets it in.
        Pattern::Ik | Pattern::XxPsk3 if kind == TransportChannel::WebRtc => Err(CoreError::Violation("a browser pairs by code")),
        Pattern::Ik => {
            let io: Box<dyn Transport> = Box::new(PrefixedStream { prefix, pos: 0, inner: stream });
            let link = accept_ik(io, kind, &ctx.keys, &ctx.peers, &ctx.slots, &ctx.identity()).await?;
            Ok((link, LinkOrigin::Ik))
        }
        Pattern::XxPsk3 => {
            let link = accept_qr(Box::new(stream), preface, kind, &ctx).await?;
            Ok((link, LinkOrigin::Qr))
        }
        Pattern::Xx => {
            let (link, id) = accept_sas(Box::new(stream), preface, kind, &ctx, sas_tx).await?;
            Ok((link, LinkOrigin::Sas(id)))
        }
    }
}

async fn accept_qr(
    mut io: Box<dyn Transport>,
    preface: Preface,
    kind: TransportChannel,
    ctx: &PairingContext,
) -> Result<SecureLink, CoreError> {
    let slot = ctx.slots.acquire()?;
    let prologue = make_prologue(preface, kind)?;
    with_deadline(async {
        let m1 = read_msg(&mut io).await?;
        let (responder, m2) = {
            let mut mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
            let mut offer_guard = ctx.qr_offer.lock().map_err(|_| CoreError::Closed)?;
            let offer = offer_guard.as_mut().ok_or(CoreError::Closed)?;
            QrResponder::start(prologue, &ctx.keys, offer, &m1, slot, &mut mode, Instant::now())?
        };
        write_msg(&mut io, &m2).await?;
        let m3 = read_msg(&mut io).await?;
        let est = {
            let mut mode = ctx.mode.lock().map_err(|_| CoreError::Closed)?;
            let mut offer_guard = ctx.qr_offer.lock().map_err(|_| CoreError::Closed)?;
            let offer = offer_guard.as_mut().ok_or(CoreError::Closed)?;
            responder.finish(offer, &m3, &mut mode, Instant::now())?
        };
        exchange_hello(
            io, est.channel, kind, preface.session_id, false,
            *ctx.keys.public(), est.remote_static, &ctx.identity(),
        ).await
    })
    .await
}
