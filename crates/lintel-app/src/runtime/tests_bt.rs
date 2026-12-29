//! RFCOMM: address layout, missing radio, dial pacing and the socket pump.
//! No test opens a real Bluetooth socket, publishes SDP or dials a device.

use std::io;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use lintel_core::connect::dial_ik;
use lintel_proto::TransportChannel;
use socket2::{Domain, SockAddr, Socket, Type};
use tokio::io::AsyncReadExt;
use windows::core::GUID;

use crate::runtime::actor::RuntimeActor;
use crate::runtime::bluetooth::ffi::{
    SERVICE_NAME, SERVICE_UUID, SOCKADDR_BTH_LEN, parse_sockaddr, sockaddr_bytes,
};
use crate::runtime::bluetooth::pump::bridge;
use crate::runtime::bluetooth::{DialPlan, REDIAL_MAX, REDIAL_MIN, accept_loop};
use crate::runtime::pairing::{LinkOrigin, accept_connection};
use crate::runtime::tests_routing::{A, B, actor};

#[test]
fn service_record_and_address_layout() {
    assert_eq!(SERVICE_NAME, "Lintel");
    let guid = GUID::from_u128(SERVICE_UUID);
    assert_eq!((guid.data1, guid.data2, guid.data3), (0x7c1a_2f64, 0x9b3e, 0x4d8a));
    assert_eq!(guid.data4, [0xa5, 0xc1, 0x4c, 0x49, 0x4e, 0x54, 0x45, 0x4c]);

    let bytes = sockaddr_bytes(0x0000_A1B2_C3D4_E5F6, SERVICE_UUID, 7);
    assert_eq!(bytes.len(), size_of::<windows::Win32::Devices::Bluetooth::SOCKADDR_BTH>());
    assert_eq!(bytes[..2], [32, 0]);
    assert_eq!(bytes[2..10], [0xF6, 0xE5, 0xD4, 0xC3, 0xB2, 0xA1, 0, 0]);
    assert_eq!(bytes[10..18], [0x64, 0x2f, 0x1a, 0x7c, 0x3e, 0x9b, 0x8a, 0x4d]);
    assert_eq!(bytes[18..26], [0xa5, 0xc1, 0x4c, 0x49, 0x4e, 0x54, 0x45, 0x4c]);
    assert_eq!(bytes[26..], [7, 0, 0, 0]);

    assert_eq!(parse_sockaddr(&bytes), Some((0x0000_A1B2_C3D4_E5F6, 7)));
    assert_eq!(parse_sockaddr(&bytes[..SOCKADDR_BTH_LEN - 1]), None);
    let mut ip = bytes;
    ip[0] = 2;
    assert_eq!(parse_sockaddr(&ip), None);
}

#[test]
fn no_radio_leaves_the_listener_off() {
    // WSAEAFNOSUPPORT and WSAENETDOWN: no Bluetooth stack, or no radio.
    for code in [10047, 10050] {
        assert!(accept_loop(|| Err(io::Error::from_raw_os_error(code))).is_none());
    }
}

#[test]
fn dialing_tries_each_peer_and_backs_off_within_protocol_bounds() {
    let mut plan = DialPlan::default();
    let mut now = Instant::now();
    assert_eq!(plan.pick(1, &[], now), None);
    assert_eq!(plan.pick(1, &[A, B], now), Some(A));
    assert_eq!(plan.pick(1, &[A, B], now), None, "one attempt per device");
    plan.done(1, A, false, 128, now);
    assert_eq!(plan.pick(1, &[A, B], now), None, "waits before redialing");
    now += REDIAL_MAX;
    assert_eq!(plan.pick(1, &[A, B], now), Some(B), "next peer");
    plan.done(1, B, true, 128, now);
    now += REDIAL_MAX;
    assert_eq!(plan.pick(1, &[A, B], now), Some(B), "remembers who answered");
    for jitter in [0, 255].into_iter().cycle().take(40) {
        plan.done(1, B, false, jitter, now);
        assert_eq!(plan.pick(1, &[B], now + REDIAL_MIN / 2), None);
        now += REDIAL_MAX;
        assert_eq!(plan.pick(1, &[B], now), Some(B));
    }
}

