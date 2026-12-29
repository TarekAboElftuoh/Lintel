use lintel_proto::channel::{AEAD_TAG_LEN, MAX_PLAINTEXT, MAX_RECORD_LEN, RECORD_NONCE_LEN};
use lintel_proto::frame::HEADER_LEN;
use lintel_proto::message::{PREFACE_LEN, PROLOGUE_LEN};
use lintel_proto::{
    Frame, FrameHeader, FrameType, Pattern, Preface, Suite, TransportChannel, WireError,
    record_fits,
};

const LAN: TransportChannel = TransportChannel::WifiLan;

fn frame(kind: FrameType, offset: u64, body: &[u8]) -> Frame<'_> {
    let header = FrameHeader {
        kind,
        transfer: 0x0102_0304,
        file: 5,
        offset,
    };
    Frame { header, body }
}

fn encode(f: Frame<'_>) -> Vec<u8> {
    let mut out = Vec::new();
    f.encode(LAN, &mut out).unwrap();
    out
}

#[test]
fn header_layout_is_fixed_and_big_endian() {
    let bytes = encode(frame(FrameType::Range, 0x0A0B, b"hi"));
    let want = [
        6, 0, 1, 2, 3, 4, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0x0A, 0x0B, 0, 0, 0, 2, b'h', b'i',
    ];
    assert_eq!(bytes, want);
    assert_eq!(want.len(), HEADER_LEN + 2);
}

#[test]
fn every_type_round_trips_and_frames_concatenate() {
    let mut record = Vec::new();
    for &kind in FrameType::ALL {
        frame(kind, 7, b"body").encode(LAN, &mut record).unwrap();
    }
    let mut rest = record.as_slice();
    for &kind in FrameType::ALL {
        let (got, tail) = Frame::decode(rest, LAN).unwrap();
        assert_eq!(got, frame(kind, 7, b"body"));
        rest = tail;
    }
    assert!(rest.is_empty());
    assert_eq!(FrameType::ALL.len(), 14);
}

#[test]
fn every_truncation_is_rejected() {
    let bytes = encode(frame(FrameType::Ack, 0, b"abc"));
    for cut in 0..bytes.len() {
        let got = Frame::decode(&bytes[..cut], LAN);
        assert!(matches!(got, Err(WireError::Truncated { .. })), "{cut}");
    }
}

#[test]
fn rejects_bad_type_flags_length_and_overflow() {
    let good = encode(frame(FrameType::Ping, 0, b""));
    let with = |at: usize, patch: &[u8]| {
        let mut bytes = good.clone();
        bytes[at..at + patch.len()].copy_from_slice(patch);
        Frame::decode(&bytes, LAN).map(|_| ())
    };
    assert_eq!(with(0, &[0]), Err(WireError::BadType(0)));
    assert_eq!(with(0, &[15]), Err(WireError::BadType(15)));
    assert_eq!(with(1, &[1]), Err(WireError::BadFlags(1)));
    let too_big = WireError::BodyTooLarge {
        len: u32::MAX as usize,
        max: LAN.max_body(),
    };
    assert_eq!(with(18, &[0xFF; 4]), Err(too_big));
    let mut overflow = encode(frame(FrameType::Range, 0, b"x"));
    overflow[10..18].fill(0xFF);
    let got = Frame::decode(&overflow, LAN).map(|_| ());
    assert_eq!(got, Err(WireError::OffsetOverflow));
}

#[test]
fn channel_limits_apply_both_ways() {
    let bt = TransportChannel::BluetoothRfcomm;
    assert_eq!(MAX_PLAINTEXT, MAX_RECORD_LEN - RECORD_NONCE_LEN - AEAD_TAG_LEN);
    assert_eq!(MAX_PLAINTEXT, 65_511);
    assert_eq!(bt.max_body(), 8170);
    assert_eq!(LAN.max_body(), 65_489);
    assert_eq!(LAN.max_plaintext(), MAX_PLAINTEXT);
    let body = vec![0u8; LAN.max_body() + 1];
    let mut out = Vec::new();
    for ch in TransportChannel::ALL {
        let max = ch.max_body();
        let fits = frame(FrameType::Range, 0, &body[..max]);
        out.clear();
        assert!(fits.encode(ch, &mut out).is_ok());
        out.clear();
        let over = frame(FrameType::Range, 0, &body[..max + 1]).encode(ch, &mut out);
        assert!(matches!(over, Err(WireError::BodyTooLarge { .. })));
        assert!(out.is_empty());
        assert_eq!(TransportChannel::try_from(ch.id()), Ok(ch));
    }
    let big = encode(frame(FrameType::Range, 0, &body[..9000]));
    assert!(Frame::decode(&big, bt).is_err());
    assert_eq!(TransportChannel::try_from(0), Err(WireError::BadChannel(0)));
}

