//! Animation state advanced from the shared `Scene`. Rates and layout come
//! from the approved prototype. Light moves only with a cause; the strands
//! themselves always drift a little, unless motion is reduced.

use std::time::Instant;

use super::shader::BUNDLES;
use super::tether::{Tether, drift};
use super::uniforms::Uniforms;
use crate::port::State;
use crate::scene::{Scene, fans_out};

pub const SEVERED_GAP_TARGET: f32 = 0.80;
/// A front needs 740 ms end to end; its tail leaves by 1.2 s.
const WAVE_RATE: f32 = 1.35;
pub const WAVE_END: f32 = 1.6;
const SOURCE_RATE: f32 = 6.0;
const CUT_RATE: f32 = 5.0;
const HEAL_RATE: f32 = 3.0;
const LIT_RATE: f32 = 5.0;
const HOT_RATE: f32 = 4.0;
const BAD_RATE: f32 = 7.0;
const PULL_RATE: f32 = 14.0;
const HOLD_RATE: f32 = 8.0;
const MAX_DT: f32 = 0.05;
const EPS: f32 = 0.003;
/// Phase stays small enough for `fract` in a day-long transfer.
const PHASE_WRAP: f32 = 4096.0;
/// Strands that no device holds, and those of a device not chosen.
pub const FREE_LIGHT: f32 = 0.62;
const UNCHOSEN_LIGHT: f32 = 0.24;
/// From a circle's centre to its name, and half the height of the two lines.
const NAME_GAP: f32 = 38.0;
const NAME_HALF: f32 = 22.0;

pub struct Light {
    uniforms: Uniforms,
    tether: Tether,
    seen_waves: [u32; BUNDLES],
    reduced_motion: bool,
    initialized: bool,
    moving: bool,
    drifting: bool,
    last_tick: Option<Instant>,
}

impl Light {
    pub fn new() -> Self {
        Self {
            uniforms: Uniforms::default(),
            tether: Tether::default(),
            seen_waves: [0; BUNDLES],
            reduced_motion: false,
            initialized: false,
            moving: false,
            drifting: false,
            last_tick: None,
        }
    }

    pub fn uniforms(&self) -> &Uniforms {
        &self.uniforms
    }

    /// True while light or a transition moves: every frame counts.
    pub fn needs_frame(&self) -> bool {
        self.moving
    }

    /// True while visible strands drift: a few frames a second are enough.
    /// Always false with reduced motion.
    pub fn drifts(&self) -> bool {
        self.drifting
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
    }

    /// Wall-clock step used by the rendering notifier.
    pub fn step(&mut self, scene: &Scene, width: f32, height: f32) -> bool {
        let now = Instant::now();
        // The first frame after stillness gets a nominal step, so it is not lost.
        let dt = self
            .last_tick
            .map_or(0.016, |prev| now.saturating_duration_since(prev).as_secs_f32());
        let active = self.step_dt(scene, width, height, dt);
        self.last_tick = (active || self.drifting).then_some(now);
        active
    }

    /// Deterministic step for tests and frame updates.
    pub fn step_dt(&mut self, scene: &Scene, width: f32, height: f32, dt: f32) -> bool {
        let dt = dt.clamp(0.0, MAX_DT);
        let still = self.reduced_motion;
        let snap = still || !self.initialized;
        self.initialized = true;
        let mut busy = self.place(scene, width.max(1.0), height.max(1.0), dt, snap);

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
        for i in 0..BUNDLES {
            let severed = scene.state == State::Failed || scene.severed[i];
            let flowing = !severed && matches!(scene.state, State::Active | State::Degraded);
            let flow = if flowing { flow_from_bps(scene.speed[i]) } else { 0.0 };
            // Even a slow route shows its packets; only their speed says how slow.
            let hot = if flow > 0.0 && !still { 0.35 + 0.65 * flow } else { 0.0 };
            let gap = if severed { SEVERED_GAP_TARGET } else { 0.0 };

            go(&mut u.cut[i], gap, if severed { CUT_RATE } else { HEAL_RATE });
            go(&mut u.bad[i], f32::from(u8::from(severed)), BAD_RATE);
            go(&mut u.lit[i], bundle_light(scene, i), LIT_RATE);
            go(&mut u.hot[i], hot, HOT_RATE);
        }
        let held = scene.gather.filter(|_| !still);
        if let Some((x, y)) = held {
            if u.pull[2] < 0.01 {
                (u.pull[0], u.pull[1]) = (x, y);
            }
            go(&mut u.pull[0], x, PULL_RATE);
            go(&mut u.pull[1], y, PULL_RATE);
        }
        go(&mut u.pull[2], f32::from(u8::from(held.is_some())), HOLD_RATE);

        for i in 0..BUNDLES {
            let severed = scene.state == State::Failed || scene.severed[i];
            let flowing = !severed && matches!(scene.state, State::Active | State::Degraded);
            if !still && flowing && scene.speed[i] > 0 {
                let speed = 0.18 + 0.75 * flow_from_bps(scene.speed[i]);
                u.phase[i] = (u.phase[i] + speed * dt) % PHASE_WRAP;
                busy = true;
            }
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

    /// Source, spread and stage; `Tether` places the ends.
    fn place(&mut self, scene: &Scene, w: f32, h: f32, dt: f32, snap: bool) -> bool {
        let u = &mut self.uniforms;
        let view = &scene.view;
        let (top, stage) = if view.height > 0.0 { (view.top, view.height) } else { (0.0, h) };
        let live = !fans_out(scene.state);

        let source = if scene.rtl { w * 1.04 } else { w * -0.04 };
        let level = top + stage * if live { 0.4 } else { 0.66 };
        let turned = u.source[0] != source;
        u.source[0] = source;
        u.ltr = !scene.rtl;
        u.spread = (stage * 0.5).min(w * 0.24);
        u.stage = [top, top + stage];
        u.rev = f32::from(u8::from(scene.receiving));
        let calm = &scene.calm;
        let half = [calm.width * 0.5, calm.height * 0.5];
        u.calm = [calm.x + half[0], calm.y + half[1], half[0], half[1]];
        // The names sit outwards of their circles.
        let out = if scene.rtl { -1.0 } else { 1.0 };
        u.tags = std::array::from_fn(|i| {
            let ([x, y], half) = (view.nodes[i], view.names[i] * 0.5);
            [x + out * (NAME_GAP + half), y, half, NAME_HALF]
        });
        if snap || turned {
            u.source[1] = level;
            return false;
        }
        approach(&mut u.source[1], level, SOURCE_RATE, dt)
    }
}

/// Blueprint 1.3: `clamp(log10(1 + MBps) / log10(121), 0.12, 1.0)` when > 0.
pub fn flow_from_bps(bytes_per_sec: u64) -> f32 {
    if bytes_per_sec == 0 {
        return 0.0;
    }
    let mbps = bytes_per_sec as f32 / 1_000_000.0;
    ((1.0 + mbps).log10() / 121.0_f32.log10()).clamp(0.12, 1.0)
}

fn bundle_light(scene: &Scene, bundle: usize) -> f32 {
    if !fans_out(scene.state) {
        return scene.level[bundle].clamp(0.0, 1.0);
    }
    match scene.holder(bundle) {
        None => FREE_LIGHT,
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
