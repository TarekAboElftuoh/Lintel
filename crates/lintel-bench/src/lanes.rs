//! Two engines on their own runtimes, joined by real loopback TCP lanes that
//! can be slowed down or frozen.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lintel_core::connect::{Identity, accept_ik, dial_ik};
use lintel_core::storage::Conflict;
use lintel_core::{Config, CoreError, Engine, Event, Transport, net};
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, StaticKeypair};
use lintel_proto::TransportChannel;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::Receiver;

/// Bytes of the file that every transfer sends.
pub const SIZE: u64 = 1 << 30;

type Failure = Box<dyn std::error::Error>;

/// One gibibyte that does not compress, kept between runs.
pub fn source(dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("source.bin");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == SIZE) {
        return Ok(path);
    }
    let mut file = std::fs::File::create(&path)?;
    let (mut block, mut x) = (vec![0u8; 1 << 20], 1u64);
    for _ in 0..SIZE >> 20 {
        for word in block.as_chunks_mut::<8>().0 {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            *word = (x ^ (x >> 29)).to_le_bytes();
        }
        file.write_all(&block)?;
    }
    file.sync_all()?;
    Ok(path)
}

pub fn identity(group: u8) -> Identity {
    Identity {
        group_id: [group; 16],
        // As the apps do: without it a lane keeps the 250 ms rhythm at rest.
        caps: lintel_proto::message::caps::CADENCE,
        name: "bench".into(),
    }
}

pub fn runtime(name: &str) -> std::io::Result<Runtime> {
    // Two workers, as in both apps.
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name(name)
        .enable_all()
        .build()
}

/// How a lane misbehaves.
#[derive(Clone, Default)]
pub struct Limits {
    /// Bytes a second from sender to receiver.
    pub rate: Option<u64>,
    /// While set, nothing passes and nothing closes, like a lost radio.
    pub frozen: Arc<AtomicBool>,
}

async fn thaw(limits: &Limits) {
    while limits.frozen.load(SeqCst) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn relay(tcp: TcpStream, limits: Limits) -> Box<dyn Transport> {
    // A small buffer, so that a slow lane does not hide seconds of data in it.
    let hold = limits
        .rate
        .map_or(256 << 10, |r| (r / 50).clamp(4 << 10, 256 << 10) as usize);
    let (near, far) = tokio::io::duplex(hold);
    let (mut from_engine, mut to_engine) = tokio::io::split(far);
    let (mut from_net, mut to_net) = tcp.into_split();
    let back = limits.clone();
    tokio::spawn(async move {
        let (mut buf, mut due) = (vec![0; hold.min(64 << 10)], Instant::now());
        while let Ok(n @ 1..) = from_engine.read(&mut buf).await {
            thaw(&limits).await;
            if let Some(rate) = limits.rate {
                due = due.max(Instant::now()) + Duration::from_secs_f64(n as f64 / rate as f64);
                // Timers are coarse: pay the debt in steps they can keep.
                if due > Instant::now() + Duration::from_millis(16) {
                    tokio::time::sleep_until(due.into()).await;
                }
            }
            if to_net.write_all(&buf[..n]).await.is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        let mut buf = vec![0; 64 << 10];
        while let Ok(n @ 1..) = from_net.read(&mut buf).await {
            thaw(&back).await;
            if to_engine.write_all(&buf[..n]).await.is_err() {
                break;
            }
        }
    });
    Box::new(near)
}

pub struct Pair {
    pub tx: Runtime,
    rx: Runtime,
    keys: [Arc<StaticKeypair>; 2],
    pub sender: Engine,
    receiver: Engine,
    pub events: Receiver<Event>,
    /// Kept so that the receiving engine never finds its listener gone.
    _received: Receiver<Event>,
}

impl Pair {
    pub fn new(dir: &Path) -> Result<Self, Failure> {
        let inbox = dir.join("inbox");
        let _ = std::fs::remove_dir_all(&inbox);
        std::fs::create_dir_all(&inbox)?;
        let (tx, rx) = (runtime("tx")?, runtime("rx")?);
        let keys = [
            Arc::new(StaticKeypair::generate()?),
            Arc::new(StaticKeypair::generate()?),
        ];
        let (a, b) = (*keys[0].public(), *keys[1].public());
        let (sender, events) = {
            let _in = tx.enter();
            Engine::start(Config::new(dir.join("unused")), a, b)
        };
        let (receiver, received) = {
            let _in = rx.enter();
            let config = Config {
                auto_accept: Some(Conflict::KeepBoth),
                ..Config::new(inbox)
            };
            Engine::start(config, b, a)
        };
        Ok(Self {
            tx,
            rx,
            keys,
            sender,
            receiver,
            events,
            _received: received,
        })
    }

    /// Joins the engines with one more lane; each end lives on its own runtime.
    pub fn join(&self, kind: TransportChannel, limits: Option<Limits>) -> Result<(), Failure> {
        let (at, address) = std::sync::mpsc::channel();
        let (keys, dialer, engine) = (
            self.keys[1].clone(),
            *self.keys[0].public(),
            self.receiver.clone(),
        );
        let accepted = self.rx.spawn(async move {
            let listener = net::listen(([127, 0, 0, 1], 0).into())?;
            let _ = at.send(listener.local_addr()?);
            let (tcp, _) = net::accept(&listener).await?;
            let mut peers = PairedPeers::default();
            peers.add(dialer);
            let (peers, slots) = (Mutex::new(peers), HandshakeSlots::default());
            let link = accept_ik(Box::new(tcp), kind, &keys, &peers, &slots, &identity(2)).await?;
            engine.add_link(link).await
        });
        let address = address.recv()?;
        let (keys, peer, engine) = (
            self.keys[0].clone(),
            *self.keys[1].public(),
            self.sender.clone(),
        );
        let dialed = self.tx.spawn(async move {
            let tcp = net::connect(address).await?;
            let io: Box<dyn Transport> = match limits {
                Some(limits) => relay(tcp, limits),
                None => Box::new(tcp),
            };
            let link = dial_ik(io, kind, &keys, peer, &identity(1)).await?;
            engine.add_link(link).await
        });
        self.tx
            .block_on(async { Ok::<_, Failure>((accepted.await??, dialed.await??)) })?;
        Ok(())
    }

    /// Starts sending `path`; progress arrives in `events`.
    pub fn send(&self, path: PathBuf) -> Result<u32, CoreError> {
        self.tx.block_on(self.sender.send("bench", vec![path]))
    }

    pub fn close(self) {
        let Self {
            tx,
            rx,
            sender,
            receiver,
            ..
        } = self;
        drop((sender, receiver));
        tx.shutdown_timeout(Duration::from_secs(2));
        rx.shutdown_timeout(Duration::from_secs(2));
    }
}
