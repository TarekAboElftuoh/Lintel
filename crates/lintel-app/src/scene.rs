//! What the fibre layer (Row C) and the drop target (Row D) need from the UI.
//! It lives on the UI thread, where the rendering notifier also runs; neither
//! side takes an engine lock or does I/O.

use std::cell::RefCell;
use std::rc::Rc;

use crate::FibreLayout;
use crate::port::{Route, State, UiModel};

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

/// Devices the stage can show at once.
pub const PLACES: usize = 3;

/// Where the stage and its nodes are in the frame being drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub top: f32,
    pub height: f32,
    /// Circle centres of the three places.
    pub nodes: [[f32; 2]; PLACES],
    /// Widths of the names under them, 0 where none shows.
    pub names: [f32; PLACES],
    /// Places with a connected device. Only a connection holds fibres.
    pub tied: [bool; PLACES],
    /// The place of a transfer's device.
    pub peer: usize,
    /// The place of the chosen device.
    pub lit: Option<usize>,
}

/// While true, bundles are shared out among devices instead of meeting on one.
pub fn fans_out(state: State) -> bool {
    matches!(state, State::Idle | State::Held | State::Pairing)
}

#[derive(Debug, Default)]
pub struct Scene {
    pub state: State,
    pub rtl: bool,
    pub receiving: bool,
    /// Share of the transfer that is done, 0..=1.
    pub progress: f32,
    /// Bytes per second per bundle. Bundles take turns on the routes that are
    /// there, so one route alone still lights them all.
    pub speed: [u64; 4],
    /// Target brightness per bundle, 0..=1 (blueprint 1.4).
    pub level: [f32; 4],
    pub severed: [bool; 4],
    /// Wave counters: a change means "start a front on this bundle".
    pub waves: [u32; 4],
    /// Counts transfers the user cancelled: each one shows once, in red.
    pub cancels: u32,
    /// Bounds of the words, where strands fade.
    pub calm: Rect,
    pub devices: Vec<Rect>,
    pub view: View,
}

/// Card bounds grow by this much for hit testing (blueprint 2.3).
const HIT_GROW: f32 = 18.0;

impl Scene {
    /// A new cause on every bundle: items picked, accepted or verified.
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

    /// The place that holds a bundle. One device gets all four, more devices
    /// take turns, and with none connected every bundle is adrift.
    pub fn holder(&self, bundle: usize) -> Option<usize> {
        if !fans_out(self.state) {
            let peer = self.view.peer.min(PLACES - 1);
            // Once it is over, a device that left holds nothing any more.
            let over = matches!(self.state, State::Done | State::Failed);
            return (!over || self.view.tied[peer]).then_some(peer);
        }
        let tied = || (0..PLACES).filter(|&slot| self.view.tied[slot]);
        tied().nth(bundle % tied().count().max(1))
    }

    /// Whether bundle `i` is cut. Loose strands never are: nothing holds them.
    pub fn broken(&self, bundle: usize) -> bool {
        (self.state == State::Failed || self.severed[bundle]) && self.holder(bundle).is_some()
    }

    /// Whether bundle `i` leads to something real right now.
    pub fn carries(&self, bundle: usize) -> bool {
        self.holder(bundle).is_some() && (fans_out(self.state) || self.level[bundle] > 0.0)
    }

    pub fn place(&mut self, at: &FibreLayout) {
        #[cfg(debug_assertions)]
        if self.state == State::Active && let Some(speed) = crate::fibre::preview::bytes_per_sec() {
            self.speed = [speed; 4];
        }
        self.view = View {
            top: at.top,
            height: at.height,
            nodes: [[at.x0, at.y0], [at.x1, at.y1], [at.x2, at.y2]],
            names: [at.name0, at.name1, at.name2],
            tied: [at.tied0, at.tied1, at.tied2],
            peer: usize::try_from(at.peer).unwrap_or(0),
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
        let present: Vec<&Route> = model.routes.iter().filter(|route| route.present()).collect();
        self.progress = if model.total == 0 { 0.0 } else { (model.done as f64 / model.total as f64) as f32 };
        let moving = matches!(state, State::Active | State::Degraded);
        // A route lost in a transfer that is over is nobody's news any more.
        let running = moving || state == State::Stalled;
        for i in 0..4 {
            let route = (!present.is_empty()).then(|| present[i % present.len()]);
            let severed = running && route.is_some_and(|route| route.severed);
            let restored = running && self.severed[i] && !severed;
            self.severed[i] = severed;
            self.speed[i] = route.filter(|_| moving).map_or(0, Route::bytes_per_sec);
            self.level[i] = match state {
                State::Idle | State::Held | State::Pairing | State::Failed => 1.0,
                State::Waiting | State::Verifying => 0.7,
                State::Done => 0.9,
                State::Active | State::Degraded | State::Stalled => {
                    if severed || self.speed[i] > 0 { 1.0 } else { 0.3 }
                }
            };
            if restored {
                self.waves[i] = self.waves[i].wrapping_add(1);
            }
        }
        // Declined (2) is an answer, not a break.
        if !fans_out(previous) && !matches!(previous, State::Done | State::Failed)
            && state == State::Idle && model.error != Some(2)
        {
            self.cancels = self.cancels.wrapping_add(1);
        }
        let accepted = previous == State::Waiting && state == State::Active;
        let verified = previous != State::Done && state == State::Done;
        if accepted || verified {
            self.wave_all();
        }
    }
}

#[cfg(test)]
#[path = "fibre/tests_scene.rs"]
mod tests;
