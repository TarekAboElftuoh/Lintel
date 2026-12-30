//! Reads the big-endian fields of `codec`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;

use lintel_core::net::is_local;
use lintel_core::wire::{MAX_PATHS, PeerPath};
use lintel_proto::TransportChannel;

pub const MAX_NAME: usize = 255;
pub const MAX_PATH: usize = 4096;
/// Most files or folders one send names.
const MAX_ROOTS: usize = 1024;

pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n)?;
        self.0 = tail;
        Some(head)
    }
    pub fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.bytes(N)?.try_into().ok()
    }
    pub fn u8(&mut self) -> Option<u8> {
        self.array::<1>().map(|b| b[0])
    }
    pub fn flag(&mut self) -> Option<bool> {
        self.u8().filter(|b| *b < 2).map(|b| b == 1)
    }
    pub fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_be_bytes)
    }
    pub fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_be_bytes)
    }
    pub fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_be_bytes)
    }
    pub fn str(&mut self, max: usize) -> Option<&'a str> {
        let len = usize::from(self.u16()?);
        if len > max {
            return None;
        }
        std::str::from_utf8(self.bytes(len)?).ok()
    }
    pub fn count(&mut self) -> Option<usize> {
        let count = usize::from(self.u16()?);
        (1..=MAX_ROOTS).contains(&count).then_some(count)
    }
    pub fn absolute(&mut self) -> Option<PathBuf> {
        let path = PathBuf::from(self.str(MAX_PATH)?);
        path.is_absolute().then_some(path)
    }
    pub fn tcp(&mut self) -> Option<(u32, TransportChannel, SocketAddr)> {
        let request = self.u32()?;
        let id = self.u8()?;
        let kind = TransportChannel::ALL
            .into_iter()
            .find(|k| k.id() == id && *k != TransportChannel::BluetoothRfcomm)?;
        Some((request, kind, self.str(MAX_NAME)?.parse().ok()?))
    }
    pub fn optional_ip(&mut self) -> Option<Option<IpAddr>> {
        let s = self.str(MAX_NAME)?;
        if s.is_empty() {
            return Some(None);
        }
        let ip: IpAddr = s.parse().ok()?;
        is_local(ip).then_some(Some(ip))
    }
    pub fn peer_paths(&mut self) -> Option<Vec<PeerPath>> {
        let count = usize::from(self.u8()?);
        if count > MAX_PATHS {
            return None;
        }
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let channel = TransportChannel::try_from(self.u8()?).ok()?;
            let ip = match self.u8()? {
                4 => IpAddr::V4(Ipv4Addr::from(self.array::<4>()?)),
                6 => IpAddr::V6(Ipv6Addr::from(self.array::<16>()?)),
                _ => return None,
            };
            let path = PeerPath {
                channel,
                ip,
                prefix: self.u8()?,
                port: self.u16()?,
            };
            if !path.is_valid() {
                return None;
            }
            out.push(path);
        }
        Some(out)
    }
    pub fn end<T>(&self, value: T) -> Option<T> {
        self.0.is_empty().then_some(value)
    }
}
