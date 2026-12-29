//! Unit tests for `scene.rs`: who holds which bundle, and what starts light.

use super::*;
use crate::port::{MockPort, UiPort};

#[test]
fn waves_follow_causes_only() {
    let mut scene = Scene::default();
    let show = |scene: &mut Scene, state| {
        scene.update(&MockPort::in_state(state).snapshot(), true);
        scene.waves
    };
    assert_eq!(show(&mut scene, State::Active), [0; 4]);
    assert_eq!(show(&mut scene, State::Degraded), [0; 4]);
    // Only the bundles of the restored route (USB).
    assert_eq!(show(&mut scene, State::Active), [0, 1, 0, 1]);
    assert_eq!(show(&mut scene, State::Done), [1, 2, 1, 2]);
    assert_eq!(show(&mut scene, State::Done), [1, 2, 1, 2]);
}

#[test]
fn bundles_share_the_real_routes_and_devices() {
    let mut scene = Scene::default();
    // The mock holds Wi-Fi and USB links only: they take turns.
    scene.update(&MockPort::in_state(State::Degraded).snapshot(), true);
    assert_eq!(scene.severed, [false, true, false, true]);
    assert_eq!(scene.speed, [96_000_000, 0, 96_000_000, 0]);
    assert_eq!([0, 1, 2, 3].map(|i| scene.holder(i)), [Some(0); 4]);

    scene.update(&MockPort::in_state(State::Idle).snapshot(), true);
    assert!((0..4).all(|i| !scene.carries(i)));
    // The first device gets every fibre, wherever it is; more share them.
    scene.view.tied = [false, true, false];
    assert_eq!([0, 1, 2, 3].map(|i| scene.holder(i)), [Some(1); 4]);
    scene.view.tied = [true, false, true];
    assert_eq!([0, 1, 2, 3].map(|i| scene.holder(i)), [Some(0), Some(2), Some(0), Some(2)]);
}

#[test]
fn a_device_that_left_after_the_transfer_is_let_go() {
    let mut scene = Scene::default();
    for state in [State::Done, State::Failed] {
        scene.update(&MockPort::in_state(state).snapshot(), true);
        scene.view.tied = [true, false, false];
        assert_eq!(scene.holder(3), Some(0));
        scene.view.tied = [false; 3];
        assert_eq!(scene.holder(3), None);
    }
}

#[test]
fn a_lost_route_is_forgotten_with_its_transfer() {
    use crate::port::{Channel, PortEvent};
    for (end, over) in [(PortEvent::TransferComplete, State::Done), (PortEvent::TransferFailed { code: 1 }, State::Idle)] {
        let (mut model, mut scene) = (MockPort::in_state(State::Active).snapshot(), Scene::default());
        scene.view.tied = [true, false, false];
        model.apply(PortEvent::LinkDown { link: 2, channel: Channel::Usb });
        scene.update(&model, true);
        assert_eq!(scene.severed, [false, true, false, true]);
        let waves = scene.waves;
        model.apply(end);
        scene.update(&model, true);
        assert_eq!((scene.state, scene.severed), (over, [false; 4]));
        assert!(over == State::Done || scene.waves == waves, "ending is not a route coming back");
        // Then the device leaves: whole strands drift.
        model.apply(PortEvent::LinkDown { link: 1, channel: Channel::Wifi });
        scene.view.tied = [false; 3];
        scene.update(&model, true);
        assert!((0..4).all(|i| !scene.broken(i) && scene.holder(i).is_none()));
    }
}

#[test]
fn only_a_cancelled_transfer_counts_as_one() {
    let mut scene = Scene::default();
    let mut go = |state, error| {
        let mut model = MockPort::in_state(state).snapshot();
        model.error = error;
        scene.update(&model, true);
        scene.cancels
    };
    go(State::Active, None);
    assert_eq!(go(State::Idle, Some(1)), 1);
    assert_eq!(go(State::Idle, Some(1)), 1);
    go(State::Waiting, None);
    assert_eq!(go(State::Idle, Some(2)), 1, "declined");
    go(State::Done, None);
    assert_eq!(go(State::Idle, None), 1, "finished");
}

#[test]
fn a_device_that_is_not_shown_is_never_a_drop_target() {
    let mut scene = Scene::default();
    let shown = Rect { x: 400.0, y: 300.0, width: 50.0, height: 50.0 };
    // Row 4 is on the stage, rows 0..=3 are gaps.
    scene.set_device(4, shown);
    assert_eq!(scene.device_at(5.0, 5.0), None);
    assert_eq!(scene.device_at(420.0, 320.0), Some(4));
}

#[test]
fn hit_test_grows_cards_by_18px() {
    let mut scene = Scene::default();
    scene.set_device(
        1,
        Rect {
            x: 100.0,
            y: 100.0,
            width: 50.0,
            height: 50.0,
        },
    );
    assert_eq!(scene.device_at(83.0, 120.0), Some(1));
    assert_eq!(scene.device_at(81.0, 120.0), None);
}
