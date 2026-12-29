//! Even frames on every display, and none that is owed after a pause.

use std::time::{Duration, Instant};

use super::clock::{Beat, Clock, refreshes_per_frame};
use super::quality::Quality;

const MS: Duration = Duration::from_millis(1);

#[test]
fn a_display_gets_its_own_rate_or_a_whole_part_of_it() {
    let fps = |hz: u32| hz / refreshes_per_frame(hz * 1000);
    let shown = [59, 60, 75, 90, 99, 100, 120, 144, 165, 240, 360].map(fps);
    assert_eq!(shown, [59, 60, 75, 90, 99, 100, 120, 72, 82, 120, 120]);
    assert_eq!(refreshes_per_frame(121_900), 1, "a 120 Hz display that runs a little fast");
}

/// Frames a second, with a timer that is up to `late` milliseconds late.
fn run(mhz: u32, late: &[u64], extra: bool) -> (usize, Duration) {
    let start = Instant::now();
    let mut clock = Clock::new();
    clock.read(start, Some(mhz), None);
    let (mut now, mut frames, mut worst) = (start, 0, Duration::ZERO);
    while now < start + Duration::from_secs(10) {
        let due = now + clock.wait(now, 1);
        if extra {
            // Something else draws in between; the planned frame must not move.
            let between = now + (due - now) / 2;
            let again = between + clock.wait(between, 1);
            assert!(again.max(due) - again.min(due) <= MS);
        }
        let next = due + MS * late[frames % late.len()] as u32 / 2;
        worst = worst.max((next - now).abs_diff(clock.step()));
        (now, frames) = (next, frames + 1);
    }
    (frames / 10, worst)
}

#[test]
fn timer_errors_never_add_up() {
    for (mhz, fps) in [(60_000, 60), (90_000, 90), (120_000, 120), (144_000, 72), (165_000, 82), (240_000, 120)] {
        for extra in [false, true] {
            let (got, worst) = run(mhz, &[0, 2, 1, 2, 0], extra);
            assert!(got.abs_diff(fps) <= 1, "{mhz}: {got}");
            assert!(worst <= MS * 5 / 2, "{mhz}: {worst:?}");
        }
    }
}

#[test]
fn a_late_frame_skips_to_the_grid_and_a_pause_starts_anew() {
    let start = Instant::now();
    let mut clock = Clock::new();
    clock.read(start, Some(100_000), None);
    let first = start + clock.wait(start, 1);
    // 25 ms late: two slots are gone, the third is 5 ms away.
    assert_eq!(clock.wait(first + MS * 25, 1), MS * 5);
    clock.stop();
    assert_eq!(clock.wait(first + MS * 733, 1), MS * 10);
    assert_eq!(clock.wait(first + MS * 743, 2), MS * 20, "half the rate");
}

#[test]
fn frames_start_just_after_the_compositors_beat() {
    let start = Instant::now();
    let period = Duration::from_micros(16_683);
    let mut clock = Clock::new();
    clock.wait(start, 1);
    // Windows calls 59.94 Hz 59; the beat is exact.
    clock.read(start, Some(59_000), Some(Beat { at: start + MS * 3, period }));
    assert_eq!(clock.step(), period);
    let due = start + clock.wait(start, 1);
    let phase = (due - start).as_micros() % 16_683;
    assert!((4_200..=5_200).contains(&phase), "{phase}");
    // Another display's beat says nothing about this one.
    clock.read(start, Some(144_000), Some(Beat { at: start, period }));
    assert!(clock.step().abs_diff(Duration::from_micros(13_888)) < MS);
}

#[test]
fn strands_give_way_first_then_the_rate_and_both_come_back() {
    let step = MS * 8;
    let (mut quality, mut now) = (Quality::new(), Instant::now());
    let mut go = |quality: &mut Quality, work: Duration, late: Duration, frames: u32| {
        for _ in 0..frames {
            let gap = step * quality.every() + late;
            now += gap;
            quality.note(now, work, Some(gap), step);
        }
    };
    go(&mut quality, MS * 7, Duration::ZERO, 29);
    assert_eq!(quality.strands(), 64);
    go(&mut quality, MS * 7, Duration::ZERO, 1);
    assert_eq!((quality.strands(), quality.every()), (32, 1));
    // Quick work, but the frames arrive late: the graphics card is behind.
    go(&mut quality, MS, MS * 6, 60);
    assert_eq!((quality.strands(), quality.every()), (16, 2));
    // 20 s of calm for each step back up.
    go(&mut quality, MS, Duration::ZERO, 1_300);
    assert_eq!((quality.strands(), quality.every()), (16, 1));
    go(&mut quality, MS, Duration::ZERO, 5_100);
    assert_eq!((quality.strands(), quality.every()), (64, 1));
}
