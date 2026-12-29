//! `PATHS` (frame 15) and `CADENCE` (frame 16) wire bodies (protocol §6).
//!
//! Addresses are never printed in `Debug`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use lintel_proto::TransportChannel;

use crate::error::CoreError;

const BAD: CoreError = CoreError::Violation("malformed frame");

/// Maximum entries in one `PATHS` frame.
pub const MAX_PATHS: usize = 8;
/// Shortest allowed `CADENCE` silence ceiling (ms).
pub const MIN_CADENCE_MS: u32 = 100;
/// Longest allowed `CADENCE` silence ceiling (ms).
pub const MAX_CADENCE_MS: u32 = 60_000;

/// One advertised IP listening endpoint. `Debug` omits the address.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PeerPath {
    pub channel: TransportChannel,
    pub ip: IpAddr,
    pub prefix: u8,
    pub port: u16,
}

impl PeerPath {
    /// True if channel is IP, IP is canonical non-loopback local unicast,
    /// prefix matches the address family, and port != 0.
    pub fn is_valid(&self) -> bool {
        let ip_channel = self.channel != TransportChannel::BluetoothRfcomm;
        let max_prefix = match self.ip {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        ip_channel
            && crate::net::is_local_unicast(self.ip)
            && self.prefix >= 1
            && self.prefix <= max_prefix
            && self.port != 0
    }
}

impl core::fmt::Debug for PeerPath {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PeerPath")
            .field("channel", &self.channel)
            .field("prefix", &self.prefix)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

pub(super) fn encode_paths(seq: u32, paths: &[PeerPath], out: &mut Vec<u8>) -> Result<(), CoreError> {
    if paths.len() > MAX_PATHS {
        return Err(BAD);
    }
    out.extend_from_slice(&seq.to_be_bytes());
    out.push(paths.len() as u8);
    for p in paths {
        if !p.is_valid() {
            return Err(BAD);
        }
        out.push(p.channel.id());
        match p.ip {
            IpAddr::V4(v4) => {
                out.push(4);
                out.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                out.push(6);
                out.extend_from_slice(&v6.octets());
            }
        }
        out.push(p.prefix);
        out.extend_from_slice(&p.port.to_be_bytes());
    }
    Ok(())
}

fn take<'a>(b: &mut &'a [u8], n: usize) -> Result<&'a [u8], CoreError> {
    let (head, tail) = b.split_at_checked(n).ok_or(BAD)?;
    *b = tail;
    Ok(head)
}

pub(super) fn decode_paths(mut bytes: &[u8]) -> Result<(u32, Vec<PeerPath>), CoreError> {
    let seq = u32::from_be_bytes(take(&mut bytes, 4)?.try_into().map_err(|_| BAD)?);
    let count = usize::from(take(&mut bytes, 1)?[0]);
    if count > MAX_PATHS {
        return Err(BAD);
    }
    let mut paths = Vec::with_capacity(count);
    for _ in 0..count {
        let kind = take(&mut bytes, 1)?[0];
        let channel = TransportChannel::try_from(kind).map_err(|_| BAD)?;
        let family = take(&mut bytes, 1)?[0];
        let ip = match family {
            4 => IpAddr::V4(Ipv4Addr::from(
                <[u8; 4]>::try_from(take(&mut bytes, 4)?).map_err(|_| BAD)?,
            )),
            6 => IpAddr::V6(Ipv6Addr::from(
                <[u8; 16]>::try_from(take(&mut bytes, 16)?).map_err(|_| BAD)?,
            )),
            _ => return Err(BAD),
        };
        let prefix = take(&mut bytes, 1)?[0];
        let port = u16::from_be_bytes(take(&mut bytes, 2)?.try_into().map_err(|_| BAD)?);
        let entry = PeerPath {
            channel,
            ip,
            prefix,
            port,
        };
        if !entry.is_valid() {
            return Err(BAD);
        }
        paths.push(entry);
    }
    if !bytes.is_empty() {
        return Err(BAD);
    }
    Ok((seq, paths))
}

pub(super) fn encode_cadence(max_silence_ms: u32, out: &mut Vec<u8>) -> Result<(), CoreError> {
    if !(MIN_CADENCE_MS..=MAX_CADENCE_MS).contains(&max_silence_ms) {
        return Err(BAD);
    }
    out.extend_from_slice(&max_silence_ms.to_be_bytes());
    Ok(())
}

pub(super) fn decode_cadence(bytes: &[u8]) -> Result<u32, CoreError> {
    let raw: [u8; 4] = bytes.try_into().map_err(|_| BAD)?;
    let ms = u32::from_be_bytes(raw);
    if !(MIN_CADENCE_MS..=MAX_CADENCE_MS).contains(&ms) {
        return Err(BAD);
    }
    Ok(ms)
}
