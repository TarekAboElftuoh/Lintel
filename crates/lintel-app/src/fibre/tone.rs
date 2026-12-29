//! What colour a bundle is, and why. One flat ink for each state, taken from
//! `design/tokens.json`; loose strands have their own. The shader mixes the two
//! along a strand by how far it is caught, so colour arrives with the grip.

use crate::port::State;
use crate::scene::Scene;

pub type Ink = [f32; 3];

const fn rgb(hex: u32) -> Ink {
    [(hex >> 16 & 0xff) as f32 / 255.0, (hex >> 8 & 0xff) as f32 / 255.0, (hex & 0xff) as f32 / 255.0]
}

/// Unlit glass: nothing is connected.
pub const LOOSE: Ink = rgb(0x6b8587);
pub const LINKED: Ink = rgb(0x7fffd4);
/// Needs an answer, or stands still until something changes.
pub const WAITING: Ink = rgb(0xfbbf24);
/// Bytes are moving: the brighter mint, and white-hot where strands are near.
pub const MOVING: Ink = rgb(0xa5ffe1);
pub const ARRIVED: Ink = rgb(0x4ade80);
/// A lost route, a failed or a cancelled transfer.
pub const SEVERED: Ink = rgb(0xfb7185);

/// A cancelled transfer shows red with a small gap for this long, then heals.
pub const CANCEL_SECS: f32 = 1.1;
pub const CANCEL_GAP: f32 = 0.4;

/// Strands that no device holds.
pub fn loose(state: State) -> Ink {
    if state == State::Pairing { WAITING } else { LOOSE }
}

/// Strands that a device holds. `cut` is a lost route or a fresh cancel.
pub fn held(scene: &Scene, bundle: usize, cut: bool) -> Ink {
    if cut {
        return SEVERED;
    }
    match scene.state {
        State::Idle | State::Held | State::Verifying => LINKED,
        State::Pairing | State::Waiting | State::Stalled => WAITING,
        // A spare route carries nothing: linked, but not moving.
        State::Active | State::Degraded => if scene.speed[bundle] > 0 { MOVING } else { LINKED },
        State::Done => ARRIVED,
        State::Failed => SEVERED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inks_are_the_brand_tokens() {
        let tokens: serde_json::Value =
            serde_json::from_str(include_str!("../../../../design/tokens.json")).unwrap();
        for (name, ink) in [
            ("loose", LOOSE), ("pairing", WAITING), ("linked", LINKED), ("waiting", WAITING),
            ("moving", MOVING), ("arrived", ARRIVED), ("severed", SEVERED),
        ] {
            let value = tokens["fibre"]["ink"][name].as_str().unwrap();
            let hex = tokens["color"][value].as_str().unwrap_or(value).trim_start_matches('#');
            assert_eq!(rgb(u32::from_str_radix(hex, 16).unwrap()), ink, "{name}");
        }
    }

    #[test]
    fn every_kind_of_state_has_its_own_ink() {
        let ink = |state, speed| held(&Scene { state, speed: [speed; 4], ..Scene::default() }, 0, false);
        let seen = [
            loose(State::Idle), ink(State::Idle, 0), ink(State::Waiting, 0), ink(State::Active, 9),
            ink(State::Done, 0), ink(State::Failed, 0),
        ];
        for (i, a) in seen.iter().enumerate() {
            assert!(seen[i + 1..].iter().all(|b| a != b), "{seen:?}");
        }
    }
}
