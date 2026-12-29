#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lintel_core::connect::{Identity, accept_ik, dial_ik};
use lintel_core::net;
use lintel_core::{Event, SecureLink, Transport};
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, StaticKeypair};
use lintel_proto::TransportChannel;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::Receiver;

pub const MIB: u64 = 1 << 20;

pub struct Device {
    pub keys: StaticKeypair,
}

impl Device {
    pub fn new() -> Self {
        Self {
            keys: StaticKeypair::generate().unwrap(),
        }
    }

    pub fn public(&self) -> [u8; 32] {
        *self.keys.public()
    }

    pub fn identity(&self, group: u8) -> Identity {
        Identity {
            group_id: [group; 16],
            caps: 0,
            name: "test".into(),
        }
    }
}

/// Carries bytes both ways until `limit` dialer bytes, then goes silent
/// without closing, like a link that lost its radio. While `frozen` is set it
/// is silent too, but loses nothing.
fn relay(
    tcp: TcpStream,
    limit: u64,
    carried: Arc<AtomicU64>,
    frozen: Arc<AtomicBool>,
) -> Box<dyn Transport> {
    let (near, far) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let (mut far_read, mut far_write) = tokio::io::split(far);
        let (mut tcp_read, mut tcp_write) = tcp.into_split();
        let (mut up, mut down) = (vec![0; 16 * 1024], vec![0; 16 * 1024]);
        loop {
            if carried.load(SeqCst) >= limit {
                std::future::pending::<()>().await;
            }
            while frozen.load(SeqCst) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            tokio::select! {
                n = far_read.read(&mut up) => match n {
                    Ok(n) if n > 0 && tcp_write.write_all(&up[..n]).await.is_ok() => {
                        carried.fetch_add(n as u64, SeqCst);
                    }
                    _ => break,
                },
                n = tcp_read.read(&mut down) => match n {
                    Ok(n) if n > 0 && far_write.write_all(&down[..n]).await.is_ok() => {}
                    _ => break,
                },
            }
        }
    });
    Box::new(near)
}

/// A real loopback TCP channel after `IK` and `HELLO`: `(dialer, listener)`.
pub async fn link(
    dialer: (&Device, u8),
    listener: (&Device, u8),
    kind: TransportChannel,
    limit: u64,
) -> (SecureLink, SecureLink, Arc<AtomicU64>) {
    link_with(dialer, listener, kind, limit, Arc::default()).await
}

/// As [`link`], and goes silent both ways while `frozen` is set.
pub async fn link_with(
    dialer: (&Device, u8),
    listener: (&Device, u8),
    kind: TransportChannel,
    limit: u64,
    frozen: Arc<AtomicBool>,
) -> (SecureLink, SecureLink, Arc<AtomicU64>) {
    let server = net::listen("127.0.0.1:0".parse().unwrap()).unwrap();
    let addr = server.local_addr().unwrap();
    let mut peers = PairedPeers::default();
    peers.add(dialer.0.public());
    let (peers, slots) = (Mutex::new(peers), HandshakeSlots::default());
    let carried = Arc::new(AtomicU64::new(0));
    let (listening, dialing) = (listener.0.identity(listener.1), dialer.0.identity(dialer.1));
    let accept = async {
        let (tcp, _) = net::accept(&server).await.unwrap();
        accept_ik(
            Box::new(tcp),
            kind,
            &listener.0.keys,
            &peers,
            &slots,
            &listening,
        )
        .await
    };
    let dial = async {
        let tcp = relay(
            net::connect(addr).await.unwrap(),
            limit,
            Arc::clone(&carried),
            frozen,
        );
        dial_ik(tcp, kind, &dialer.0.keys, listener.0.public(), &dialing).await
    };
    let (accepted, dialed) = tokio::join!(accept, dial);
    (dialed.unwrap(), accepted.unwrap(), carried)
}

/// Collects events until `stop` matches one, which is included.
pub async fn until(
    events: &mut Receiver<Event>,
    mut stop: impl FnMut(&Event) -> bool,
) -> Vec<Event> {
    let mut seen = Vec::new();
    let wait = async {
        while let Some(event) = events.recv().await {
            let done = stop(&event);
            seen.push(event);
            if done {
                return true;
            }
        }
        false
    };
    let found = tokio::time::timeout(Duration::from_secs(90), wait).await;
    assert_eq!(found, Ok(true), "event did not arrive");
    seen
}

pub fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Bytes that differ from leaf to leaf.
pub fn pattern(len: u64) -> Vec<u8> {
    (0..len)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect()
}

/// A folder with a large file, a small one, an empty one and an empty folder.
pub fn source_tree(root: &std::path::Path, big: u64) -> PathBuf {
    let src = root.join("payload");
    std::fs::create_dir_all(src.join("sub/empty-dir")).unwrap();
    std::fs::write(src.join("big.bin"), pattern(big)).unwrap();
    std::fs::write(src.join("sub/small.txt"), b"hello").unwrap();
    std::fs::write(src.join("sub/zero.bin"), b"").unwrap();
    src
}

pub fn assert_received(inbox: &std::path::Path, big: u64) {
    let out = inbox.join("payload");
    assert!(
        std::fs::read(out.join("big.bin")).unwrap() == pattern(big),
        "big.bin differs"
    );
    assert_eq!(std::fs::read(out.join("sub/small.txt")).unwrap(), b"hello");
    assert_eq!(
        std::fs::metadata(out.join("sub/zero.bin")).unwrap().len(),
        0
    );
    assert!(out.join("sub/empty-dir").is_dir());
    let leftovers = std::fs::read_dir(out).unwrap().filter(|e| {
        e.as_ref()
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".lintel-part")
    });
    assert_eq!(leftovers.count(), 0);
}