fn loopback_pair() -> (Socket, Socket) {
    let server = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
    server.bind(&SockAddr::from("127.0.0.1:0".parse::<SocketAddr>().unwrap())).unwrap();
    server.listen(1).unwrap();
    let client = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
    client.connect(&server.local_addr().unwrap()).unwrap();
    (server.accept().unwrap().0, client)
}

/// Loopback TCP stands in for the radio; everything above the socket is real.
#[tokio::test(flavor = "multi_thread")]
async fn noise_runs_as_rfcomm_over_the_pump_and_both_ends_close() {
    let (pc, _pc_rx, pc_dir) = actor("bt-pc", &[]);
    let (phone, _phone_rx, phone_dir) = actor("bt-phone", &[]);
    let (pc_key, phone_key) = (*pc.ctx.keys.public(), *phone.ctx.keys.public());
    phone.ctx.peers.lock().unwrap().add(pc_key);

    let (server, client) = loopback_pair();
    let (server, server_alive) = bridge(server).unwrap();
    let (client, client_alive) = bridge(client).unwrap();
    let kind = TransportChannel::BluetoothRfcomm;
    let ctx = phone.ctx.clone();
    let accept = tokio::spawn(accept_connection(server, kind, ctx, phone.sas_tx.clone()));
    let dialed = dial_ik(Box::new(client), kind, &pc.ctx.keys, phone_key, &pc.ctx.identity())
        .await
        .unwrap();
    let (accepted, origin) = accept.await.unwrap().unwrap();
    assert_eq!(origin, LinkOrigin::Ik);
    assert_eq!((dialed.writer.kind, accepted.reader.kind), (kind, kind));
    assert_eq!(accepted.peer_static, pc_key);

    drop(dialed);
    let mut rest = Vec::new();
    let mut reader = accepted.reader;
    let closed = tokio::time::timeout(Duration::from_secs(5), reader.io.read_to_end(&mut rest));
    assert!(closed.await.is_ok(), "the far end sees the end of the stream");
    drop((reader, accepted.writer));
    let gone = async {
        while client_alive.strong_count() + server_alive.strong_count() > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    assert!(tokio::time::timeout(Duration::from_secs(5), gone).await.is_ok(), "sockets closed");
    for dir in [pc_dir, phone_dir] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn bluetooth_joins_a_link_or_rescues_a_transfer() {
    let (mut pc, _rx, dir) = actor("bt-wanted", &[A, B]);
    let (wifi, radio) = (crate::port::Channel::Wifi, crate::port::Channel::Bluetooth);
    assert!(pc.bluetooth_wanted().is_empty(), "never the first link");
    pc.ensure_engine(A, wifi);
    let routes = |pc: &mut RuntimeActor, to: &[(crate::port::Channel, u32)]| {
        pc.peers.get_mut(&A).unwrap().routes = to.to_vec();
        pc.bluetooth_wanted()
    };
    assert!(routes(&mut pc, &[]).is_empty());
    assert_eq!(routes(&mut pc, &[(wifi, 1)]), vec![A]);
    assert_eq!(routes(&mut pc, &[(crate::port::Channel::Usb, 3)]), vec![A]);
    assert!(routes(&mut pc, &[(wifi, 1), (radio, 2)]).is_empty());
    assert!(routes(&mut pc, &[(radio, 2)]).is_empty());
    pc.peers.get_mut(&A).unwrap().active_transfer = Some(1);
    pc.peers.get_mut(&A).unwrap().routes.clear();
    assert_eq!(pc.bluetooth_wanted(), vec![A], "a transfer that lost every lane");
    let _ = std::fs::remove_dir_all(dir);
}
