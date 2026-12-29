//! Animation state advanced from the shared `Scene`. Rates and layout come
//! from the approved prototype. Light moves only with a cause; the strands
//! themselves always drift a little, unless motion is reduced.

use std::time::Instant;

use super::pace::{self, Beat, flow_from_bps};
use super::shader::BUNDLES;
use super::tether::{Tether, drift};
use super::tone;
use super::uniforms::Uniforms;
use crate::port::State;
use crate::scene::{Scene, fans_out};

pub const SEVERED_GAP_TARGET: f32 = 0.5;
/// A front needs 740 ms end to end; its tail leaves by 1.2 s.
const WAVE_RATE: f32 = 1.35;
pub const WAVE_END: f32 = 1.6;
const CUT_RATE: f32 = 5.0;
const HEAL_RATE: f32 = 3.0;
const LIT_RATE: f32 = 5.0;
const HOT_RATE: f32 = 4.0;
const INK_RATE: f32 = 5.0;
/// Mint to red leads through grey: a break takes the short way.
const BREAK_RATE: f32 = 11.0;
const RAIL_RATE: f32 = 6.0;
const MAX_DT: f32 = 0.05;
const EPS: f32 = 0.003;
/// Strands that no device holds, and those of a device not chosen.
pub const FREE_LIGHT: f32 = 1.0;
pub const UNCHOSEN_LIGHT: f32 = 0.3;
/// From a circle's centre down to the middle of its name, and half the height
/// of the two lines.
const NAME_DROP: f32 = 48.0;
const NAME_HALF: f32 = 18.0;

pub struct Light {
    uniforms: Uniforms,
    tether: Tether,
    seen_waves: [u32; BUNDLES],
    seen_cancels: u32,
    /// Seconds left of the red that says a transfer was cancelled.
    cancel: f32,
    reduced_motion: bool,
    initialized: bool,
    moving: bool,
    drifting: bool,
    last_tick: Option<Instant>,
    beat: Beat,
    /// The progress line, on its way from one report to the next.
    rail: f32,
}

impl Light {
    pub fn new() -> Self {
        Self {
            uniforms: Uniforms::default(),
            tether: Tether::default(),
            seen_waves: [0; BUNDLES],
            seen_cancels: 0,
            cancel: 0.0,
            reduced_motion: false,
            initialized: false,
            moving: false,
            drifting: false,
            last_tick: None,
            beat: Beat::default(),
            rail: 0.0,
        }
    }

    pub fn uniforms(&self) -> &Uniforms {
        &self.uniforms
    }

    /// True while light or a transition moves: every frame counts.
    pub fn needs_frame(&self) -> bool {
        self.moving
    }

    /// True while visible strands drift.
    /// Always false with reduced motion.
    pub fn drifts(&self) -> bool {
        self.drifting
    }

    pub fn rail(&self) -> f32 {
        self.rail
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
    }

    /// Frames stopped: the time until the next one does not count.
    pub fn rest(&mut self) {
        self.last_tick = None;
    }

    /// Wall-clock step used by the rendering notifier.
    pub fn step(&mut self, scene: &Scene, height: f32) -> bool {
        let now = Instant::now();
        // The first frame after stillness gets a nominal step, so it is not lost.
        let dt = self
            .last_tick
            .map_or(0.016, |prev| now.saturating_duration_since(prev).as_secs_f32());
        let dt = self.beat.even(dt);
        let active = self.step_dt(scene, height, dt);
        self.last_tick = (active || self.drifting).then_some(now);
        active
    }

