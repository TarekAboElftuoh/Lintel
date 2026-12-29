//! Unit tests for Row C `Light` state transitions and idle stillness.

use super::state::{Light, SEVERED_GAP_TARGET, flow_from_bps};
use crate::port::State;
use crate::scene::{Rect, Scene, View};

fn new_light() -> Light {
    let mut light = Light::new();
    light.set_reduced_motion(false);
    light
}

#[test]
fn idle_draws_zero_frames() {
    let mut light = new_light();
    let mut scene = Scene {
        view: View { lit: Some(0), devices: 4, ..View::default() },
        ..Scene::default()
    };
    assert!(!light.step_dt(&scene, 1100.0, 720.0, 0.016));
    assert!(!light.needs_frame());
    // Repeated idle ticks stay completely still.
    assert!(!light.step_dt(&scene, 1100.0, 720.0, 0.016));
    assert!(!light.needs_frame());
    // Idle chosen bundle is 100%, others 24% (blueprint 1.4).
    assert_eq!(light.uniforms().lit, [1.0, 0.24, 0.24, 0.24]);

    // Choosing another device moves the light there, then it is still again.
    scene.view.lit = Some(2);
    let mut steps = 0;
    while light.step_dt(&scene, 1100.0, 720.0, 0.05) {
        steps += 1;
        assert!(steps < 80, "a new choice must settle");
    }
    assert_eq!(light.uniforms().lit, [0.24, 0.24, 1.0, 0.24]);
    // With no device chosen, nothing is lit.
    scene.view.lit = None;
    while light.step_dt(&scene, 1100.0, 720.0, 0.05) {}
    assert_eq!(light.uniforms().lit, [0.24; 4]);
    // No device, no light, and no wave towards one either.
    scene.view.devices = 0;
    scene.waves = [1; 4];
    while light.step_dt(&scene, 1100.0, 720.0, 0.05) {}
    assert_eq!(light.uniforms().lit, [0.0; 4]);
    assert_eq!(light.uniforms().wave, [-1.0; 4]);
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
    assert!(light.step_dt(&scene, 1100.0, 720.0, 0.05));
    assert!(light.needs_frame());
    let moved: [f32; 4] = std::array::from_fn(|i| light.uniforms().phase[i] - before[i]);
    // 120 MB/s moves faster than 50 KB/s; idle bundle 2 does not move.
    assert!(moved[0] > moved[3] && moved[3] > 0.0);
    assert_eq!(moved[2], 0.0);
    assert_eq!(light.uniforms().rev, 0.0);

    // Receiving runs the same light from the device to here.
    scene.receiving = true;
    light.step_dt(&scene, 1100.0, 720.0, 0.05);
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
    light.step_dt(&scene, 1100.0, 720.0, 0.016);

    // Sever USB (index 1) while Wi-Fi (index 0) keeps flowing.
    scene.state = State::Degraded;
    scene.severed[1] = true;
    for _ in 0..40 {
        light.step_dt(&scene, 1100.0, 720.0, 0.05);
    }
    assert!((light.uniforms().cut[1] - SEVERED_GAP_TARGET).abs() < 0.003);
    assert_eq!(light.uniforms().hot[1], 0.0);
    assert_eq!(light.uniforms().bad, [0.0, 1.0, 0.0, 0.0]);
    // Other bundles remain intact and Wi-Fi still flows.
    assert_eq!(light.uniforms().cut[0], 0.0);
    assert!(light.uniforms().hot[0] > 0.5);
}

#[test]
fn single_light_wave_decays_and_never_loops() {
    let mut light = new_light();
    let mut scene = Scene { view: View { devices: 4, ..View::default() }, ..Scene::default() };
    assert!(!light.step_dt(&scene, 1100.0, 720.0, 0.016));

    // Trigger wave on bundle 0.
    scene.waves[0] = 1;
    assert!(light.step_dt(&scene, 1100.0, 720.0, 0.05));
    assert!(light.uniforms().wave[0] >= 0.0);
    assert!(light.uniforms().wave[1] < 0.0);

    // Advance past 1.20 s total wave lifetime; must stop and never loop.
    let mut steps = 0;
    while light.step_dt(&scene, 1100.0, 720.0, 0.05) {
        steps += 1;
        assert!(steps < 40, "wave must not loop");
    }
    assert!(light.uniforms().wave[0] < 0.0);
    assert!(!light.needs_frame());
    // 740 ms front plus its tail: about 1.2 s in all.
    assert!((1.0..1.3).contains(&(steps as f32 * 0.05)));
}

#[test]
fn drag_gather_converges_and_releases_to_idle() {
    let mut light = new_light();
    let mut scene = Scene { view: View { devices: 4, ..View::default() }, ..Scene::default() };
    light.step_dt(&scene, 1100.0, 720.0, 0.016);

    // Pointer enters with held file.
    scene.state = State::Held;
    scene.gather = Some((420.0, 310.0));
    assert!(light.step_dt(&scene, 1100.0, 720.0, 0.05));
    for _ in 0..40 {
        light.step_dt(&scene, 1100.0, 720.0, 0.05);
    }
    // A held file that rests is still too.
    assert!(!light.needs_frame());
    assert!(light.uniforms().pull[2] > 0.95);
    assert!((light.uniforms().pull[0] - 420.0).abs() < 1.0);

    // Drag leaves: releases at 8/s and returns to zero-frame stillness.
    scene.state = State::Idle;
    scene.gather = None;
    let mut steps = 0;
    while light.step_dt(&scene, 1100.0, 720.0, 0.05) {
        steps += 1;
        assert!(steps < 60, "gather release must settle");
    }
    assert_eq!(light.uniforms().pull[2], 0.0);
    assert!(!light.needs_frame());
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
        gather: Some((300.0, 200.0)),
        calm: Rect {
            x: 40.0,
            y: 420.0,
            width: 500.0,
            height: 80.0,
        },
        ..Scene::default()
    };
    assert!(!light.step_dt(&scene, 1100.0, 720.0, 0.05));
    assert!(!light.needs_frame());
    assert_eq!(light.uniforms().cut[1], SEVERED_GAP_TARGET);
    assert_eq!(light.uniforms().hot[0], 0.0);
    assert_eq!(light.uniforms().wave[0], -1.0);
    assert_eq!(light.uniforms().pull[2], 0.0);
    // Centre and half extents.
    assert_eq!(light.uniforms().calm, [290.0, 460.0, 250.0, 40.0]);

    // RTL moves the source from the left edge to the right one.
    scene.rtl = true;
    light.step_dt(&scene, 1100.0, 720.0, 0.016);
    assert!(light.uniforms().source[0] > 1100.0);
}
