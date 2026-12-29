use super::*;
use TransportChannel::{BluetoothRfcomm, Usb, WifiLan};

fn span(len: u64) -> Span {
    Span {
        transfer: 1,
        file: 0,
        offset: 0,
        len,
    }
}

fn scheduler(kinds: &[TransportChannel]) -> Scheduler {
    let mut s = Scheduler::default();
    for (id, kind) in kinds.iter().enumerate() {
        s.add_link(id as LinkId, *kind, 0);
        s.grant(id as LinkId, 8 << 20).unwrap();
    }
    s
}

#[test]
fn bluetooth_carries_no_data_while_a_faster_link_lives() {
    let mut s = scheduler(&[WifiLan, BluetoothRfcomm]);
    s.push(span(1 << 30));
    assert!(s.pull(1, 0).is_none(), "whatever the backlog");
    assert!(s.pull(0, 0).is_some());
    s.remove_link(0);
    assert!(s.pull(1, 0).is_some());

    let mut alone = scheduler(&[BluetoothRfcomm]);
    alone.push(span(1 << 20));
    assert_eq!(alone.pull(0, 0).unwrap().len, 8_170);
}

#[test]
fn an_unsent_span_returns_its_credit() {
    let mut s = Scheduler::default();
    s.add_link(0, Usb, 0);
    s.grant(0, UNIT).unwrap();
    for _ in 0..100 {
        s.push(span(UNIT));
        let pulled = s.pull(0, 0).expect("credit leaked");
        s.refund(0, pulled);
    }
    assert_eq!(s.remove_link(0), 0);
}

#[test]
fn a_paused_transfer_does_not_block_the_next() {
    let mut s = scheduler(&[Usb]);
    s.push(span(100));
    s.push(Span {
        transfer: 2,
        ..span(100)
    });
    s.pause(1, true);
    assert_eq!(s.pull(0, 0).unwrap().transfer, 2);
    assert!(s.pull(0, 0).is_none());
    s.pause(1, false);
    assert_eq!(s.pull(0, 0).unwrap().transfer, 1);
}

#[test]
fn only_in_flight_bytes_count_as_delivered() {
    let mut s = scheduler(&[Usb]);
    s.push(span(UNIT));
    let a = s.pull(0, 0).unwrap();
    s.acked(a, 1);
    s.acked(a, 2);
    assert_eq!(s.delivered(0), a.len);
}

#[test]
fn a_dead_link_requeues_unacknowledged_spans() {
    let mut s = scheduler(&[WifiLan, Usb]);
    s.push(span(4 * UNIT));
    let a = s.pull(0, 0).unwrap();
    let b = s.pull(1, 0).unwrap();
    s.acked(b, 1);
    assert_eq!(s.remove_link(0), a.len);
    assert_eq!(s.pull(1, 2), Some(a));
}

#[test]
fn credit_bounds_what_a_link_pulls() {
    let mut s = Scheduler::default();
    s.add_link(0, Usb, 0);
    s.push(span(UNIT));
    assert!(s.pull(0, 0).is_none(), "initial credit is zero");
    s.grant(0, 100).unwrap();
    assert_eq!(s.pull(0, 0).unwrap().len, 100);
    assert!(s.pull(0, 0).is_none());
    assert!(s.grant(0, 99).is_err());
    assert_eq!(s.dead(500_000_000), Vec::<LinkId>::new());
    assert_eq!(s.dead(2_000_000_000), vec![0]);
}

#[test]
fn a_growing_round_trip_shrinks_the_window() {
    const MS: u64 = 1_000_000;
    let mut s = scheduler(&[WifiLan]);
    s.push(span(64 * UNIT));
    let quick = s.pull(0, 0).unwrap();
    s.acked(quick, MS);
    let before = s.lanes[&0].congestion.window();
    let slow = s.pull(0, MS).unwrap();
    s.acked(slow, 900 * MS);
    assert_eq!(s.lanes[&0].congestion.window(), before / 2);
}
