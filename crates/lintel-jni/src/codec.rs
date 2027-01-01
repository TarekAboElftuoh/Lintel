//! Bytes from Kotlin. Integers are big-endian; `str` is `u16 length | UTF-8`.
//! Anything truncated, oversized or followed by extra bytes is refused.
//!
//! Config: `1 | flags u8 | private [32] | public [32] | peer [32] | rate u64 |
//!  name str | inbox str`. Flags: 1 clipboard, 2 accept offers into the inbox
//! (keeping both), 4 pairing screen: `peer` is all zero and ops 1-3 pair
//! instead of connecting. `rate` 0 is unlimited.
//!
//! Command: `1 | op u8 | body`.
//! | op | body |
//! |----|------|
//! | 1 dial | `request u32, channel u8 (1..=3), "ip:port" str` |
//! | 2 listen | `request u32, channel u8 (1..=3), "ip:port" str` |
//! | 3 bluetooth open | `request u32, link u32, dialer u8 (0/1)` |
//! | 4 bluetooth close | `link u32` |
//! | 5 send | `request u32, title str, count u16, path str...` |
//! | 6 accept | `transfer u32, conflict u8 (1..=3)` |
//! | 7 decline, 8 abort, 9 pause, 10 resume | `transfer u32` |
//! | 11 clip | `kind u8, the rest` |
//! | 12 drop link | `engine link u32` |
//! | 13 match, 14 no match | `attempt u32` (from event 17) |
//! | 15 QR pair | `request u32, channel u8, "ip:port" str, pc_static [32], psk [32]` |
//! | 16 stop listen | `request u32` (of the listen); ends its codes on screen |
//! | 17 send descriptors | `request u32, title str, count u16, name str...` |
//! | 18 accept into documents | `transfer u32` |
//! | 19 cancel staged | `request u32` |
//! | 20 discard file | `transfer u32, file u32` |
//! | 21 set paths | `count u8 (0..=8), [channel u8, family u8, addr, prefix u8, port u16]...` |
//! | 22 dial bound | `request u32, channel u8, "ip:port" str, source_ip str, net_handle u64` |
//! | 24 listen for `adb` | `request u32, abstract socket name str` |
//! | 25 QR pair bound | `op 15 body, source_ip str, net_handle u64` |
//!
//! Before op 17, hand file `i` of `count` to `openFd(session, request, i, fd,
//! write = false)`. After op 18, answer each event 20 with `openFd(session,
//! transfer, file, fd, write = true)`.
//!
//! A Bluetooth link whose handshake fails or whose stream ends frees its number
//! by itself; op 4 closes a live one.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use lintel_core::clip::max_len;
use lintel_core::storage::Conflict;
use lintel_core::wire::PeerPath;
use lintel_crypto::{Secret, StaticKeypair};
use lintel_proto::{RelPath, TransportChannel};
use zeroize::Zeroizing;

use crate::keys;
use crate::reader::{MAX_NAME, MAX_PATH, Reader};
use crate::usb::valid_name;

pub const VERSION: u8 = 1;

pub struct Settings {
    pub clipboard: bool,
    pub auto_accept: bool,
    pub peer_aes_hw: bool,
    pub keys: StaticKeypair,
    /// `None` on a pairing screen.
    pub peer: Option<[u8; 32]>,
    pub rate_limit: Option<u64>,
    pub name: String,
    pub inbox: PathBuf,
}

pub enum Command {
    Dial(u32, TransportChannel, SocketAddr),
    Listen(u32, TransportChannel, SocketAddr),
    ListenUsb(u32, String),
    BluetoothOpen {
        request: u32,
        link: u32,
        dialer: bool,
    },
    BluetoothClose(u32),
    Send(u32, String, Vec<PathBuf>),
    Accept(u32, Conflict),
    Decline(u32),
    Abort(u32),
    Pause(u32),
    Resume(u32),
    Clip(u8, Zeroizing<Vec<u8>>),
    DropLink(u32),
    Decide(u32, bool),
    QrPair {
        request: u32, kind: TransportChannel, addr: SocketAddr,
        pc_static: [u8; 32], psk: Secret<32>, source: Option<IpAddr>, net_handle: u64,
    },
    StopListen(u32),
    SendFiles(u32, String, Vec<RelPath>),
    AcceptFiles(u32),
    CancelStaged(u32),
    DiscardFile(u32, u32),
    MoveFile(u32, u32, PathBuf),
    SetPaths(Vec<PeerPath>),
    DialBound {
        request: u32,
        kind: TransportChannel,
        addr: SocketAddr,
        source: Option<IpAddr>,
        net_handle: u64,
    },
}

