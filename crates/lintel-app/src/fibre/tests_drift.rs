//! Drift, catch, hand-over and release of the bundles.

use super::state::{FREE_LIGHT, Light, UNCHOSEN_LIGHT};
use crate::port::State;
use crate::scene::{Scene, View};

const STEP: f32 = 0.05;

fn step(light: &mut Light, scene: &Scene) -> bool {
    light.step_dt(scene, 720.0, STEP)
}

/// Steps until every transition is over; returns the seconds it took.
fn settle(light: &mut Light, scene: &Scene) -> f32 {
    let mut steps = 0;
    while step(light, scene) {
        steps += 1;
        assert!(steps < 120, "a transition must end");
    }
    steps as f32 * STEP
}

fn stage(tied: [bool; 3], lit: Option<usize>) -> Scene {
    let nodes = [[230.0, 200.0], [285.0, 330.0], [260.0, 460.0]];
    Scene { view: View { nodes, tied, lit, ..View::default() }, ..Scene::default() }
}

#[test]
fn with_no_device_every_bundle_drifts_slowly() {
    let (mut light, scene) = (Light::new(), stage([false; 3], None));
    assert!(!step(&mut light, &scene), "drift alone is not a transition");
    assert!(light.drifts() && !light.needs_frame());
    let before = (light.uniforms().tau, light.uniforms().phase);
    step(&mut light, &scene);
    let u = light.uniforms();
    assert!(u.tau > before.0);
    // Light does not travel: no bytes move.
    assert_eq!(u.phase, before.1);
    assert_eq!((u.free, u.lit, u.wave), ([1.0; 4], [FREE_LIGHT; 4], [-1.0; 4]));
}

#[test]
fn the_first_device_catches_every_bundle() {
    let (mut light, mut scene) = (Light::new(), stage([false; 3], None));
    step(&mut light, &scene);
    scene.view.tied[0] = true;
    scene.view.lit = Some(0);
    assert!(step(&mut light, &scene));
    let u = light.uniforms();
    assert!(u.free.iter().all(|free| (0.9..1.0).contains(free)), "no jump");
    assert_eq!(u.ends, [[230.0, 200.0]; 4]);
    // The catch and its one wave.
    assert!((3.0..4.6).contains(&settle(&mut light, &scene)));
    let u = light.uniforms();
    assert_eq!((u.free, u.lit), ([0.0; 4], [1.0; 4]));
    assert!(light.drifts() && !light.needs_frame(), "attached, and still alive");
}

#[test]
fn a_second_device_takes_its_share_without_a_jump() {
    let (mut light, mut scene) = (Light::new(), stage([true, false, false], Some(0)));
    step(&mut light, &scene);
    scene.view.tied[1] = true;
    step(&mut light, &scene);
    let ends = light.uniforms().ends;
    assert_eq!((ends[0], ends[2]), ([230.0, 200.0], [230.0, 200.0]));
    assert!((200.0..240.0).contains(&ends[1][1]), "still close to the first: {ends:?}");
    settle(&mut light, &scene);
    let u = light.uniforms();
    assert_eq!((u.ends[1], u.ends[3]), ([285.0, 330.0], [285.0, 330.0]));
    assert_eq!((u.lit, u.free), ([1.0, UNCHOSEN_LIGHT, 1.0, UNCHOSEN_LIGHT], [0.0; 4]));

    // A transfer gathers all four on its own device, a hair apart.
    scene.state = State::Active;
    scene.level = [1.0; 4];
    scene.view.peer = 1;
    settle(&mut light, &scene);
    let u = light.uniforms();
    assert_eq!(u.ends.map(|end| end[0]), [285.0; 4]);
    assert_eq!((u.ends[0][1], u.ends[3][1]), (325.5, 334.5));
    assert!(u.slack.iter().all(|slack| *slack < 0.5), "moving bytes pull the bundle taut");
}

#[test]
fn losing_the_device_lets_go_tip_first() {
    let (mut light, mut scene) = (Light::new(), stage([true, false, false], Some(0)));
    step(&mut light, &scene);
    scene.view.tied = [false; 3];
    step(&mut light, &scene);
    let u = light.uniforms();
    assert!(u.free[0] > 0.0 && u.free[0] < 0.1);
    assert_eq!((u.leave, u.ends[0]), ([1.0; 4], [230.0, 200.0]));
    settle(&mut light, &scene);
    assert_eq!(light.uniforms().free, [1.0; 4]);
}

#[test]
fn reduced_motion_is_scattered_or_attached_but_never_moving() {
    let (mut light, mut scene) = (Light::new(), stage([false; 3], None));
    light.set_reduced_motion(true);
    for (tied, free) in [(false, 1.0), (true, 0.0), (false, 1.0)] {
        scene.view.tied[0] = tied;
        assert!(!step(&mut light, &scene));
        assert!(!light.needs_frame() && !light.drifts());
        let u = light.uniforms();
        assert_eq!((u.free, u.tau, u.wave), ([free; 4], 0.0, [-1.0; 4]));
    }
}