#[test]
fn batched_frames_enforce_record_plaintext_ceiling() {
    let bt = TransportChannel::BluetoothRfcomm;
    let half = vec![0u8; bt.max_plaintext() / 2];
    let mut out = Vec::new();
    assert!(record_fits(out.len(), half.len(), bt));
    frame(FrameType::Range, 0, &half).encode(bt, &mut out).unwrap();
    let after_first = out.len();
    assert!(!record_fits(after_first, half.len(), bt));
    let err = frame(FrameType::Range, 0, &half).encode(bt, &mut out);
    assert!(matches!(err, Err(WireError::RecordTooLarge { .. })));
    assert_eq!(out.len(), after_first, "failed encode must not mutate out");
}

#[test]
fn preface_round_trips_builds_prologue_and_rejects() {
    let p = Preface {
        pattern: Pattern::Ik,
        offered_suites: Suite::ALL_MASK,
        suite: Suite::ChaChaPoly,
        channel_type: TransportChannel::WifiLan.id(),
        session_id: [9; 16],
    };
    let good = p.encode();
    assert_eq!(good.len(), PREFACE_LEN);
    assert_eq!(good[..4], [0x89, 0x58, 0x46, 0x32]);
    assert_eq!(Preface::decode(&good), Ok(p));

    // Canonical prologue: b"Lintel-v2" || encode()
    let pro = p.prologue();
    assert_eq!(pro.len(), PROLOGUE_LEN);
    assert_eq!(&pro[..9], b"Lintel-v2");
    assert_eq!(&pro[9..], &good);
    assert_eq!(&pro[13..20], &[2, 3, 0, 3, 2, 1, 0]);

    let with = |at: usize, v: u8| {
        let mut b = good;
        b[at] = v;
        Preface::decode(&b)
    };
    assert_eq!(with(0, 0), Err(WireError::BadMagic));
    assert_eq!(with(4, 1), Err(WireError::BadVersion(1)));
    assert_eq!(with(5, 0), Err(WireError::BadPattern(0)));
    assert_eq!(with(7, 0), Err(WireError::BadOfferedSuites(0)));
    assert_eq!(with(7, 0b111), Err(WireError::BadOfferedSuites(0b111)));
    // Offered only AesGcm (0b01) while selected ChaChaPoly (2).
    assert_eq!(with(7, 0b01), Err(WireError::BadOfferedSuites(0b01)));
    assert_eq!(with(8, 0), Err(WireError::BadSuite(0)));
    assert_eq!(with(9, 0), Err(WireError::BadChannel(0)));
    assert_eq!(with(10, 1), Err(WireError::BadFlags(1)));
    assert!(matches!(
        Preface::decode(&good[..PREFACE_LEN - 1]),
        Err(WireError::Truncated { .. })
    ));
    let mut trailing = good.to_vec();
    trailing.push(0);
    assert_eq!(
        Preface::decode(&trailing),
        Err(WireError::TrailingBytes { extra: 1 })
    );
}

#[test]
fn legacy_turb_is_refused() {
    for input in [&b"TURB"[..], b"TURB\0\0\0\x02{}"] {
        assert_eq!(Preface::decode(input), Err(WireError::LegacyPeer));
    }
}

#[test]
fn frame_debug_hides_the_body() {
    let f = frame(FrameType::Clip, 0, b"secret text");
    assert!(!format!("{f:?}").contains("115, 101"));
    assert!(format!("{f:?}").contains("body_len: 11"));
}
