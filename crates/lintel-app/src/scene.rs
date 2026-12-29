//! What the fibre layer (Row C) and the drop target (Row D) need from the UI.
//! It lives on the UI thread, where the rendering notifier also runs; neither
//! side takes an engine lock or does I/O.

use std::cell::RefCell;
use std::rc::Rc;

use crate::FibreLayout;
use crate::port::{Channel, State, UiModel};

pub type SharedScene = Rc<RefCell<Scene>>;

/// Logical window pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    fn holds(&self, x: f32, y: f32, grow: f32) -> bool {
        x >= self.x - grow
            && x <= self.x + self.width + grow
            && y >= self.y - grow
            && y <= self.y + self.height + grow
    }
}

/// Where the stage and its nodes are in the frame being drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub top: f32,
    pub height: f32,
    /// Circle centre each bundle runs to.
    pub nodes: [[f32; 2]; 4],
    /// Real devices on the stage. Bundles past them stay dark.
    pub devices: usize,
    /// The bundle of the chosen (or aimed at) device.
    pub lit: Option<usize>,
}

/// While true, bundles fan out to every device instead of gathering on one.
pub fn fans_out(state: State) -> bool {
    matches!(state, State::Idle | State::Held | State::Pairing)
}

#[derive(Debug, Default)]
pub struct Scene {
    pub state: State,
    pub rtl: bool,
    pub receiving: bool,
    /// Bytes per second per bundle, in protocol order.
    pub speed: [u64; 4],
    /// Target brightness per bundle, 0..=1 (blueprint 1.4).
    pub level: [f32; 4],
    pub severed: [bool; 4],
    /// Wave counters: a change means "start a front on this bundle".
    pub waves: [u32; 4],
    /// Pointer position while something is held.
    pub gather: Option<(f32, f32)>,
    /// Headline bounds, where strands fade.
    pub calm: Rect,
    pub devices: Vec<Rect>,
    pub view: View,
}

/// Card bounds grow by this much for hit testing (blueprint 2.3).
const HIT_GROW: f32 = 18.0;

impl Scene {
    /// A new cause on every bundle: item added or transfer accepted.
    pub fn wave_all(&mut self) {
        self.waves.iter_mut().for_each(|w| *w = w.wrapping_add(1));
    }

    pub fn device_at(&self, x: f32, y: f32) -> Option<usize> {
        // A device with no place on the stage has no size, and is no target.
        self.devices
            .iter()
            .position(|r| r.width > 0.0 && r.height > 0.0 && r.holds(x, y, HIT_GROW))
    }

    pub fn set_device(&mut self, index: usize, rect: Rect) {
        if self.devices.len() <= index {
            self.devices.resize(index + 1, Rect::default());
        }
        self.devices[index] = rect;
    }

    /// Whether bundle `i` leads to something real right now.
    pub fn carries(&self, bundle: usize) -> bool {
        if fans_out(self.state) { bundle < self.view.devices } else { self.level[bundle] > 0.0 }
    }

    pub fn place(&mut self, at: &FibreLayout) {
        self.view = View {
            top: at.top,
            height: at.height,
            nodes: [[at.x0, at.y0], [at.x1, at.y1], [at.x2, at.y2], [at.x3, at.y3]],
            devices: usize::try_from(at.devices).unwrap_or(0),
            lit: usize::try_from(at.lit).ok(),
        };
        self.calm = Rect {
            x: at.calm_x,
            y: at.calm_y,
            width: at.calm_width,
            height: at.calm_height,
        };
    }

    pub fn update(&mut self, model: &UiModel, rtl: bool) {
        let state = model.shown_state();
        let previous = self.state;
        (self.state, self.rtl, self.receiving) = (state, rtl, model.receiving);
        for channel in Channel::ALL {
            let i = channel as usize;
            let route = &model.routes[i];
            let restored = self.severed[i] && !route.severed;
            self.severed[i] = route.severed;
            let moving = matches!(state, State::Active | State::Degraded);
            self.speed[i] = if moving { route.bytes_per_sec() } else { 0 };
            self.level[i] = match state {
                State::Idle | State::Held => 1.0,
                State::Failed => if route.severed { 1.0 } else { 0.0 },
                State::Pairing => {
                    if i == 0 {
                        0.5
                    } else {
                        0.16
                    }
                }
                // No link, no fibre: a route that is not there is not drawn.
                _ if !route.present() => 0.0,
                State::Waiting | State::Verifying => 0.5,
                State::Done => 0.85,
                State::Active | State::Degraded | State::Stalled => {
                    if route.severed || self.speed[i] > 0 {
                        1.0
                    } else {
                        0.16
                    }
                }
            };
            if restored {
                self.waves[i] = self.waves[i].wrapping_add(1);
            }
        }
        let accepted = previous == State::Waiting && state == State::Active;
        let verified = previous != State::Done && state == State::Done;
        if accepted || verified {
            self.wave_all();
        }
    }
}

#[cfg(test)]
mod tests {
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
        // Only the restored bundle (USB).
        assert_eq!(show(&mut scene, State::Active), [0, 1, 0, 0]);
        assert_eq!(show(&mut scene, State::Done), [1, 2, 1, 1]);
        assert_eq!(show(&mut scene, State::Done), [1, 2, 1, 1]);
    }

    #[test]
    fn only_real_links_and_devices_get_light() {
        let mut scene = Scene::default();
        // The mock holds Wi-Fi and USB links only.
        for state in [State::Waiting, State::Active, State::Degraded, State::Done, State::Failed] {
            scene.update(&MockPort::in_state(state).snapshot(), true);
            let seen: [bool; 4] = std::array::from_fn(|i| scene.carries(i));
            assert_eq!(seen, [true, true, false, false], "{state:?}");
        }
        scene.update(&MockPort::in_state(State::Idle).snapshot(), true);
        assert!((0..4).all(|i| !scene.carries(i)));
        scene.view.devices = 1;
        assert!(scene.carries(0) && !scene.carries(1));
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
}
