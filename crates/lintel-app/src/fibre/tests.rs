//! Unit tests for `Light`: light, waves, breaks and cancels.

use super::pace::flow_from_bps;
use super::state::{Light, SEVERED_GAP_TARGET};
use super::tone::{LINKED, MOVING, SEVERED};
use crate::port::State;
use crate::scene::{Rect, Scene, View};

fn new_light() -> Light {
    let mut light = Light::new();
    light.set_reduced_motion(false);
    light
}

#[test]
fn active_speed_scaling_and_direction() {
    let mut light = new_light();
    let mut scene = Scene {
        state: State::Active,
        speed: [120_000_000, 1_000_000, 0, 50_000],
        level: [1.0, 1.0, 0.16, 1.0],
        ..Scene::default()
    };

    // Blueprint 1.3 flow formula checks.
    assert_eq!(flow_from_bps(0), 0.0);
    assert!((flow_from_bps(120_000_000) - 1.0).abs() < 1e-4);
    assert_eq!(flow_from_bps(50_000), 0.12); // clamped to 0.12 floor

    let before = light.uniforms().phase;
    assert!(light.step_dt(&scene, 720.0, 0.05));
    assert!(light.needs_frame());
    let moved: [f32; 4] = std::array::from_fn(|i| light.uniforms().phase[i] - before[i]);
    // 120 MB/s moves faster than 50 KB/s; idle bundle 2 does not move.
    assert!(moved[0] > moved[3] && moved[3] > 0.0);
    assert_eq!(moved[2], 0.0);
    assert_eq!(light.uniforms().rev, 0.0);

    // Receiving runs the same light from the device to here.
    scene.receiving = true;
    light.step_dt(&scene, 720.0, 0.05);
    assert_eq!(light.uniforms().rev, 1.0);
}

#[test]
fn severed_route_opens_gap_and_stops_pulses() {
    let mut light = new_light();
    let mut scene = Scene {
        state: State::Active,
        speed: [50_000_000, 20_000_000, 0, 0],
        level: [1.0, 1.0, 0.16, 0.16],
        ..Scene::default()
    };
    light.step_dt(&scene, 720.0, 0.016);

    // Sever USB (index 1) while Wi-Fi (index 0) keeps flowing.
    scene.state = State::Degraded;
    scene.severed[1] = true;
    for _ in 0..40 {
        light.step_dt(&scene, 720.0, 0.05);
    }
    assert!((light.uniforms().cut[1] - SEVERED_GAP_TARGET).abs() < 0.003);
    assert_eq!(light.uniforms().hot[1], 0.0);
    let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
    assert!(near(light.uniforms().ink[1], SEVERED) && near(light.uniforms().ink[0], MOVING));
    // Other bundles remain intact and Wi-Fi still flows.
    assert_eq!(light.uniforms().cut[0], 0.0);
    assert!(light.uniforms().hot[0] > 0.5);
}

#[test]
fn single_light_wave_decays_and_never_loops() {
    let mut light = new_light();
    let mut scene = Scene { view: View { tied: [true; 3], ..View::default() }, ..Scene::default() };
    assert!(!light.step_dt(&scene, 720.0, 0.016));

    // Trigger wave on bundle 0.
    scene.waves[0] = 1;
    assert!(light.step_dt(&scene, 720.0, 0.05));
    assert!(light.uniforms().wave[0] >= 0.0);
    assert!(light.uniforms().wave[1] < 0.0);

    // Advance past 1.20 s total wave lifetime; must stop and never loop.
    let mut steps = 0;
    while light.step_dt(&scene, 720.0, 0.05) {
        steps += 1;
        assert!(steps < 40, "wave must not loop");
    }
    assert!(light.uniforms().wave[0] < 0.0);
    assert!(!light.needs_frame());
    // 740 ms front plus its tail: about 1.2 s in all.
    assert!((1.0..1.3).contains(&(steps as f32 * 0.05)));
}

#[test]
fn a_cancel_flashes_red_and_heals() {
    let mut light = new_light();
    let mut scene = Scene { view: View { tied: [true; 3], ..View::default() }, ..Scene::default() };
    light.step_dt(&scene, 720.0, 0.016);
    assert_eq!(light.uniforms().ink, [LINKED; 4]);
    scene.cancels = 1;
    for _ in 0..16 {
        assert!(light.step_dt(&scene, 720.0, 0.05));
    }
    let u = light.uniforms();
    assert!(u.ink[0][0] > 0.9 && u.ink[0][1] < 0.6 && u.cut[0] > 0.3, "red, with a gap");
    let mut steps = 0;
    while light.step_dt(&scene, 720.0, 0.05) {
        steps += 1;
        assert!(steps < 80, "it must end");
    }
    assert_eq!((light.uniforms().ink, light.uniforms().cut), ([LINKED; 4], [0.0; 4]));
}

#[test]
fn reduced_motion_jumps_and_never_animates() {
    let mut light = Light::new();
    light.set_reduced_motion(true);
    let mut scene = Scene {
        state: State::Degraded,
        speed: [80_000_000, 0, 0, 0],
        severed: [false, true, false, false],
        waves: [1, 0, 0, 0],
        calm: Rect {
            x: 40.0,
            y: 420.0,
            width: 500.0,
            height: 80.0,
        },
        ..Scene::default()
    };
    assert!(!light.step_dt(&scene, 720.0, 0.05));
    assert!(!light.needs_frame() && !light.drifts());
    assert_eq!(light.uniforms().cut[1], SEVERED_GAP_TARGET);
    assert_eq!(light.uniforms().hot[0], 0.0);
    assert_eq!(light.uniforms().wave[0], -1.0);
    // Centre and half extents.
    assert_eq!(light.uniforms().calm, [290.0, 460.0, 250.0, 40.0]);

    // Right to left is the picture as it is; left to right mirrors it.
    assert!(light.uniforms().ltr);
    scene.rtl = true;
    light.step_dt(&scene, 720.0, 0.016);
    assert!(!light.uniforms().ltr);
}
