//! The phone's half of a bonded transfer: `bond KEYS DIR KIND@IP:PORT...` takes
//! one transfer over every lane that is dialed. Bluetooth comes in through a
//! local TCP port, where the caller bridges its RFCOMM socket.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use lintel_core::connect::accept_ik;
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event, net};
use lintel_crypto::HandshakeSlots;
use lintel_crypto::handshake::PairedPeers;
use lintel_proto::TransportChannel;

use crate::Outcome;
use crate::lanes::{identity, runtime};
use crate::remote::{channel, load};

fn lane(text: &str) -> Result<(TransportChannel, SocketAddr), Box<dyn std::error::Error>> {
    let (kind, addr) = text.split_once('@').ok_or("a lane is KIND@IP:PORT")?;
    Ok((channel(kind)?, addr.parse()?))
}

pub fn recv(keys: &Path, dir: &Path, lanes: &[String]) -> Outcome {
    let (keys, peer) = load(keys, 1)?;
    let lanes = lanes.iter().map(|l| lane(l)).collect::<Result<Vec<_>, _>>()?;
    std::fs::create_dir_all(dir)?;
    runtime("rx")?.block_on(async {
        let config = Config {
            auto_accept: Some(Conflict::KeepBoth),
            ..Config::new(dir.to_owned())
        };
        let (engine, mut events) = Engine::start(config, *keys.public(), peer);
        let mut paired = PairedPeers::default();
        paired.add(peer);
        let shared = Arc::new((keys, Mutex::new(paired), HandshakeSlots::default(), identity(2)));
        for (kind, addr) in lanes {
            let listener = net::listen(addr)?;
            let (engine, shared) = (engine.clone(), Arc::clone(&shared));
            tokio::spawn(async move {
                while let Ok((tcp, _)) = net::accept(&listener).await {
                    let (keys, paired, slots, me) = &*shared;
                    match accept_ik(Box::new(tcp), kind, keys, paired, slots, me).await {
                        Ok(link) => drop(engine.add_link(link).await),
                        Err(e) => println!("{kind:?} refused: {e}"),
                    }
                }
            });
        }
        println!("ready");
        let start = Instant::now();
        let at = || start.elapsed().as_secs_f64();
        let mut up = 0u32;
        while let Some(event) = events.recv().await {
            match event {
                Event::LinkUp { channel, .. } => {
                    up += 1;
                    println!("{:.2} up {channel:?}", at());
                }
                Event::LinkDown { channel, .. } => {
                    up -= 1;
                    println!("{:.2} down {channel:?}", at());
                }
                Event::TransferComplete { .. } => println!("{:.2} received", at()),
                Event::TransferFailed { code, .. } => {
                    return Err(format!("transfer failed: {code}").into());
                }
                _ => continue,
            }
            if up == 0 {
                break;
            }
        }
        Ok(())
    })
}
