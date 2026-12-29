//! Offline LAN peer discovery via local UDP broadcast.
//! Broadcasts only a rotating random ephemeral ID and TCP port (protocol §10):
//! zero device names, zero static keys, zero MAC addresses, zero internet.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use crate::port::Channel;
use crate::runtime::net_if::LocalInterface;

pub const DISCOVERY_PORT: u16 = 48_723;
const MAGIC: &[u8; 5] = b"LNTL2";
const BEACON_LEN: usize = 24;
/// Five beacons: one lost broadcast is not a device that left.
const PEER_TTL: Duration = Duration::from_secs(5);
pub const MAX_PEERS: usize = 64;
pub const MAX_IDS_PER_IP: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredPeer {
    pub ephemeral_id: [u8; 16],
    pub addr: SocketAddr,
    pub channel: Channel,
    pub last_seen: Instant,
}

/// Bounded, first-seen-ordered set of nearby devices. Beacons are
/// unauthenticated, so a full table refuses newcomers instead of growing.
#[derive(Default)]
pub struct PeerTable {
    peers: Vec<DiscoveredPeer>,
}

impl PeerTable {
    pub fn peers(&self) -> &[DiscoveredPeer] {
        &self.peers
    }

    /// Returns `true` if the visible list changed.
    pub fn observe(&mut self, id: [u8; 16], addr: SocketAddr, channel: Channel, now: Instant) -> bool {
        let found = self.peers.iter().position(|p| p.ephemeral_id == id);
        let moved = found.is_none_or(|i| self.peers[i].addr.ip() != addr.ip());
        let from_ip = self.peers.iter().filter(|p| p.addr.ip() == addr.ip()).count();
        if moved && from_ip >= MAX_IDS_PER_IP {
            return false;
        }
        let peer = DiscoveredPeer { ephemeral_id: id, addr, channel, last_seen: now };
        match found {
            Some(i) => {
                let changed = self.peers[i].addr != addr || self.peers[i].channel != channel;
                self.peers[i] = peer;
                changed
            }
            None if self.peers.len() < MAX_PEERS => {
                self.peers.push(peer);
                true
            }
            None => false,
        }
    }

    /// Forgets peers that no remaining adapter can reach.
    pub fn retain_on_link(&mut self, ifaces: &[LocalInterface]) -> bool {
        let before = self.peers.len();
        self.peers.retain(|p| ifaces.iter().any(|i| i.on_link(p.addr.ip())));
        self.peers.len() != before
    }

    pub fn expire(&mut self, now: Instant) -> bool {
        let before = self.peers.len();
        self.peers.retain(|p| now.saturating_duration_since(p.last_seen) < PEER_TTL);
        self.peers.len() != before
    }
}

fn channel_to_byte(c: Channel) -> u8 {
    match c {
        Channel::Wifi => 1,
        Channel::Usb => 2,
        Channel::Direct => 3,
        Channel::Bluetooth => 4,
    }
}

fn byte_to_channel(b: u8) -> Option<Channel> {
    match b {
        1 => Some(Channel::Wifi),
        2 => Some(Channel::Usb),
        3 => Some(Channel::Direct),
        4 => Some(Channel::Bluetooth),
        _ => None,
    }
}

pub fn encode_beacon(ephemeral_id: &[u8; 16], tcp_port: u16, channel: Channel) -> [u8; BEACON_LEN] {
    let mut out = [0u8; BEACON_LEN];
    out[..5].copy_from_slice(MAGIC);
    out[5..21].copy_from_slice(ephemeral_id);
    out[21..23].copy_from_slice(&tcp_port.to_be_bytes());
    out[23] = channel_to_byte(channel);
    out
}

pub fn decode_beacon(data: &[u8]) -> Option<([u8; 16], u16, Channel)> {
    if data.len() != BEACON_LEN || &data[..5] != MAGIC {
        return None;
    }
    let mut id = [0u8; 16];
    id.copy_from_slice(&data[5..21]);
    let port = u16::from_be_bytes([data[21], data[22]]);
    if port == 0 {
        return None;
    }
    let channel = byte_to_channel(data[23])?;
    Some((id, port, channel))
}
