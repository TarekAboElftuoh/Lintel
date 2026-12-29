//! Which device holds each bundle, and how a bundle gets there: caught from
//! the drift, handed from one device to another, or let go again.

use super::pace::spring;
use super::shader::BUNDLES;
use super::state::approach;
use super::uniforms::Uniforms;
use crate::port::State;
use crate::scene::{Scene, fans_out};

/// Every loose strand is caught within this long, one after another. Each
/// takes about a second of it.
const CATCH_SECS: f32 = 2.8;
const RELEASE_SECS: f32 = 2.6;
const HAND_OVER_RATE: f32 = 2.6;
/// One round of the drift clock. Every cycle is a whole fraction of it.
const ROUND_SECS: f32 = 600.0;
/// In a transfer the four bundles stay a hair apart at the device.
const PEER_GAP: f32 = 3.0;

#[derive(Default)]
pub struct Tether {
    holder: [Option<usize>; BUNDLES],
    /// How far a bundle still is from the device it was handed to.
    away: [[f32; 2]; BUNDLES],
    /// Speed of each bundle's tension.
    pull: [f32; BUNDLES],
}

impl Tether {
    /// True while a bundle is being caught, handed over or let go. The drift
    /// alone is not a transition.
    pub fn step(&mut self, u: &mut Uniforms, scene: &Scene, dt: f32, snap: bool) -> bool {
        let mut busy = false;
        let together = !fans_out(scene.state);
        for i in 0..BUNDLES {
            let holder = scene.holder(i);
            if let Some(slot) = holder {
                let mut node = scene.view.nodes[slot];
                if together {
                    node[1] += (i as f32 - 1.5) * PEER_GAP;
                }
                let away = &mut self.away[i];
                if holder != self.holder[i] {
                    // From where it ends now, unless it is adrift anyway.
                    let adrift = snap || u.free[i] >= 1.0;
                    *away = std::array::from_fn(|k| if adrift { 0.0 } else { u.ends[i][k] - node[k] });
                }
                for k in 0..2 {
                    if snap {
                        away[k] = 0.0;
                    }
                    busy |= approach(&mut away[k], 0.0, HAND_OVER_RATE, dt);
                    u.ends[i][k] = node[k] + away[k];
                }
            }
            self.holder[i] = holder;

            let (target, step) = match holder {
                Some(_) => (0.0, -dt / CATCH_SECS),
                None => (1.0, dt / RELEASE_SECS),
            };
            // At rest the order makes no difference; midway it turns smoothly.
            if snap || u.free[i] == 0.0 || u.free[i] == 1.0 {
                u.leave[i] = target;
            } else {
                approach(&mut u.leave[i], target, HAND_OVER_RATE, dt);
            }
            if snap {
                u.free[i] = target;
            } else if u.free[i] != target {
                u.free[i] = (u.free[i] + step).clamp(0.0, 1.0);
                busy = true;
                if u.free[i] == 0.0 {
                    // All of it is attached: one front of light says so.
                    u.wave[i] = 0.0;
                }
            }
        }
        for i in 0..BUNDLES {
            let to = slack(scene, i, u.rush[i]);
            if snap {
                (u.slack[i], self.pull[i]) = (to, 0.0);
            } else {
                busy |= spring(&mut u.slack[i], &mut self.pull[i], to, dt);
            }
        }
        busy
    }
}

/// A link at rest hangs loose, moving bytes pull it taut, the faster the more,
/// and a cut one goes limp.
fn slack(scene: &Scene, bundle: usize, rush: f32) -> f32 {
    match scene.state {
        State::Idle | State::Held | State::Pairing => 1.0,
        _ if scene.broken(bundle) => 0.9,
        State::Waiting | State::Verifying | State::Done | State::Stalled | State::Failed => 0.6,
        State::Active | State::Degraded => 0.34 - 0.29 * rush,
    }
}

/// The drift clock as an angle, so it wraps without a jump.
pub fn drift(tau: f32, dt: f32) -> f32 {
    (tau + dt * std::f32::consts::TAU / ROUND_SECS) % std::f32::consts::TAU
}