    /// Deterministic step for tests and frame updates.
    pub fn step_dt(&mut self, scene: &Scene, height: f32, dt: f32) -> bool {
        let dt = dt.clamp(0.0, MAX_DT);
        let still = self.reduced_motion;
        let snap = still || !self.initialized;
        self.initialized = true;
        self.place(scene, height.max(1.0));
        if self.seen_cancels != scene.cancels {
            self.seen_cancels = scene.cancels;
            self.cancel = tone::CANCEL_SECS;
        }
        self.cancel = (self.cancel - dt).max(0.0);
        let cancelled = self.cancel > 0.0;

        let mut busy = cancelled;
        busy |= self.tether.step(&mut self.uniforms, scene, dt, snap);
        let u = &mut self.uniforms;
        if !still {
            u.tau = drift(u.tau, dt);
        }
        let mut go = |value: &mut f32, target: f32, rate: f32| {
            if snap {
                *value = target;
            } else {
                busy |= approach(value, target, rate, dt);
            }
        };
        // A new transfer starts at its start: the line never runs backwards.
        if self.rail > scene.progress {
            self.rail = scene.progress;
        }
        go(&mut self.rail, scene.progress, RAIL_RATE);
        for i in 0..BUNDLES {
            let severed = scene.broken(i);
            let flowing = !severed && matches!(scene.state, State::Active | State::Degraded);
            let flow = if flowing { flow_from_bps(scene.speed[i]) } else { 0.0 };
            // Even a slow route shows its packets; only their speed says how slow.
            let hot = if flow > 0.0 && !still { 0.35 + 0.65 * flow } else { 0.0 };
            let gap = if severed { SEVERED_GAP_TARGET } else if cancelled { tone::CANCEL_GAP } else { 0.0 };

            go(&mut u.cut[i], gap, if severed { CUT_RATE } else { HEAL_RATE });
            let ink = tone::held(scene, i, severed || cancelled);
            for (now, to) in u.ink[i].iter_mut().zip(ink) {
                go(now, to, if severed || cancelled { BREAK_RATE } else { INK_RATE });
            }
            go(&mut u.lit[i], bundle_light(scene, i), LIT_RATE);
            go(&mut u.hot[i], hot, HOT_RATE);
        }
        for (now, to) in u.loose.iter_mut().zip(tone::loose(scene.state)) {
            go(now, to, INK_RATE);
        }

        for i in 0..BUNDLES {
            let severed = scene.broken(i);
            let flowing = !severed && matches!(scene.state, State::Active | State::Degraded);
            let flow = if flowing && !still { flow_from_bps(scene.speed[i]) } else { 0.0 };
            busy |= pace::advance(u, i, flow, dt, snap);
            if scene.waves[i] != self.seen_waves[i] {
                self.seen_waves[i] = scene.waves[i];
                u.wave[i] = 0.0;
            }
            if still || severed || !scene.carries(i) {
                u.wave[i] = -1.0;
            } else if u.wave[i] >= 0.0 {
                u.wave[i] += dt * WAVE_RATE;
                if u.wave[i] > WAVE_END {
                    u.wave[i] = -1.0;
                }
                busy = true;
            }
        }
        self.moving = busy;
        self.drifting = !still && u.lit.iter().any(|lit| *lit > 0.0);
        busy
    }

    /// The stage and its quiet zones; `Tether` places the ends.
    fn place(&mut self, scene: &Scene, h: f32) {
        let u = &mut self.uniforms;
        let view = &scene.view;
        let (top, stage) = if view.height > 0.0 { (view.top, view.height) } else { (0.0, h) };
        u.ltr = !scene.rtl;
        u.stage = [top, top + stage];
        u.rev = f32::from(u8::from(scene.receiving));
        let calm = &scene.calm;
        let half = [calm.width * 0.5, calm.height * 0.5];
        u.calm = [calm.x + half[0], calm.y + half[1], half[0], half[1]];
        // The names hang under their circles.
        u.tags = std::array::from_fn(|i| {
            let [x, y] = view.nodes[i];
            [x, y + NAME_DROP, view.names[i] * 0.5, NAME_HALF]
        });
    }
}

fn bundle_light(scene: &Scene, bundle: usize) -> f32 {
    match scene.holder(bundle) {
        None => FREE_LIGHT,
        Some(_) if !fans_out(scene.state) => scene.level[bundle].clamp(0.0, 1.0),
        held if held == scene.view.lit => 1.0,
        Some(_) => UNCHOSEN_LIGHT,
    }
}

pub(super) fn approach(value: &mut f32, target: f32, rate: f32, dt: f32) -> bool {
    let diff = target - *value;
    if diff.abs() <= EPS {
        *value = target;
        return false;
    }
    *value += diff * (1.0 - (-rate * dt).exp());
    true
}
