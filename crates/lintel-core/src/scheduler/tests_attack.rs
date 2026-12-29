//! A peer that talks without taking data, or confirms it in crumbs.

use super::lane::{MAX_SPANS, SECOND};
use super::*;
use crate::pacer::{Congestion, UNIT};
use TransportChannel::{BluetoothRfcomm, Usb, WifiLan};

const MS: u64 = SECOND / 1_000;
const MIB: u64 = 1 << 20;

fn span(offset: u64, len: u64) -> Span {
    Span {
        transfer: 1,
        file: 0,
        offset,
        len,
    }
}

/// Links with plenty of credit and a grown window.
fn scheduler(kinds: &[TransportChannel]) -> Scheduler {
    let mut s = Scheduler::default();
    for (id, kind) in kinds.iter().enumerate() {
        let id = id as LinkId;
        s.add_link(id, *kind, 0);
        s.grant(id, 64 * MIB).unwrap();
        if *kind != BluetoothRfcomm {
            let mut wide = Congestion::new(*kind);
            (0..20_000).for_each(|_| wide.on_ack(UNIT));
            s.lanes.get_mut(&id).unwrap().congestion = wide;
        }
    }
    s
}

/// The peer pings `link` every 100 ms from `from` to `to`.
fn pings(s: &mut Scheduler, link: LinkId, from: u64, to: u64) {
    for at in (from..=to).step_by(100 * MS as usize) {
        s.heard(link, at);
        s.mark_silent(at, |_| false);
    }
}

#[test]
fn a_peer_that_only_pings_neither_holds_bytes_nor_locks_out_bluetooth() {
    let mut s = scheduler(&[WifiLan, BluetoothRfcomm]);
    s.push(span(0, 6 * MIB));
    let taken: u64 = std::iter::from_fn(|| s.pull(0, 0)).map(|x| x.len).sum();
    assert_eq!(taken, 6 * MIB);
    pings(&mut s, 0, 0, 900 * MS);
    s.heard(1, 900 * MS);
    assert!(!s.is_suspect(0), "a new link has a second to answer");
    pings(&mut s, 0, SECOND, 1_200 * MS);
    assert!(s.is_suspect(0), "pings are not progress");
    s.heard(1, 1_200 * MS);
    assert!(s.pull(1, 1_200 * MS).is_some(), "Bluetooth is let in");
    // Past a second the bytes count as lost: all of them, not the 4 MiB budget.
    let mut copied = 0;
    for at in (1_300..25_000).map(|t| t * MS) {
        s.heard(1, at);
        while let Some(c) = s.pull(1, at) {
            copied += c.len;
            s.acked(1, c, at);
        }
    }
    assert_eq!(
        copied + 8_170,
        6 * MIB,
        "nothing is left to the silent lane"
    );
}

#[test]
fn a_measured_link_stalls_after_300_ms_and_its_next_ack_revives_it() {
    let mut s = scheduler(&[WifiLan]);
    s.push(span(0, 64 * MIB));
    let sent: Vec<Span> = (0..8).filter_map(|_| s.pull(0, 0)).collect();
    s.acked(0, sent[0], 100 * MS);
    s.acked(0, sent[1], 110 * MS);
    let lane = s.lanes.get_mut(&0).unwrap();
    (lane.rate, lane.measured) = (40e6, true);
    pings(&mut s, 0, 110 * MS, 410 * MS);
    assert!(!s.is_suspect(0));
    pings(&mut s, 0, 510 * MS, 610 * MS);
    assert!(s.is_suspect(0));
    s.acked(0, sent[2], 620 * MS);
    assert!(!s.is_suspect(0));
    assert!(s.pull(0, 620 * MS).is_some());
}

#[test]
fn a_link_that_never_confirms_is_closed_within_30_seconds() {
    let mut s = scheduler(&[WifiLan]);
    s.push(span(0, MIB));
    s.pull(0, 0).unwrap();
    pings(&mut s, 0, 0, 30 * SECOND);
    assert!(s.dead(30 * SECOND).is_empty());
    assert_eq!(s.dead(30 * SECOND + MS), [0]);
}

