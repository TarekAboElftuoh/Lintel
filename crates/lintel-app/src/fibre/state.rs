//! Animation state advanced from the shared `Scene`. Rates and layout come
//! from the approved prototype; nothing here moves without a cause.

use std::time::Instant;

use super::shader::BUNDLES;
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

/// What one frame draws, in logical pixels.
#[derive(Clone, Debug)]
pub struct Uniforms {
    pub source: [f32; 2],
    /// Mirrors the picture for left-to-right languages.
    pub ltr: bool,
    pub ends: [[f32; 2]; BUNDLES],
    pub spread: f32,
    pub phase: [f32; BUNDLES],
    pub cut: [f32; BUNDLES],
    pub lit: [f32; BUNDLES],
    pub hot: [f32; BUNDLES],
    pub bad: [f32; BUNDLES],
    /// Front position along the strand; negative while there is none.
    pub wave: [f32; BUNDLES],
    pub pull: [f32; 3],
    /// Headline centre and half extents.
    pub calm: [f32; 4],
    /// 1 while receiving: the light runs from the device to here.
    pub rev: f32,
}

pub struct Light {
    uniforms: Uniforms,
    seen_waves: [u32; BUNDLES],
    reduced_motion: bool,
    initialized: bool,
    moving: bool,
    last_tick: Option<Instant>,
}

impl Light {
    pub fn new() -> Self {
        Self {
            uniforms: Uniforms {
                source: [0.0; 2],
                ltr: false,
                ends: [[0.0; 2]; BUNDLES],
                spread: 100.0,
                phase: [0.2, 0.6, 1.1, 1.7],
                cut: [0.0; BUNDLES],
                lit: [0.0; BUNDLES],
                hot: [0.0; BUNDLES],
                bad: [0.0; BUNDLES],
                wave: [-1.0; BUNDLES],
                pull: [0.0; 3],
                calm: [0.0; 4],
                rev: 0.0,
            },
            seen_waves: [0; BUNDLES],
            reduced_motion: false,
            initialized: false,
            moving: false,
            last_tick: None,
        }
    }

    pub fn uniforms(&self) -> &Uniforms {
        &self.uniforms
    }

    /// True only while something is still moving; idle draws zero frames.
    pub fn needs_frame(&self) -> bool {
        self.moving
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
        self.last_tick = active.then_some(now);
        active
    }

    /// Deterministic step for tests and frame updates.
    pub fn step_dt(&mut self, scene: &Scene, width: f32, height: f32, dt: f32) -> bool {
        let dt = dt.clamp(0.0, MAX_DT);
        let still = self.reduced_motion;
        let snap = still || !self.initialized;
        self.initialized = true;
        let mut busy = self.place(scene, width.max(1.0), height.max(1.0), dt, snap);

        let u = &mut self.uniforms;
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
        busy
    }

    /// Source, spread and ends. The ends follow the nodes, which Slint animates.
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
        u.ends = view.nodes;
        u.rev = f32::from(u8::from(scene.receiving));
        let calm = &scene.calm;
        let half = [calm.width * 0.5, calm.height * 0.5];
        u.calm = [calm.x + half[0], calm.y + half[1], half[0], half[1]];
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
    if !scene.carries(bundle) {
        return 0.0;
    }
    if matches!(scene.state, State::Idle | State::Held) {
        return if scene.view.lit == Some(bundle) { 1.0 } else { 0.24 };
    }
    scene.level[bundle].clamp(0.0, 1.0)
}

fn approach(value: &mut f32, target: f32, rate: f32, dt: f32) -> bool {
    let diff = target - *value;
    if diff.abs() <= EPS {
        *value = target;
        return false;
    }
    *value += diff * (1.0 - (-rate * dt).exp());
    true
}
