use super::*;
use crate::pacer::UNIT;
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
fn bluetooth_helps_a_healthy_link_only_with_a_backlog() {
    let mut s = scheduler(&[WifiLan, BluetoothRfcomm]);
    s.push(span(rescue::BACKLOG));
    assert!(s.pull(1, 0).is_some());
    assert!(s.pull(1, 0).is_none(), "one unit less is too little");
    assert!(s.pull(0, 0).is_some());
}

#[test]
fn bluetooth_takes_small_work_only_while_no_faster_link_is_healthy() {
    let mut s = scheduler(&[WifiLan, BluetoothRfcomm]);
    s.push(span(4 << 20));
    assert!(s.pull(1, 0).is_none());
    assert!(s.pull(0, 0).is_some());
    // Silent is enough: the fast link need not be closed first.
    const MS: u64 = 1_000_000;
    s.heard(1, 290 * MS);
    assert!(!s.mark_silent(300 * MS, |_| false));
    assert!(!s.mark_silent(301 * MS, |_| true), "records wait for us");
    assert!(s.mark_silent(301 * MS, |_| false));
    assert!(s.pull(0, 301 * MS).is_none());
    assert!(s.pull(1, 301 * MS).is_some());
    s.heard(0, 400 * MS);
    assert!(s.pull(1, 400 * MS).is_none(), "the fast link is back");
    assert!(s.pull(0, 400 * MS).is_some());
    s.remove_link(0);
    assert!(s.pull(1, 400 * MS).is_some());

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
    s.acked(0, a, 1);
    s.acked(0, a, 2);
    assert_eq!(s.delivered(0), a.len);
}

#[test]
fn a_dead_link_requeues_unacknowledged_spans() {
    let mut s = scheduler(&[WifiLan, Usb]);
    s.push(span(4 * UNIT));
    let a = s.pull(0, 0).unwrap();
    let b = s.pull(1, 0).unwrap();
    s.acked(1, b, 1);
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
    assert_eq!(s.dead(2_000_000_000), Vec::<LinkId>::new());
    assert_eq!(s.dead(6_000_000_000), vec![0]);
}

#[test]
fn a_growing_round_trip_shrinks_the_window() {
    const MS: u64 = 1_000_000;
    let mut s = scheduler(&[WifiLan]);
    s.push(span(64 * UNIT));
    let quick = s.pull(0, 0).unwrap();
    s.acked(0, quick, MS);
    let before = s.lanes[&0].congestion.window();
    let slow = s.pull(0, MS).unwrap();
    s.acked(0, slow, 900 * MS);
    assert_eq!(s.lanes[&0].congestion.window(), before / 2);
}

#[test]
fn a_copy_is_credited_once_and_requeued_only_without_a_holder() {
    const MS: u64 = 1_000_000;
    let mut s = scheduler(&[Usb, WifiLan]);
    s.push(span(1_000));
    let sent = s.pull(0, 0).unwrap();
    assert!(s.pull(1, 0).is_none(), "USB is on it");
    s.heard(1, 300 * MS);
    s.mark_silent(301 * MS, |_| false);
    assert_eq!(s.pull(1, 301 * MS), Some(sent), "copied");
    assert!(s.pull(1, 301 * MS).is_none(), "once");
    assert_eq!(s.remove_link(0), 0, "Wi-Fi still has it");
    s.acked(1, sent, 302 * MS);
    assert_eq!(s.delivered(1), 1_000);
    assert_eq!(s.remove_link(1), 0);
}

#[test]
fn copies_stay_within_their_budget_until_the_bytes_count_as_lost() {
    const MS: u64 = 1_000_000;
    let mut s = scheduler(&[Usb, WifiLan]);
    s.lanes.get_mut(&0).unwrap().congestion = wide();
    s.lanes.get_mut(&1).unwrap().congestion = wide();
    s.push(span(8 << 20));
    while s.pull(0, 0).is_some() {}
    s.heard(1, 500 * MS);
    s.mark_silent(500 * MS, |_| false);
    let copy = |s: &mut Scheduler, now| std::iter::from_fn(|| s.pull(1, now)).map(|c| c.len).sum();
    let first: u64 = copy(&mut s, 500 * MS);
    assert!((4 << 20) - UNIT < first && first <= 4 << 20);
    let rest: u64 = copy(&mut s, 1_001 * MS);
    assert_eq!(first + rest, 8 << 20);
}

/// A window that has grown to its limit.
fn wide() -> crate::pacer::Congestion {
    let mut c = crate::pacer::Congestion::new(Usb);
    for _ in 0..20_000 {
        c.on_ack(UNIT);
    }
    c
}

/// Tiny files once measured Wi-Fi slower than Bluetooth, and then neither moved.
#[test]
fn a_link_with_little_to_do_is_not_called_slow() {
    const MS: u64 = 1_000_000;
    let mut s = scheduler(&[WifiLan, BluetoothRfcomm]);
    let prior = s.lanes[&0].rate;
    for i in 0..50 {
        s.push(span(10));
        let sent = s.pull(0, i * 200 * MS).unwrap();
        assert!(s.pull(0, i * 200 * MS).is_none());
        s.acked(0, sent, (i * 200 + 150) * MS);
    }
    assert_eq!(s.lanes[&0].rate, prior);
    s.lanes.get_mut(&0).unwrap().rate = 1_000.0;
    s.push(span(10));
    assert!(s.pull(1, 0).is_none());
    assert!(s.pull(0, 0).is_some(), "nobody else may take it");
}
