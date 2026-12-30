//! One real lane between two devices. `keygen` makes a throwaway identity for
//! both ends; it has nothing to do with the app's keys. Delete it afterwards.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use lintel_core::connect::{accept_ik, dial_ik};
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event, net};
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, StaticKeypair};
use lintel_proto::TransportChannel;
use zeroize::Zeroizing;

use crate::Outcome;
use crate::lanes::{identity, runtime};

const FILE: usize = 128;

pub fn keygen(file: &Path) -> Outcome {
    let mut out = Zeroizing::new(Vec::with_capacity(FILE));
    for _ in 0..2 {
        let keys = StaticKeypair::generate()?;
        out.extend_from_slice(keys.private().expose());
        out.extend_from_slice(keys.public());
    }
    Ok(std::fs::write(file, &*out)?)
}

/// This end's key pair, and the other end's public key.
pub(crate) fn load(file: &Path, end: usize) -> Result<(StaticKeypair, [u8; 32]), Box<dyn std::error::Error>> {
    let bytes = Zeroizing::new(std::fs::read(file)?);
    if bytes.len() != FILE {
        return Err("not a key file".into());
    }
    let part = |n: usize| -> Result<[u8; 32], _> { bytes[n * 32..][..32].try_into() };
    let mut private = Zeroizing::new(part(end * 2)?);
    Ok((
        StaticKeypair::from_parts(&mut private, part(end * 2 + 1)?),
        part((1 - end) * 2 + 1)?,
    ))
}

pub(crate) fn channel(name: &str) -> Result<TransportChannel, String> {
    Ok(match name {
        "wifi" => TransportChannel::WifiLan,
        "usb" => TransportChannel::Usb,
        "direct" => TransportChannel::WifiDirect,
        "bt" => TransportChannel::BluetoothRfcomm,
        _ => return Err(format!("unknown kind {name}: wifi, usb, direct or bt")),
    })
}

/// Takes one transfer into `dir`, then ends.
pub fn recv(keys: &Path, addr: &str, kind: &str, dir: &Path) -> Outcome {
    let ((keys, peer), addr, kind) = (load(keys, 1)?, addr.parse::<SocketAddr>()?, channel(kind)?);
    std::fs::create_dir_all(dir)?;
    runtime("rx")?.block_on(async {
        let listener = net::listen(addr)?;
        println!("waiting on {}", listener.local_addr()?);
        let (tcp, _) = net::accept(&listener).await?;
        let mut peers = PairedPeers::default();
        peers.add(peer);
        let (peers, slots) = (Mutex::new(peers), HandshakeSlots::default());
        let link = accept_ik(Box::new(tcp), kind, &keys, &peers, &slots, &identity(2)).await?;
        let config = Config {
            auto_accept: Some(Conflict::KeepBoth),
            ..Config::new(dir.to_owned())
        };
        let (engine, mut events) = Engine::start(config, *keys.public(), peer);
        engine.add_link(link).await?;
        // The sender leaves once it knows; its lane closing ends this too.
        while let Some(event) = events.recv().await {
            match event {
                Event::TransferComplete { .. } => println!("received"),
                Event::TransferFailed { code, .. } => {
                    return Err(format!("transfer failed: {code}").into());
                }
                Event::LinkDown { .. } => break,
                _ => {}
            }
        }
        Ok(())
    })
}

pub fn send(keys: &Path, addr: &str, kind: &str, path: &Path) -> Outcome {
    let ((keys, peer), addr, kind) = (load(keys, 0)?, addr.parse::<SocketAddr>()?, channel(kind)?);
    let size = std::fs::metadata(path)?.len();
    runtime("tx")?.block_on(async {
        let tcp = net::connect(addr).await?;
        let link = dial_ik(Box::new(tcp), kind, &keys, peer, &identity(1)).await?;
        let (engine, mut events) =
            Engine::start(Config::new(std::env::temp_dir()), *keys.public(), peer);
        engine.add_link(link).await?;
        let (start, mut moved) = (Instant::now(), None);
        let (mut last, mut so_far, mut gap) = (start, 0, Duration::ZERO);
        engine.send("bench", vec![path.to_owned()]).await?;
        while let Some(event) = events.recv().await {
            match event {
                Event::TransferComplete { .. } => {
                    let total = start.elapsed().as_secs_f64();
                    let moved = moved.ok_or("no progress was reported")?;
                    let speed = size as f64 / moved / 1e6;
                    let flush = total - moved;
                    println!("moving {speed:.0} MB/s for {moved:.1} s, then flush {flush:.1} s; longest gap {} ms", gap.as_millis());
                    return Ok(());
                }
                Event::TransferFailed { code, .. } => {
                    return Err(format!("transfer failed: {code}").into());
                }
                Event::Progress { done, total, .. } => {
                    gap = gap.max(last.elapsed());
                    (last, so_far) = (Instant::now(), done);
                    if done >= total {
                        moved.get_or_insert_with(|| start.elapsed().as_secs_f64());
                    }
                }
                Event::LinkDown { .. } => {
                    let (at, still) = (start.elapsed().as_secs_f64(), last.elapsed().as_millis());
                    let done = so_far >> 20;
                    return Err(format!(
                        "the lane closed after {at:.1} s and {done} MiB, {still} ms after the last progress"
                    )
                    .into());
                }
                _ => {}
            }
        }
        Err("the engine stopped".into())
    })
}
