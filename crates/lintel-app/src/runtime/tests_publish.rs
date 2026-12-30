//! What the stage may list: devices in reach, once each, and whole folders.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Instant;

use lintel_core::Event;
use lintel_proto::TransportChannel;

use crate::port::{Channel, Command, DeviceId, LiveView, State};
use crate::runtime::actor::RuntimeActor;
use crate::runtime::discovery::DiscoveredPeer;
use crate::runtime::tests_routing::{A, B, actor};

fn view(a: &mut RuntimeActor) -> LiveView {
    a.publish();
    a.model.live.clone().unwrap()
}

fn nearby(id: u8, ip: &str) -> DiscoveredPeer {
    let addr = SocketAddr::new(ip.parse().unwrap(), 5000 + u16::from(id));
    DiscoveredPeer { ephemeral_id: [id; 16], addr, channel: Channel::Wifi, last_seen: Instant::now() }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stored_pairing_is_listed_only_while_connected() {
    let (mut a, _rx, dir) = actor("reach", &[A, B]);
    let seen = view(&mut a);
    assert!(seen.devices.is_empty(), "nobody is connected");
    // Both can still be unpaired from settings.
    assert_eq!(seen.trusted.len(), 2);

    a.ensure_engine(A, Channel::Wifi);
    assert!(view(&mut a).devices.is_empty(), "an engine alone is no link");
    a.on_core_event(A, Event::LinkUp { link: 1, channel: TransportChannel::Usb });
    let seen = view(&mut a);
    assert_eq!(seen.devices.len(), 1);
    assert_eq!(seen.devices[0].id, DeviceId::Paired(A).encode());
    assert_eq!(seen.devices[0].channel, Channel::Usb, "the real route, not a default");

    // A transfer that waits for a route keeps its device.
    a.peers.get_mut(&A).unwrap().routes.clear();
    a.peers.get_mut(&A).unwrap().active_transfer = Some(1);
    assert_eq!(view(&mut a).devices.len(), 1);
    a.peers.get_mut(&A).unwrap().active_transfer = None;
    assert!(view(&mut a).devices.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connected_device_is_not_listed_again_by_its_beacon() {
    let (mut a, _rx, dir) = actor("twice", &[A]);
    a.ensure_engine(A, Channel::Wifi);
    a.discovered = vec![nearby(1, "192.168.1.7"), nearby(2, "192.168.1.8")];
    a.ctx.remember("192.168.1.7".parse().unwrap(), A);
    assert_eq!(view(&mut a).devices.len(), 2, "not connected yet: both are nearby");
    a.on_core_event(A, Event::LinkUp { link: 1, channel: TransportChannel::WifiLan });
    let ids: Vec<_> = view(&mut a).devices.into_iter().map(|d| d.id).collect();
    assert_eq!(ids, [DeviceId::Paired(A).encode(), DeviceId::Nearby([2; 16]).encode()]);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_and_folders_go_together_and_folders_stay_whole() {
    let (mut a, mut rx, dir) = actor("mix", &[A]);
    let folder = dir.join("trip");
    std::fs::create_dir_all(folder.join("day 1")).unwrap();
    std::fs::write(folder.join("day 1/a.jpg"), [0; 700]).unwrap();
    std::fs::write(folder.join("b.jpg"), [0; 300]).unwrap();
    let file = dir.join("note.txt");
    std::fs::write(&file, [0; 50]).unwrap();

    a.on_command(Command::AddFiles(vec![folder.clone(), file.clone()])).await;
    // The same file again changes nothing.
    a.on_command(Command::AddFiles(vec![file])).await;
    let (path, bytes) = rx.sized.recv().await.unwrap();
    a.on_sized(&path, bytes);
    let seen = view(&mut a);
    let tray: Vec<_> = seen.tray.iter().map(|t| (t.name.as_str(), t.bytes, t.folder)).collect();
    assert_eq!(tray, [("trip", 1000, true), ("note.txt", 50, false)]);
    assert_eq!(seen.tray_total_bytes, 1050);

    a.ensure_engine(A, Channel::Wifi);
    a.on_command(Command::Send { peer_key: A }).await;
    assert!(a.tray.is_empty() && a.peers[&A].active_transfer.is_some());
    assert_eq!(a.model.state, State::Waiting);

    // A path that is gone is reported, and the tray keeps it.
    a.on_command(Command::AddFiles(vec![PathBuf::from("Z:/gone/x.bin")])).await;
    a.on_command(Command::Send { peer_key: A }).await;
    assert_eq!((a.model.state, a.model.error, a.tray.len()), (State::Failed, Some(7), 1));
    let _ = std::fs::remove_dir_all(dir);
}

/// "Send with Lintel" in Explorer: straight to the one device that is there, also
/// after an earlier send ended; with none or two it waits for a choice.
#[tokio::test(flavor = "multi_thread")]
async fn files_from_explorer_go_to_the_only_device() {
    let (mut a, _rx, dir) = actor("explorer", &[A, B]);
    let file = dir.join("a.txt");
    std::fs::write(&file, b"x").unwrap();
    let hand = || Command::Handoff(vec![file.clone()]);
    a.on_command(hand()).await;
    assert_eq!(a.tray.len(), 1, "nobody is there");
    a.tray.clear();

    a.ensure_engine(A, Channel::Wifi);
    a.on_core_event(A, Event::LinkUp { link: 1, channel: TransportChannel::WifiLan });
    a.model.state = State::Done;
    a.on_command(hand()).await;
    assert!(a.tray.is_empty() && a.peers[&A].active_transfer.is_some());
    a.on_command(hand()).await;
    assert_eq!(a.tray.len(), 1, "one at a time");
    a.tray.clear();

    a.peers.get_mut(&A).unwrap().active_transfer = None;
    a.model.state = State::Idle;
    a.ensure_engine(B, Channel::Wifi);
    a.on_core_event(B, Event::LinkUp { link: 1, channel: TransportChannel::WifiLan });
    a.on_command(hand()).await;
    assert_eq!(a.tray.len(), 1, "two devices: the user says which");
    let _ = std::fs::remove_dir_all(dir);
}