pub fn settings(bytes: &[u8]) -> Option<Settings> {
    let mut r = Reader(bytes);
    if r.u8()? != VERSION {
        return None;
    }
    let flags = r.u8()?;
    if flags & !15 != 0 {
        return None;
    }
    let mut private = Zeroizing::new([0u8; 32]);
    private.copy_from_slice(r.bytes(32)?);
    let public: [u8; 32] = r.array()?;
    let keys = StaticKeypair::from_parts(&mut private, public);
    if keys.private().ct_matches(&[0; 32]) || public == [0; 32] || !keys::consistent(&keys) {
        return None;
    }
    let peer: [u8; 32] = r.array()?;
    let peer = match (flags & 4 != 0, peer == [0; 32]) {
        (true, true) => None,
        (false, false) if peer != public => Some(peer),
        _ => return None,
    };
    let rate = r.u64()?;
    let name = r.str(MAX_NAME)?.to_owned();
    let inbox = r.absolute()?;
    r.end(Settings {
        clipboard: flags & 1 != 0,
        auto_accept: flags & 2 != 0,
        peer_aes_hw: flags & 8 != 0,
        keys,
        peer,
        rate_limit: (rate != 0).then_some(rate),
        name,
        inbox,
    })
}

pub fn command(bytes: &[u8]) -> Option<Command> {
    let mut r = Reader(bytes);
    if r.u8()? != VERSION {
        return None;
    }
    let command = match r.u8()? {
        1 => r.tcp().map(|(q, k, a)| Command::Dial(q, k, a))?,
        2 => r.tcp().map(|(q, k, a)| Command::Listen(q, k, a))?,
        3 => Command::BluetoothOpen {
            request: r.u32()?,
            link: r.u32()?,
            dialer: r.flag()?,
        },
        4 => Command::BluetoothClose(r.u32()?),
        5 => {
            let request = r.u32()?;
            let title = r.str(MAX_PATH)?.to_owned();
            let count = r.count()?;
            let roots = (0..count).map(|_| r.absolute()).collect::<Option<_>>()?;
            Command::Send(request, title, roots)
        }
        6 => Command::Accept(r.u32()?, Conflict::from_wire(r.u8()?)?),
        7 => Command::Decline(r.u32()?),
        8 => Command::Abort(r.u32()?),
        9 => Command::Pause(r.u32()?),
        10 => Command::Resume(r.u32()?),
        11 => {
            let kind = r.u8()?;
            if r.0.is_empty() || r.0.len() > max_len(kind) {
                return None;
            }
            let all = r.bytes(r.0.len())?;
            Command::Clip(kind, Zeroizing::new(all.to_vec()))
        }
        12 => Command::DropLink(r.u32()?),
        13 => Command::Decide(r.u32()?, true),
        14 => Command::Decide(r.u32()?, false),
        op @ (15 | 25) => {
            let (request, kind, addr) = r.tcp()?;
            let pc_static = r.array()?;
            let mut psk = Zeroizing::new([0u8; 32]);
            psk.copy_from_slice(r.bytes(32)?);
            let psk = Secret::take_from(&mut psk);
            if pc_static == [0; 32] || psk.ct_matches(&[0; 32]) { return None; }
            let (source, net_handle) = if op == 25 { (r.optional_ip()?, r.u64()?) } else { (None, 0) };
            Command::QrPair { request, kind, addr, pc_static, psk, source, net_handle }
        }
        16 => Command::StopListen(r.u32()?),
        23 => Command::MoveFile(r.u32()?, r.u32()?, r.absolute()?),
        17 => {
            let request = r.u32()?;
            let title = r.str(MAX_PATH)?.to_owned();
            let count = r.count()?;
            let names = (0..count)
                .map(|_| RelPath::parse(r.str(MAX_PATH)?).ok())
                .collect::<Option<_>>()?;
            Command::SendFiles(request, title, names)
        }
        24 => Command::ListenUsb(r.u32()?, r.str(MAX_NAME).filter(|n| valid_name(n))?.to_owned()),
        18 => Command::AcceptFiles(r.u32()?),
        19 => Command::CancelStaged(r.u32()?),
        20 => Command::DiscardFile(r.u32()?, r.u32()?),
        21 => Command::SetPaths(r.peer_paths()?),
        22 => {
            let (request, kind, addr) = r.tcp()?;
            Command::DialBound {
                request,
                kind,
                addr,
                source: r.optional_ip()?,
                net_handle: r.u64()?,
            }
        }
        _ => return None,
    };
    r.end(command)
}

/// Extracts the request id from a malformed op 17 so staged descriptors can be drained.
pub fn send_files_request(bytes: &[u8]) -> Option<u32> {
    if bytes.len() >= 6 && bytes[0] == VERSION && bytes[1] == 17 {
        Some(u32::from_be_bytes(bytes[2..6].try_into().ok()?))
    } else {
        None
    }
}