#[test]
fn nothing_a_peer_says_stretches_a_timeout_past_30_seconds() {
    let mut s = scheduler(&[WifiLan]);
    s.set_cadence(0, u32::MAX);
    s.push(span(0, 64 * MIB));
    let sent = s.pull(0, 0).unwrap();
    // It sits on the ACK for an hour, then leaves the link quiet.
    s.acked(0, sent, 3_600 * SECOND);
    let lane = s.lanes.get_mut(&0).unwrap();
    assert!(lane.srtt <= 5 * SECOND);
    lane.rate = 1.0;
    lane.srtt = u64::MAX;
    lane.last_rx = 0;
    assert_eq!(s.dead(30 * SECOND + 1), [0]);
}

#[test]
fn clocks_at_their_limit_do_not_overflow() {
    let mut s = scheduler(&[WifiLan]);
    s.push(span(0, 4 * UNIT));
    let sent = s.pull(0, 0).unwrap();
    let lane = s.lanes.get_mut(&0).unwrap();
    (lane.srtt, lane.min_rtt) = (u64::MAX, u64::MAX - 1);
    s.heard(0, u64::MAX);
    s.mark_silent(u64::MAX, |_| false);
    s.acked(0, sent, u64::MAX);
    s.dead(u64::MAX);
}

#[test]
fn credit_in_drops_cannot_fill_memory_with_spans() {
    let mut s = Scheduler::default();
    s.add_link(0, Usb, 0);
    s.push(span(0, MIB));
    for granted in 1..=100_000 {
        s.grant(0, granted).unwrap();
        s.pull(0, 0);
    }
    assert_eq!(s.lanes[&0].inflight.len(), MAX_SPANS);
}

#[test]
fn acks_in_crumbs_cannot_split_the_queues_without_end() {
    let mut s = scheduler(&[WifiLan]);
    s.push(span(0, 64 * MIB));
    while s.pull(0, 0).is_some() {}
    for i in 0..5_000 {
        s.acked(0, span(2 * i + 1, 1), 0);
    }
    assert_eq!(s.lanes[&0].inflight.len(), MAX_SPANS);
    // The same against bytes still queued.
    let queued = 32 * MIB;
    for i in 0..5_000 {
        s.acked(0, span(queued + 2 * i + 1, 1), 0);
    }
    assert!(s.pending.len() <= 4096);
    assert!(
        !s.acked(0, span(queued + 10_001, 1), 0),
        "refused, kept whole"
    );
    // Nothing was lost on the way.
    let back = s.remove_link(0);
    assert!(back > 0 && s.pending.iter().map(|p| p.len).sum::<u64>() >= 64 * MIB - 10_000);
}

#[test]
fn a_queue_far_older_than_its_rate_explains_is_late() {
    let mut s = scheduler(&[Usb, WifiLan]);
    s.push(span(0, 4 * UNIT));
    while s.pull(0, 0).is_some() {}
    assert!(s.pull(1, 500 * MS).is_none(), "USB says it is nearly done");
    assert!(s.pull(1, 1_100 * MS).is_some(), "it has said so too long");
}

#[test]
fn a_link_that_slows_down_learns_it_and_stops_flapping() {
    let mut s = scheduler(&[WifiLan]);
    let lane = s.lanes.get_mut(&0).unwrap();
    (lane.rate, lane.measured) = (10e6, true);
    s.push(span(0, 64 * MIB));
    // Each unit now takes 600 ms, far more than the old rate promises.
    let (mut now, mut flaps) = (0, 0);
    let mut flying = std::collections::VecDeque::new();
    for round in 0..20 {
        flying.extend(std::iter::from_fn(|| s.pull(0, now)));
        pings(&mut s, 0, now + 100 * MS, now + 600 * MS);
        now += 600 * MS;
        flaps += u32::from(round >= 10 && s.is_suspect(0));
        s.acked(0, flying.pop_front().unwrap(), now);
    }
    assert!(s.lanes[&0].rate < 1e6, "{}", s.lanes[&0].rate);
    assert_eq!(flaps, 0);
}
