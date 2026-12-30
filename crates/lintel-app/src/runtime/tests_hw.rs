//! One transfer to a real phone over real lanes, with the app's own dialers.
//! Ignored by default. The phone runs `lintel-bench bond` (see
//! `scripts/bench-bonded.ps1`), and these say what to dial:
//! `LINTEL_HW_KEYS`, `LINTEL_HW_FILE`, `LINTEL_HW_LANES`, a comma-separated list
//! of `wifi@IP:PORT`, `usb@SERIAL:PORT`, `bt@ADDRESS`. A lane written
//! `wifi@IP:PORT!3` is cut three seconds into the transfer.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use lintel_core::connect::{Identity, dial_ik, local_caps};
use lintel_core::{Config, Engine, Event, SecureLink, Transport, net};
use lintel_crypto::StaticKeypair;
use lintel_proto::TransportChannel;

use crate::runtime::usb::adb::{ADB_ADDR, tunnel};
use crate::runtime::bluetooth::{ffi, pump};

/// Not the app's own service: a Lintel that runs meanwhile keeps its lane.
const SERVICE: u128 = 0x7c1a_2f64_9b3e_4d8a_a5c1_4c49_4e54_5252;

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

async fn open(kind: &str, at: &str) -> (Box<dyn Transport>, TransportChannel) {
    match kind {
        "wifi" => (Box::new(net::connect(at.parse().unwrap()).await.unwrap()), TransportChannel::WifiLan),
        "usb" => {
            let (serial, port) = at.rsplit_once(':').unwrap();
            let stream = tunnel(ADB_ADDR, serial, &format!("tcp:{port}")).await.unwrap();
            (Box::new(stream), TransportChannel::Usb)
        }
        "bt" => {
            let address = u64::from_str_radix(&at.replace(':', ""), 16).unwrap();
            let mut tries = 0;
            let socket = loop {
                match pump::off_runtime(move || ffi::connect_to(address, SERVICE)).await.unwrap() {
                    Ok(socket) => break socket,
                    Err(e) if tries == 4 => panic!("Bluetooth: {e}"),
                    Err(_) => tries += 1,
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            };
            (Box::new(pump::bridge(socket).unwrap().0), TransportChannel::BluetoothRfcomm)
        }
        other => panic!("unknown lane {other}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a phone"]
async fn hardware_transfer() {
    let raw = std::fs::read(var("LINTEL_HW_KEYS")).unwrap();
    let part = |n: usize| -> [u8; 32] { raw[n * 32..][..32].try_into().unwrap() };
    let keys = StaticKeypair::from_parts(&mut part(0), part(1));
    let (peer, file) = (part(3), PathBuf::from(var("LINTEL_HW_FILE")));
    let me = Identity { group_id: [1; 16], caps: local_caps(), name: "bench".into() };
    let (engine, mut events) = Engine::start(Config::new(std::env::temp_dir()), *keys.public(), peer);
    let mut cuts = Vec::new();
    for lane in var("LINTEL_HW_LANES").split(',') {
        let (lane, cut) = lane.split_once('!').map_or((lane, None), |(l, s)| (l, s.parse::<u64>().ok()));
        let (kind, at) = lane.split_once('@').unwrap();
        let begun = Instant::now();
        let (io, channel) = open(kind, at).await;
        let link: SecureLink = match dial_ik(io, channel, &keys, peer, &me).await {
            Ok(link) => link,
            Err(e) => panic!("{kind} handshake after {} ms: {e}", begun.elapsed().as_millis()),
        };
        let id = engine.add_link(link).await.unwrap();
        println!("{kind} linked in {} ms", begun.elapsed().as_millis());
        cuts.extend(cut.map(|secs| (id, secs)));
    }
    let size = std::fs::metadata(&file).unwrap().len();
    engine.send("bench", vec![file]).await.unwrap();
    let mut start = Instant::now();
    let (mut last, mut gap, mut moved) = (start, Duration::ZERO, None);
    let mut carried = std::collections::BTreeMap::new();
    while let Some(event) = events.recv().await {
        match event {
            Event::Accepted { .. } => {
                (start, last) = (Instant::now(), Instant::now());
                println!("started");
                for (id, secs) in cuts.drain(..) {
                    let engine = engine.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(secs)).await;
                        println!("cutting a lane");
                        let _ = engine.drop_link(id).await;
                    });
                }
            }
            Event::Throughput { channel, total, .. } => { carried.insert(format!("{channel:?}"), total); }
            Event::LinkDown { channel, requeued, .. } => println!("{channel:?} down, {requeued} bytes moved over"),
            Event::Progress { done, total, .. } => {
                gap = gap.max(last.elapsed());
                last = Instant::now();
                if done >= total { moved.get_or_insert_with(|| start.elapsed().as_secs_f64()); }
            }
            Event::TransferComplete { .. } => break,
            Event::TransferFailed { code, .. } => panic!("failed with {code}"),
            _ => {}
        }
    }
    let secs = moved.expect("no progress");
    println!("RESULT {:.3} MB/s, {secs:.1} s, longest gap {} ms, by lane {carried:?}", size as f64 / secs / 1e6, gap.as_millis());
}
