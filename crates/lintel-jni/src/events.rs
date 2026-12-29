//! Bytes to Kotlin: `1 | tag u8 | body`, encoded as in `codec`. `channel` is
//! 1 Wi-Fi, 2 USB, 3 Wi-Fi Direct, 4 Bluetooth. `link` is the engine's id.
//!
//! | tag | body |
//! |-----|------|
//! | 1 link up, 2 rekey needed | `link u32, channel u8` |
//! | 3 link down | `link u32, channel u8, requeued u64` |
//! | 4 throughput | `link u32, channel u8, receiving u8, bytes/s u64, share permille u16, total u64, idle u8` |
//! | 5 offered | `transfer u32, title str, entries u32, bytes u64` |
//! | 6 accepted, 10 complete | `transfer u32` |
//! | 7 progress | `transfer u32, done u64, total u64` |
//! | 8 file verified | `transfer u32, file u32` |
//! | 9 file failed | `transfer u32, file u32, code u16, path str` |
//! | 11 transfer failed | `transfer u32, code u16` |
//! | 12 clip | `kind u8, the rest` |
//! | 13 listening | `request u32, port u16` |
//! | 14 send started | `request u32, transfer u32` |
//! | 15 request failed | `request u32` |
//! | 16 closed | empty; sent once when the engine has ended |
//! | 17 SAS state | `attempt u32, request u32, channel u8, state u8, code str` |
//! | 18 link ready | `request u32, link u32, host str` (empty on Bluetooth) |
//! | 19 paired | `request u32, peer [32], name str` |
//! | 20 file ready | `transfer u32, file u32, size u64, path str` |
//! | 21 file saved | `transfer u32, file u32, ok u8` |
//! | 22 refused | `request u32, silent u8`; event 15 follows |
//! | 23 peer paths | `count u8, [channel u8, family u8, addr, prefix u8, port u16]...` |
//!
//! Event 17: state 1 asks the user to compare `code` ("123 456") and answer
//! with op 13 or 14; state 2 ends that attempt without pairing. Nothing about
//! the peer is known before event 19.
//!
//! Files accepted with op 18 arrive privately first. Events 8 and 10 do not
//! mean a document is written; event 21 does.

use std::net::IpAddr;

use lintel_core::{Direction, Event};
use zeroize::Zeroizing;

use crate::codec::VERSION;

/// Encoded event, wiped on drop as it may hold clipboard text or names.
pub type Bytes = Zeroizing<Vec<u8>>;

/// What the bridge itself reports, besides the engine's events.
pub enum Notice {
    Listening(u32, u16),
    SendStarted(u32, u32),
    RequestFailed(u32),
    /// A dialed device answered, but not as the paired one, or fell silent. It
    /// may have counted a failure against us, so the next dial must wait.
    Refused(u32, bool),
    Closed,
    /// The address behind it, for an IP link.
    LinkReady(u32, u32, Option<IpAddr>),
    /// `code` is `None` once the attempt has ended unpaired.
    Sas {
        attempt: u32,
        request: u32,
        channel: u8,
        code: Option<String>,
    },
    Paired {
        request: u32,
        peer: [u8; 32],
        name: String,
    },
    FileReady {
        transfer: u32,
        file: u32,
        size: u64,
        path: String,
    },
    FileSaved(u32, u32, bool),
    PeerAesHw(bool),
}

struct Writer(Bytes);

impl Writer {
    fn new(tag: u8, capacity: usize) -> Self {
        // Sized up front: growing would leave unwiped copies behind.
        let mut out = Zeroizing::new(Vec::with_capacity(capacity + 64));
        out.extend_from_slice(&[VERSION, tag]);
        Self(out)
    }
    fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }
    fn u8(self, v: u8) -> Self {
        self.raw(&[v])
    }
    fn u16(self, v: u16) -> Self {
        self.raw(&v.to_be_bytes())
    }
    fn u32(self, v: u32) -> Self {
        self.raw(&v.to_be_bytes())
    }
    fn u64(self, v: u64) -> Self {
        self.raw(&v.to_be_bytes())
    }
    fn str(self, v: &str) -> Self {
        let mut end = v.len().min(usize::from(u16::MAX));
        while !v.is_char_boundary(end) {
            end -= 1;
        }
        self.u16(end as u16).raw(&v.as_bytes()[..end])
    }
}

