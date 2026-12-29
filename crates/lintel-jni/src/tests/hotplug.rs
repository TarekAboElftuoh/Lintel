use lintel_core::wire::PeerPath;
use lintel_core::Event;
use lintel_proto::TransportChannel::{Usb, WifiLan};

use super::{Pair, command, connect, text, wait_for};
use crate::{codec, events, session};

fn encode_set_paths(paths: &[(u8, &[u8], u8, u16)]) -> Vec<u8> {
    let mut body = vec![paths.len() as u8];
    for &(ch, ip, prefix, port) in paths {
        body.push(ch);
        body.push(if ip.len() == 4 { 4 } else { 6 });
        body.extend_from_slice(ip);
        body.push(prefix);
        body.extend_from_slice(&port.to_be_bytes());
    }
    command(21, &body)
}

#[test]
fn set_paths_and_dial_bound_codec_round_trip_and_refuse_bad_input() {
    let valid = encode_set_paths(&[(1, &[192, 168, 1, 5], 24, 49000)]);
    let Some(codec::Command::SetPaths(paths)) = codec::command(&valid) else {
        panic!("expected SetPaths");
    };
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].channel, WifiLan);
    assert_eq!(paths[0].port, 49000);

    // Public, loopback, CGNAT, Tailscale, zero port, Bluetooth, count > 8, trailing bytes refused.
    assert!(codec::command(&encode_set_paths(&[(1, &[8, 8, 8, 8], 24, 49000)])).is_none());
    assert!(codec::command(&encode_set_paths(&[(1, &[127, 0, 0, 1], 8, 49000)])).is_none());
    assert!(codec::command(&encode_set_paths(&[(1, &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], 128, 49000)])).is_none());
    assert!(codec::command(&encode_set_paths(&[(1, &[100, 64, 0, 1], 10, 49000)])).is_none());
    assert!(codec::command(&encode_set_paths(&[(1, &[0xfd, 0x7a, 0x11, 0x5c, 0xa1, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], 64, 49000)])).is_none());
    assert!(codec::command(&encode_set_paths(&[(1, &[10, 0, 0, 1], 24, 0)])).is_none());
    assert!(codec::command(&encode_set_paths(&[(4, &[10, 0, 0, 1], 24, 49000)])).is_none());
    assert!(codec::command(&command(21, &[9])).is_none());
    let mut extra = valid.clone();
    extra.push(0);
    assert!(codec::command(&extra).is_none());

    // Op 22 DialBound: valid with source IP + handle, valid with empty source IP, invalid public source.
    let make_dial = |src: &str, handle: u64| {
        let mut body = 7u32.to_be_bytes().to_vec();
        body.push(1);
        text(&mut body, "127.0.0.1:4444");
        text(&mut body, src);
        body.extend_from_slice(&handle.to_be_bytes());
        command(22, &body)
    };
    assert!(matches!(
        codec::command(&make_dial("127.0.0.1", 42)),
        Some(codec::Command::DialBound { request: 7, source: Some(_), net_handle: 42, .. })
    ));
    assert!(matches!(
        codec::command(&make_dial("", 0)),
        Some(codec::Command::DialBound { request: 7, source: None, net_handle: 0, .. })
    ));
    assert!(codec::command(&make_dial("8.8.8.8", 0)).is_none());

    // Event 23 encodes PeerPaths cleanly.
    let ev = events::event(&Event::PeerPaths {
        paths: vec![PeerPath {
            channel: Usb,
            ip: "192.168.42.10".parse().unwrap(),
            prefix: 24,
            port: 50000,
        }],
    });
    assert_eq!(ev[0], codec::VERSION);
    assert_eq!(ev[1], 23);
    assert_eq!(ev[2], 1);
    assert_eq!(ev[3], Usb.id());
    assert_eq!(ev[4], 4);
}

#[test]
fn jni_pair_exchanges_encrypted_paths_and_emits_event_23() {
    let pair = Pair::new("jni-paths");
    connect(pair.a, pair.b);
    let cmd = encode_set_paths(&[(2, &[192, 168, 42, 7], 24, 51234)]);
    assert!(session::command(pair.a, &cmd));
    let ev = wait_for(pair.b, 23);
    assert_eq!(ev[0], 1);
    assert_eq!(ev[1], 2);
    assert_eq!(ev[2], 4);
    assert_eq!(&ev[3..7], &[192, 168, 42, 7]);
    assert_eq!(ev[7], 24);
    assert_eq!(u16::from_be_bytes([ev[8], ev[9]]), 51234);
}
