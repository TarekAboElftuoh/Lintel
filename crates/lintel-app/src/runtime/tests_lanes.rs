//! Lanes: one per type, both at once, renewed in time, and strangers left able
//! to pair. Loopback addresses stand in for the phone's adapters.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lintel_core::connect::{Identity, accept_ik};
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event, net};
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{Backoff, HandshakeSlots, StaticKeypair};
use lintel_proto::TransportChannel;
use tokio::sync::mpsc::Receiver;

use crate::port::Channel::{self, Usb, Wifi};
use crate::runtime::actor::{Inbound, RuntimeActor, TraySource};
use crate::runtime::discovery::DiscoveredPeer;
use crate::runtime::lanes::{Lanes, Outcome, Peer, Who};
use crate::runtime::net_if::LocalInterface;
use crate::runtime::tests_routing::{A, B, actor};

fn at(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

fn peer(key: [u8; 32], lanes: &[Channel]) -> Peer {
    Peer { key, lanes: lanes.to_vec() }
}

#[test]
fn two_adapters_of_one_type_never_fight_over_the_lane() {
    let (mut lanes, now) = (Lanes::default(), Instant::now());
    let seen = [(at("10.0.0.2:9"), Wifi), (at("10.0.0.3:9"), Wifi)];
    let known = HashMap::from([(seen[0].0.ip(), A), (seen[1].0.ip(), A)]);
    let first = lanes.next(&seen, &known, &[peer(A, &[])], true, now);
    assert_eq!(first.len(), 1, "one dial for one type");
    lanes.done(first[0], Who::Known, Outcome::Linked, 128, now);
    for minute in 1..90 {
        let now = now + Duration::from_secs(60 * minute);
        assert!(lanes.next(&seen, &known, &[peer(A, &[Wifi])], true, now).is_empty());
    }
}

#[test]
fn a_new_type_is_dialed_beside_a_live_lane_likeliest_device_first() {
    let (mut lanes, now) = (Lanes::default(), Instant::now());
    let seen = [(at("10.0.0.2:9"), Wifi), (at("192.168.42.129:9"), Usb)];
    let known = HashMap::from([(seen[0].0.ip(), A)]);
    let peers = [peer(A, &[Wifi]), peer(B, &[])];
    let jobs = lanes.next(&seen, &known, &peers, true, now);
    // The phone behind the Wi-Fi address is A: B is never tried there.
    assert_eq!(jobs.iter().map(|j| (j.key, j.channel)).collect::<Vec<_>>(), [(A, Usb)]);
    assert!(lanes.next(&seen, &known, &peers, true, now).is_empty(), "already under way");
    lanes.done(jobs[0], Who::Guess, Outcome::Refused, 128, now);
    let later = now + Duration::from_secs(5);
    assert_eq!(lanes.next(&seen, &known, &peers, true, later)[0].key, B, "then the next device");
}

#[test]
fn a_strangers_device_can_be_paired_seconds_after_any_guess() {
    let (mut lanes, start) = (Lanes::default(), Instant::now());
    // The stranger's own record of our failures.
    let mut theirs = Backoff::<u8>::default();
    let mut refused = 0;
    for second in 0..4 * 3600 {
        let now = start + Duration::from_secs(second);
        // A new port each time, as from an app that keeps restarting.
        let seen = [(SocketAddr::from(([10, 0, 0, 9], 1000 + (second % 5000) as u16)), Wifi)];
        for job in lanes.next(&seen, &HashMap::new(), &[peer(A, &[]), peer(B, &[])], true, now) {
            theirs.record_failure(1, now);
            refused += 1;
            lanes.done(job, Who::Guess, Outcome::Refused, 128, now);
        }
        let wait = theirs.check(&1, now).err().unwrap_or_default();
        assert!(wait <= Duration::from_secs(4), "blocked for {wait:?} after {refused} guesses");
    }
    assert!((30..=60).contains(&refused), "{refused}");
    let open = lanes.next(&[(at("10.0.0.8:9"), Wifi)], &HashMap::new(), &[peer(A, &[])], false, start);
    assert!(open.is_empty(), "no guess at all while a pairing screen is open");
}

#[test]
fn faked_beacons_cannot_turn_this_pc_into_a_scanner() {
    let (mut lanes, now) = (Lanes::default(), Instant::now());
    let seen: Vec<_> = (0..64).map(|n| (SocketAddr::from(([10, 0, 0, n], 9)), Usb)).collect();
    let peers: Vec<_> = (0..64).map(|n| peer([n; 32], &[])).collect();
    let mut open = 0;
    for _ in 0..10 { open += lanes.next(&seen, &HashMap::new(), &peers, true, now).len(); }
    assert!((1..=6).contains(&open), "{open} dials at once");
}

#[test]
fn a_known_device_is_redialed_quickly_and_only_our_lanes_are_renewed() {
    let (mut lanes, mut now) = (Lanes::default(), Instant::now());
    let seen = [(at("10.0.0.2:9"), Wifi)];
    let known = HashMap::from([(seen[0].0.ip(), A)]);
    for _ in 0..50 {
        let job = lanes.next(&seen, &known, &[peer(A, &[])], true, now)[0];
        lanes.done(job, Who::Known, Outcome::Unreachable, 255, now);
        now += Duration::from_secs(8);
    }
    let live = [peer(A, &[Wifi])];
    lanes.renew(A, Wifi);
    assert!(lanes.next(&[], &known, &live, true, now).is_empty(), "the phone dialed this one");
    let job = lanes.next(&seen, &known, &[peer(A, &[])], true, now)[0];
    lanes.done(job, Who::Known, Outcome::Linked, 128, now);
    lanes.renew(A, Wifi);
    assert_eq!(lanes.next(&[], &known, &live, true, now), [job], "beside the live one, without a beacon");
    lanes.done(job, Who::Known, Outcome::Unreachable, 128, now);
    now += Duration::from_secs(8);
    assert_eq!(lanes.next(&[], &known, &live, true, now), [job], "until it is swapped");
    lanes.changed(A, Wifi);
    now += Duration::from_secs(60);
    assert!(lanes.next(&[], &known, &live, true, now).is_empty());
}

#[test]
fn a_shaky_radio_or_a_linked_device_never_causes_a_long_rest() {
    let seen = [(at("10.0.0.2:9"), Wifi)];
    let known = HashMap::from([(seen[0].0.ip(), A)]);
    for (who, outcome) in [(Who::Known, Outcome::Silent), (Who::Linked, Outcome::Refused), (Who::Linked, Outcome::Silent)] {
        let (mut lanes, mut now) = (Lanes::default(), Instant::now());
        for _ in 0..20 {
            let jobs = lanes.next(&seen, &known, &[peer(A, &[Usb])], true, now);
            assert_eq!(jobs.len(), 1, "{who:?} {outcome:?}");
            lanes.done(jobs[0], who, outcome, 255, now);
            now += Duration::from_secs(8);
        }
    }
    // Silence from a stranger is spent like a refusal: it may have counted it.
    let (mut lanes, now) = (Lanes::default(), Instant::now());
    let dials = (0..600).filter(|s| {
        let now = now + Duration::from_secs(*s);
        let jobs = lanes.next(&seen, &HashMap::new(), &[peer(A, &[])], true, now);
        for job in &jobs { lanes.done(*job, Who::Guess, Outcome::Silent, 128, now); }
        !jobs.is_empty()
    });
    assert_eq!(dials.count(), 3);
}

/// A phone that listens on two loopback addresses, as on Wi-Fi and USB.
struct Phone {
    events: Receiver<Event>,
    port: u16,
}

async fn phone(pc: &mut RuntimeActor, inbox: std::path::PathBuf) -> (Phone, [u8; 32]) {
    std::fs::create_dir_all(&inbox).unwrap();
    let (keys, pc_key) = (Arc::new(StaticKeypair::generate().unwrap()), *pc.ctx.keys.public());
    let config = Config { auto_accept: Some(Conflict::KeepBoth), ..Config::new(inbox) };
    let (engine, events) = Engine::start(config, *keys.public(), pc_key);
    let key = *keys.public();
    let mut port = 0;
    for (ip, kind) in [([127, 0, 0, 1], TransportChannel::WifiLan), ([127, 0, 0, 2], TransportChannel::Usb)] {
        let listener = net::listen((ip, port).into()).unwrap();
        port = listener.local_addr().unwrap().port();
        let (keys, engine) = (keys.clone(), engine.clone());
        tokio::spawn(async move {
            let (mut paired, slots) = (PairedPeers::default(), HandshakeSlots::default());
            paired.add(pc_key);
            let paired = Mutex::new(paired);
            let me = Identity { group_id: [7; 16], caps: 0, name: "phone".into() };
            while let Ok((tcp, _)) = net::accept(&listener).await {
                if let Ok(link) = accept_ik(Box::new(tcp), kind, &keys, &paired, &slots, &me).await {
                    let _ = engine.add_link(link).await;
                }
            }
        });
    }
    pc.store.upsert_peer(key, "phone".into()).unwrap();
    pc.ifaces = [("127.0.0.1", Wifi), ("127.0.0.2", Usb)].map(|(ip, channel)| LocalInterface {
        ip: ip.parse().unwrap(), prefix: 32, channel, name: "t".into(),
    }).to_vec();
    pc.discovered = ["127.0.0.1", "127.0.0.2"].iter().zip(1..).map(|(ip, id)| DiscoveredPeer {
        ephemeral_id: [id; 16], addr: SocketAddr::new(ip.parse().unwrap(), port),
        // A beacon may claim anything: the adapter decides.
        channel: Channel::Direct, last_seen: Instant::now(),
    }).collect();
    (Phone { events, port }, key)
}

/// Runs the actor's own loop, less the parts that need the network.
async fn drive(pc: &mut RuntimeActor, rx: &mut Inbound, mut done: impl FnMut(&mut RuntimeActor, Option<&Event>) -> bool) {
    let wait = async {
        loop {
            let event = tokio::select! {
                Some((key, event)) = rx.core.recv() => { pc.on_core_event(key, event.clone()); Some(event) }
                Some((link, origin, local_ip)) = rx.link.recv() => { pc.on_link_from(link, origin, local_ip).await; None }
                Some((job, outcome)) = rx.dialed.recv() => { pc.on_dialed(job, outcome); None }
                () = tokio::time::sleep(Duration::from_millis(100)) => { pc.dial_lanes(); None }
            };
            if done(pc, event.as_ref()) { return; }
        }
    };
    tokio::time::timeout(Duration::from_secs(60), wait).await.expect("never got there");
}

fn lanes_of(pc: &RuntimeActor, key: &[u8; 32]) -> Vec<(Channel, u32)> {
    let mut routes = pc.peers.get(key).map(|p| p.routes.clone()).unwrap_or_default();
    routes.sort_by_key(|r| r.0 as u8);
    routes
}

#[tokio::test(flavor = "multi_thread")]
async fn wifi_and_usb_carry_one_transfer_and_a_lane_is_renewed() {
    let (mut pc, mut rx, dir) = actor("lanes", &[]);
    let (mut phone, key) = phone(&mut pc, dir.join("phone")).await;
    drive(&mut pc, &mut rx, |pc, _| lanes_of(pc, &key).len() == 2).await;
    assert_eq!(lanes_of(&pc, &key).iter().map(|r| r.0).collect::<Vec<_>>(), [Wifi, Usb]);

    let file = dir.join("big.bin");
    let bytes: Vec<u8> = (0..24u32 << 20).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    std::fs::write(&file, &bytes).unwrap();
    pc.send_to(key, vec![TraySource::File(file, "big.bin".into(), bytes.len() as u64, false)]).await;
    let mut carried = HashMap::new();
    drive(&mut pc, &mut rx, |_, event| {
        if let Some(Event::Throughput { channel, total, .. }) = event { carried.insert(*channel, *total); }
        carried.values().filter(|total| **total > 0).count() == 2
            && matches!(event, Some(Event::Throughput { .. })) && carried.values().sum::<u64>() >= bytes.len() as u64
    }).await;
    while !matches!(phone.events.recv().await, Some(Event::TransferComplete { .. }) | None) {}
    assert!(std::fs::read(dir.join("phone/big.bin")).unwrap() == bytes);

    // Both beacons fall silent; the lane is renewed where it was.
    pc.discovered.clear();
    let before = lanes_of(&pc, &key);
    let (channel, link) = before[1];
    pc.on_core_event(key, Event::RekeyNeeded { link, channel: TransportChannel::Usb });
    drive(&mut pc, &mut rx, |pc, _| {
        lanes_of(pc, &key).iter().any(|r| r.0 == channel && r.1 != link)
    }).await;
    let after = lanes_of(&pc, &key);
    assert_eq!((after.len(), after[0]), (2, before[0]), "the other lane is untouched");

    // A lane lost later comes back too, still without a beacon.
    let engine = pc.peers[&key].engine.clone();
    engine.drop_link(after[0].1).await.unwrap();
    drive(&mut pc, &mut rx, |pc, _| lanes_of(pc, &key).len() == 1).await;
    drive(&mut pc, &mut rx, |pc, _| lanes_of(pc, &key).len() == 2).await;
    assert_ne!(phone.port, 0);
    let _ = std::fs::remove_dir_all(dir);
}