pub fn notice(notice: &Notice) -> Bytes {
    let size = match notice {
        Notice::Paired { name, .. } => name.len(),
        Notice::FileReady { path, .. } => path.len(),
        _ => 0,
    };
    let w = |tag| Writer::new(tag, size);
    match notice {
        Notice::Listening(request, port) => w(13).u32(*request).u16(*port),
        Notice::SendStarted(request, transfer) => w(14).u32(*request).u32(*transfer),
        Notice::RequestFailed(request) => w(15).u32(*request),
        Notice::Refused(request, silent) => w(22).u32(*request).u8(u8::from(*silent)),
        Notice::Closed => w(16),
        Notice::Sas {
            attempt,
            request,
            channel,
            code,
        } => w(17)
            .u32(*attempt)
            .u32(*request)
            .u8(*channel)
            .u8(if code.is_some() { 1 } else { 2 })
            .str(code.as_deref().unwrap_or("")),
        Notice::LinkReady(request, link, host) => {
            let host = host.map_or_else(String::new, |ip| ip.to_string());
            w(18).u32(*request).u32(*link).str(&host)
        }
        Notice::Paired {
            request,
            peer,
            name,
        } => w(19).u32(*request).raw(peer).str(name),
        Notice::FileReady {
            transfer,
            file,
            size,
            path,
        } => w(20).u32(*transfer).u32(*file).u64(*size).str(path),
        Notice::FileSaved(transfer, file, ok) => w(21).u32(*transfer).u32(*file).u8(u8::from(*ok)),
        Notice::PeerAesHw(aes) => w(24).u8(u8::from(*aes)),
    }
    .0
}

pub fn event(event: &Event) -> Bytes {
    let size = match event {
        Event::Offered { title, .. } => title.len(),
        Event::FileFailed { path, .. } => path.len(),
        Event::Clip { bytes, .. } => bytes.len(),
        Event::PeerPaths { paths } => paths.len() * 21,
        _ => 0,
    };
    let w = |tag| Writer::new(tag, size);
    match event {
        Event::LinkUp { link, channel } => w(1).u32(*link).u8(channel.id()),
        Event::RekeyNeeded { link, channel } => w(2).u32(*link).u8(channel.id()),
        Event::LinkDown {
            link,
            channel,
            requeued,
        } => w(3).u32(*link).u8(channel.id()).u64(*requeued),
        Event::Throughput {
            link,
            channel,
            direction,
            bytes_per_sec,
            share_permille,
            total,
            idle,
        } => w(4)
            .u32(*link)
            .u8(channel.id())
            .u8(u8::from(*direction == Direction::Receive))
            .u64(*bytes_per_sec)
            .u16(*share_permille)
            .u64(*total)
            .u8(u8::from(*idle)),
        Event::Offered {
            transfer,
            title,
            entries,
            bytes,
        } => w(5).u32(*transfer).str(title).u32(*entries).u64(*bytes),
        Event::Accepted { transfer } => w(6).u32(*transfer),
        Event::Progress {
            transfer,
            done,
            total,
        } => w(7).u32(*transfer).u64(*done).u64(*total),
        Event::FileVerified { transfer, file } => w(8).u32(*transfer).u32(*file),
        Event::FileFailed {
            transfer,
            file,
            path,
            code,
        } => w(9).u32(*transfer).u32(*file).u16(*code).str(path),
        Event::TransferComplete { transfer } => w(10).u32(*transfer),
        Event::TransferFailed { transfer, code } => w(11).u32(*transfer).u16(*code),
        Event::Clip { kind, bytes } => w(12).u8(*kind).raw(bytes),
        Event::PeerPaths { paths } => {
            let mut out = w(23).u8(paths.len().min(8) as u8);
            for p in paths.iter().take(8) {
                out = out.u8(p.channel.id());
                out = match p.ip {
                    IpAddr::V4(v4) => out.u8(4).raw(&v4.octets()),
                    IpAddr::V6(v6) => out.u8(6).raw(&v6.octets()),
                };
                out = out.u8(p.prefix).u16(p.port);
            }
            out
        }
    }
    .0
}
