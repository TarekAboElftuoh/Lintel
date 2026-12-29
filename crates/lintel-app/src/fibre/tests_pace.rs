//! Speed that comes in steps must look like something with weight.

use super::pace::{Beat, rush, spring};
use super::state::Light;
use crate::port::State;
use crate::scene::{Scene, View};

const STEP: f32 = 1.0 / 60.0;

fn sending(mbps: u64) -> Scene {
    Scene {
        state: State::Active,
        speed: [mbps * 1_000_000; 4],
        level: [1.0; 4],
        view: View { tied: [true, false, false], ..View::default() },
        ..Scene::default()
    }
}

/// How far packets move in each of the next frames.
fn moves(light: &mut Light, scene: &Scene, frames: usize) -> Vec<f32> {
    let go = |_| {
        let before = light.uniforms().phase[0];
        light.step_dt(scene, 720.0, STEP);
        light.uniforms().phase[0] - before
    };
    (0..frames).map(go).collect()
}

#[test]
fn packets_never_jump_from_one_speed_to_another() {
    let mut light = Light::new();
    let slow = moves(&mut light, &sending(1), 30)[29];
    let rise = moves(&mut light, &sending(120), 240);
    assert!(rise[0] < slow * 2.0, "{} after {slow}", rise[0]);
    assert!(rise.windows(2).all(|w| w[1] >= w[0] - 1e-5), "it only gets faster");
    assert!(rise[239] > slow * 7.0, "fast is far from slow: {} and {slow}", rise[239]);
}

#[test]
fn packets_coast_to_rest_and_the_frames_stop() {
    let mut light = Light::new();
    moves(&mut light, &sending(120), 60);
    let mut stalled = sending(0);
    stalled.state = State::Stalled;
    let fall = moves(&mut light, &stalled, 360);
    assert!(fall[0] > 0.0 && fall.windows(2).all(|w| w[1] <= w[0] + 1e-5));
    assert_eq!((fall[359], light.uniforms().flow, light.uniforms().rush), (0.0, [0.0; 4], [0.0; 4]));
    assert!(!light.needs_frame());
}

#[test]
fn speed_pulls_taut_and_a_cut_goes_limp() {
    let mut light = Light::new();
    let slack = |light: &mut Light, scene: &Scene| {
        moves(light, scene, 400);
        light.uniforms().slack
    };
    let slow = slack(&mut light, &sending(1))[0];
    let fast = slack(&mut light, &sending(120))[0];
    assert!(fast < 0.1 && slow > 0.3 && slow < 0.5, "{slow} {fast}");
    let mut cut = sending(120);
    cut.severed[1] = true;
    let now = slack(&mut light, &cut);
    assert!(now[1] > 0.8 && now[0] < 0.1, "only the cut one: {now:?}");
}

#[test]
fn slow_and_fast_are_two_regimes() {
    use super::pace::flow_from_bps;
    let at = |mbps: u64| rush(flow_from_bps(mbps * 1_000_000));
    assert_eq!((at(0), at(4), at(121)), (0.0, 0.0, 1.0));
    assert!(at(10) < 0.2 && (0.5..0.9).contains(&at(40)));
}

#[test]
fn the_spring_swings_past_once_and_rests() {
    let (mut value, mut speed, mut top, mut steps) = (0.0, 0.0, 0.0_f32, 0);
    while spring(&mut value, &mut speed, 1.0, STEP) {
        (top, steps) = (top.max(value), steps + 1);
        assert!(steps < 240);
    }
    assert!((1.02..1.25).contains(&top), "{top}");
    assert_eq!((value, speed), (1.0, 0.0));
}

#[test]
fn an_uneven_clock_is_smoothed_and_never_drifts() {
    let mut beat = Beat::default();
    let (mut real, mut shown, mut worst) = (0.0_f32, 0.0_f32, 0.0_f32);
    for i in 0..600 {
        let dt = if i % 2 == 0 { 0.0145 } else { 0.0187 };
        let even = beat.even(dt);
        real += dt;
        shown += even;
        if i > 60 {
            worst = worst.max((even - 0.0166).abs());
        }
    }
    assert!(worst < 0.0006, "{worst}");
    assert!((real - shown).abs() < 0.01, "{real} {shown}");
}

#[test]
fn a_new_pace_counts_from_its_first_frame() {
    let mut beat = Beat::default();
    for _ in 0..60 {
        beat.even(0.0333);
    }
    assert_eq!(beat.even(0.0167), 0.0167);
}

#[test]
fn the_progress_line_glides_and_never_runs_backwards() {
    let mut light = Light::new();
    let mut scene = sending(40);
    scene.progress = 0.3;
    moves(&mut light, &scene, 2);
    assert_eq!(light.rail(), 0.3);
    scene.progress = 0.5;
    moves(&mut light, &scene, 1);
    assert!((0.301..0.35).contains(&light.rail()), "{}", light.rail());
    moves(&mut light, &scene, 120);
    assert_eq!(light.rail(), 0.5);
    scene.progress = 0.0;
    moves(&mut light, &scene, 1);
    assert_eq!(light.rail(), 0.0);
}
