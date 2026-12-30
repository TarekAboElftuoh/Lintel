//! Even frames on every display, and none that is owed after a pause.

use std::time::{Duration, Instant};

use super::clock::{Beat, Clock, ceilings_for, refreshes_per_frame};
use super::quality::Quality;

const MS: Duration = Duration::from_millis(1);

#[test]
fn a_display_gets_its_own_rate_or_a_whole_part_of_it() {
    let fps = |hz: u32| hz / refreshes_per_frame(hz * 1000, 120);
    let shown = [59, 60, 75, 90, 99, 100, 120, 144, 165, 240, 360].map(fps);
    assert_eq!(shown, [59, 60, 75, 90, 99, 100, 120, 72, 82, 120, 120]);
    assert_eq!(refreshes_per_frame(121_900, 120), 1, "a 120 Hz display that runs a little fast");
}

/// Frames a second, with a timer that is up to `late` milliseconds late.
fn run(mhz: u32, late: &[u64], extra: bool) -> (usize, Duration) {
    let start = Instant::now();
    let mut clock = Clock::new();
    clock.read(start, Some(mhz), None);
    let (mut now, mut frames, mut worst) = (start, 0, Duration::ZERO);
    while now < start + Duration::from_secs(10) {
        let due = now + clock.wait(now);
        if extra {
            // Something else draws in between; the planned frame must not move.
            let between = now + (due - now) / 2;
            let again = between + clock.wait(between);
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
    let first = start + clock.wait(start);
    // 25 ms late: two slots are gone, the third is 5 ms away.
    assert_eq!(clock.wait(first + MS * 25), MS * 5);
    clock.stop();
    assert_eq!(clock.wait(first + MS * 733), MS * 10);
    clock.limit(60);
    assert_eq!(clock.wait(first + MS * 743), MS * 20, "half the rate");
}

#[test]
fn frames_start_just_after_the_compositors_beat() {
    let start = Instant::now();
    let period = Duration::from_micros(16_683);
    let mut clock = Clock::new();
    clock.wait(start);
    // Windows calls 59.94 Hz 59; the beat is exact.
    clock.read(start, Some(59_000), Some(Beat { at: start + MS * 3, period }));
    assert_eq!(clock.step(), period);
    let due = start + clock.wait(start);
    let phase = (due - start).as_micros() % 16_683;
    assert!((4_200..=5_200).contains(&phase), "{phase}");
    // Another display's beat says nothing about this one.
    clock.read(start, Some(144_000), Some(Beat { at: start, period }));
    assert!(clock.step().abs_diff(Duration::from_micros(13_888)) < MS);
}

/// The rate that `quality` allows on a display.
fn fps(quality: &Quality, hz: u32) -> u32 {
    hz / refreshes_per_frame(hz * 1000, quality.ceiling())
}

#[test]
fn every_display_steps_down_through_its_own_rates() {
    let steps = |hz: u32| ceilings_for(hz * 1000).into_iter().map(|c| hz / refreshes_per_frame(hz * 1000, c)).collect::<Vec<_>>();
    assert_eq!(steps(60), [60, 30], "never 120 or 90 on a 60 Hz display");
    assert_eq!(steps(90), [90, 45, 30]);
    assert_eq!(steps(120), [120, 60, 30]);
    assert_eq!(steps(144), [72, 48, 28]);
    assert_eq!(steps(360), [120, 90, 60, 30]);
}

#[test]
fn strands_give_way_first_then_the_rate_and_both_come_back() {
    let (mut quality, mut now) = (Quality::new(), Instant::now());
    quality.on(120_000, false);
    let mut go = |quality: &mut Quality, work: Duration, late: Duration, frames: u32| {
        for _ in 0..frames {
            let step = Duration::from_secs(1) / fps(quality, 120);
            let gap = step + late;
            now += gap;
            quality.note(now, work, Some(gap), step);
        }
    };
    go(&mut quality, MS * 7, Duration::ZERO, 29);
    assert_eq!(quality.strands(), 64);
    go(&mut quality, MS * 7, Duration::ZERO, 1);
    assert_eq!((quality.strands(), fps(&quality, 120)), (32, 120));
    // Quick work, but the frames arrive late: the graphics card is behind.
    go(&mut quality, MS, MS * 6, 60);
    assert_eq!((quality.strands(), fps(&quality, 120)), (16, 60));
    go(&mut quality, MS, MS * 20, 60);
    assert_eq!((quality.strands(), fps(&quality, 120)), (16, 30), "and no lower");
    // 20 s of calm for each step back up.
    go(&mut quality, MS, Duration::ZERO, 610);
    assert_eq!((quality.strands(), fps(&quality, 120)), (16, 60));
    go(&mut quality, MS, Duration::ZERO, 1_210);
    assert_eq!((quality.strands(), fps(&quality, 120)), (16, 120));
    go(&mut quality, MS, Duration::ZERO, 4_900);
    assert_eq!((quality.strands(), fps(&quality, 120)), (64, 120));
}

#[test]
fn a_battery_holds_the_rate_at_sixty() {
    let mut quality = Quality::new();
    for (hz, plugged, battery) in [(60, 60, 60), (90, 90, 45), (120, 120, 60), (144, 72, 48), (360, 120, 60)] {
        quality.on(hz * 1000, false);
        assert_eq!(fps(&quality, hz), plugged, "{hz}");
        quality.on(hz * 1000, true);
        assert_eq!(fps(&quality, hz), battery, "{hz}");
    }
}
