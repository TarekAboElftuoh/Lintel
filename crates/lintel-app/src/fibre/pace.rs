//! How speed looks. The measured speed arrives in steps; bundles speed up and
//! coast like something with weight. Slow: a few short, soft packets on loose
//! strands. Fast: long streaks on nearly every strand, pulled taut.
//! `FibrePace.kt` holds the same numbers for Android.

use super::state::approach;
use super::uniforms::Uniforms;

/// Strand lengths per second at a crawl, and what full speed adds to it.
const FLOW_BASE: f32 = 0.1;
const FLOW_GAIN: f32 = 1.15;
const FASTER: f32 = 2.2;
const SLOWER: f32 = 3.0;
/// Phase stays small enough for `fract` in a day-long transfer.
const PHASE_WRAP: f32 = 4096.0;
/// Tension: a spring that swings past its rest once, softly.
const STIFF: f32 = 22.0;
const DAMP: f32 = 5.6;
const REST: f32 = 0.004;

/// Blueprint 1.3: `clamp(log10(1 + MBps) / log10(121), 0.12, 1.0)` when > 0.
pub fn flow_from_bps(bytes_per_sec: u64) -> f32 {
    if bytes_per_sec == 0 {
        return 0.0;
    }
    let mbps = bytes_per_sec as f32 / 1_000_000.0;
    ((1.0 + mbps).log10() / 121.0_f32.log10()).clamp(0.12, 1.0)
}

/// 0 up to about 5 MB/s, 1 from 120.
pub fn rush(flow: f32) -> f32 {
    let k = ((flow - 0.38) / 0.62).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Continuous down to a standstill, so packets coast to rest.
fn velocity(flow: f32) -> f32 {
    FLOW_BASE * (flow / 0.12).min(1.0) + FLOW_GAIN * flow * flow
}

/// Moves one bundle's packets on; true until they have come to rest.
pub fn advance(u: &mut Uniforms, i: usize, target: f32, dt: f32, snap: bool) -> bool {
    if snap {
        u.flow[i] = target;
    } else {
        let rate = if target > u.flow[i] { FASTER } else { SLOWER };
        approach(&mut u.flow[i], target, rate, dt);
    }
    u.rush[i] = rush(u.flow[i]);
    u.phase[i] = (u.phase[i] + velocity(u.flow[i]) * dt) % PHASE_WRAP;
    u.flow[i] > 0.0
}

/// One spring step; true until it rests on `target`.
pub fn spring(value: &mut f32, speed: &mut f32, target: f32, dt: f32) -> bool {
    *speed += ((target - *value) * STIFF - *speed * DAMP) * dt;
    *value += *speed * dt;
    if (target - *value).abs() < REST && speed.abs() < REST * 4.0 {
        (*value, *speed) = (target, 0.0);
        return false;
    }
    true
}

/// Frame times from the clock jitter by a millisecond or two, which shows on
/// fast packets. This follows their average and never drifts from real time.
#[derive(Default)]
pub struct Beat {
    mean: f32,
    owed: f32,
}

impl Beat {
    pub fn even(&mut self, dt: f32) -> f32 {
        // A pause or a new pace is taken as it is.
        if self.mean == 0.0 || (dt - self.mean).abs() > self.mean * 0.4 {
            (self.mean, self.owed) = (dt, 0.0);
            return dt;
        }
        self.mean += (dt - self.mean) * 0.1;
        self.owed += dt - self.mean;
        let paid = self.owed * 0.1;
        self.owed -= paid;
        self.mean + paid
    }
}
