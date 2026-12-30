use super::sim::{Link, MS, Sim};
use super::*;
use TransportChannel::{BluetoothRfcomm, Usb, WifiLan};

const MIB: u64 = 1 << 20;
const SECOND: u64 = 1_000 * MS;

fn wifi() -> Link {
    Link::new(WifiLan, 40_000_000, 3 * MS)
}

fn usb() -> Link {
    Link::new(Usb, 20_000_000, MS)
}

fn bluetooth() -> Link {
    Link::new(BluetoothRfcomm, 150_000, 15 * MS)
}

#[test]
fn bluetooth_takes_over_from_silent_wifi_within_450_ms() {
    let mut worst = 0;
    // Every phase of the engine's 20 ms tick and of the peer's keepalive.
    for phase in 0..100 {
        let ends = SECOND + phase * MS;
        let lost = Link { ends, ..wifi() };
        let report = Sim::run(48 * MIB, &[lost, bluetooth()]);
        worst = worst.max(report.gap(ends));
        assert_eq!(report.closed, [0]);
    }
    println!("longest gap {} ms", worst / MS);
    assert!(worst <= 450 * MS, "{} ms", worst / MS);
}

#[test]
fn bluetooth_takes_over_from_wifi_that_only_pings_within_450_ms() {
    let mut worst = 0;
    for phase in 0..100 {
        let mute = SECOND + phase * MS;
        let report = Sim::run(48 * MIB, &[Link { mute, ..wifi() }, bluetooth()]);
        worst = worst.max(report.gap(mute));
        // Pings keep it open only until the longest timeout.
        assert_eq!(report.closed, [0]);
    }
    println!("longest gap {} ms", worst / MS);
    assert!(worst <= 450 * MS, "{} ms", worst / MS);
}

#[test]
fn usb_goes_on_at_once_and_the_end_does_not_wait_for_a_silent_link() {
    let ends = SECOND;
    let lost = Link { ends, ..wifi() };
    let report = Sim::run(80 * MIB, &[lost, usb()]);
    assert!(report.gap(ends) <= 100 * MS);
    // What was stuck on Wi-Fi is copied, not kept until that link is closed.
    assert!(report.took < 4 * SECOND, "{} ms", report.took / MS);
    assert!(report.closed.is_empty());
}

#[test]
fn weak_wifi_stays_open_through_stalls() {
    for stall in [700, 1_000, 2_000, 3_000] {
        let stalls = (0..4).map(|i| {
            let from = (500 + i * 5_000) * MS;
            (from, from + stall * MS)
        });
        let weak = Link {
            stalls: stalls.collect(),
            ..Link::new(WifiLan, 3_500_000, 20 * MS)
        };
        let report = Sim::run(48 * MIB, &[weak]);
        assert!(report.closed.is_empty(), "closed after {stall} ms");
        assert_eq!(report.twice, 0);
        // The stalls themselves, the bytes, and little else.
        let bytes = 48 * MIB * 1_000 / 3_500 * 1_000;
        let best = bytes + 4 * stall * MS;
        println!("{stall} ms: {} of {} ms", report.took / MS, best / MS);
        assert!(report.took < best * 5 / 4);
    }
}

#[test]
fn a_dead_link_is_still_closed_in_time() {
    let ends = SECOND;
    let report = Sim::run(48 * MIB, &[Link { ends, ..wifi() }, bluetooth()]);
    assert_eq!(report.closed, [0]);
    let mut s = Scheduler::default();
    s.add_link(0, WifiLan, 0);
    assert!(s.dead(5 * SECOND).is_empty());
    assert_eq!(s.dead(5 * SECOND + 1), [0]);
}

#[test]
fn wifi_usb_and_bluetooth_add_up() {
    let size = 240 * MIB;
    let report = Sim::run(size, &[wifi(), usb(), bluetooth()]);
    // Most of what 150 kB/s can carry meanwhile, and no end that waits for it.
    let could = 150 * report.took / MS;
    assert!(report.delivered[2] > could / 2, "{} of {could}", report.delivered[2]);
    assert!(report.took < Sim::run(size, &[wifi(), usb()]).took + 100 * MS);
    let ideal = size * 1_000 / 60_000 * 1_000;
    println!("{} of {} ms", report.took / MS, ideal / MS);
    assert!(report.took < ideal * 100 / 85);
    assert!(report.twice <= size / 100);
}

#[test]
fn a_slow_link_does_not_hold_back_the_end() {
    let slow = Link::new(WifiLan, 400_000, 40 * MS);
    let alone = Sim::run(40 * MIB, &[usb()]).took;
    let both = Sim::run(40 * MIB, &[slow, usb()]).took;
    println!("alone {} ms, with {} ms", alone / MS, both / MS);
    assert!(both < alone + 100 * MS);
}

/// xorshift64*; the seed is the test case.
struct Random(u64);

impl Random {
    fn next(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) % below.max(1)
    }
}

/// Up to six links that join, stall and end; one fast link outlives them.
fn any_links(r: &mut Random) -> Vec<Link> {
    let mut links = Vec::new();
    for n in 0..1 + r.next(6) {
        let mut link = match r.next(5) {
            _ if n == 0 => Link::new(WifiLan, 1_000_000 + r.next(40_000_000), r.next(40) * MS),
            0 | 1 => Link::new(WifiLan, 300_000 + r.next(60_000_000), r.next(80) * MS),
            2 | 3 => Link::new(Usb, 2_000_000 + r.next(80_000_000), r.next(5) * MS),
            _ => Link::new(BluetoothRfcomm, 60_000 + r.next(150_000), r.next(60) * MS),
        };
        link.joins = r.next(2) * r.next(2_000) * MS;
        let mut from = link.joins;
        for _ in 0..r.next(4) {
            from += 1 + r.next(1_500) * MS;
            let to = from + r.next(3_500) * MS;
            link.stalls.push((from, to));
            from = to;
        }
        if n > 0 && r.next(2) == 0 {
            link.ends = link.joins + r.next(4_000) * MS;
        }
        links.push(link);
    }
    links
}

#[test]
fn ten_thousand_random_runs_lose_nothing() {
    const RUNS: u64 = 10_000;
    const THREADS: u64 = 8;
    let part = |first: u64| {
        let (mut sent, mut twice) = (0, 0);
        for seed in (first..RUNS).step_by(THREADS as usize) {
            let mut r = Random((seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let size = 1 + r.next(16 * MIB);
            let report = std::panic::catch_unwind(move || Sim::run(size, &any_links(&mut r)));
            let report = report.unwrap_or_else(|_| panic!("seed {seed}"));
            sent += size;
            twice += report.twice;
        }
        (sent, twice)
    };
    let (sent, twice) = std::thread::scope(|scope| {
        let parts: Vec<_> = (0..THREADS).map(|t| scope.spawn(move || part(t))).collect();
        let parts = parts.into_iter().map(|p| p.join().unwrap());
        parts.fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    });
    let share = twice as f64 * 100.0 / sent as f64;
    println!("{RUNS} runs, {} GiB, {share:.2} % twice", sent >> 30);
    assert!(share <= 1.0);
}
