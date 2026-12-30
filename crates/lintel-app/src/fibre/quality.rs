//! What gives way when a machine cannot keep up: first strands, then frames,
//! from the display's own rate down to 30 a second. It comes back after a calm
//! while. On battery the rate stays at 60 or below.

use std::time::{Duration, Instant};

use super::clock::{CEILINGS, ceilings_for};
use super::shader::QUALITY_STEPS;

const SLOW_LIMIT: u32 = 30;
const CALM: Duration = Duration::from_secs(20);
/// A step back up that failed is tried again later and later, up to this.
const CALM_MOST: Duration = Duration::from_secs(320);
const ON_BATTERY: u32 = 60;

pub struct Quality {
    /// Steps down from the best: the strand counts, then the frame rates.
    level: usize,
    /// The ceilings that this display tells apart.
    rates: Vec<u32>,
    mhz: u32,
    battery: bool,
    slow: u32,
    calm_since: Option<Instant>,
    calm: Duration,
    climbed: bool,
}

impl Quality {
    pub fn new() -> Self {
        Self {
            level: 0, rates: vec![CEILINGS[0]], mhz: 0, battery: false,
            slow: 0, calm_since: None, calm: CALM, climbed: false,
        }
    }

    /// Another display, or another source of power.
    pub fn on(&mut self, mhz: u32, battery: bool) {
        self.battery = battery;
        if self.mhz != mhz {
            (self.mhz, self.rates) = (mhz, ceilings_for(mhz));
            self.level = self.level.min(self.lowest());
        }
    }

    fn lowest(&self) -> usize {
        QUALITY_STEPS.len() - 1 + self.rates.len() - 1
    }

    pub fn strands(&self) -> i32 {
        QUALITY_STEPS[self.level.min(QUALITY_STEPS.len() - 1)]
    }

    /// Most frames a second now.
    pub fn ceiling(&self) -> u32 {
        let down = self.level.saturating_sub(QUALITY_STEPS.len() - 1);
        let load = self.rates.get(down).copied().unwrap_or(CEILINGS[0]);
        if self.battery { load.min(ON_BATTERY) } else { load }
    }

    /// `work` is the time that drawing took on this side, `gap` the time since
    /// the frame before, which also grows when the graphics card is behind.
    /// `step` is the time one frame has at the ceiling of now.
    pub fn note(&mut self, now: Instant, work: Duration, gap: Option<Duration>, step: Duration) {
        if work * 4 > step * 3 || gap.is_some_and(|gap| gap * 2 > step * 3) {
            self.slow += 1;
            self.calm_since = None;
            if self.slow >= SLOW_LIMIT {
                self.slow = 0;
                if self.level < self.lowest() {
                    self.level += 1;
                    if std::mem::take(&mut self.climbed) {
                        self.calm = (self.calm * 2).min(CALM_MOST);
                    }
                }
            }
            return;
        }
        self.slow = 0;
        if self.level == 0 {
            return;
        }
        let since = *self.calm_since.get_or_insert(now);
        if now.saturating_duration_since(since) >= self.calm {
            self.level -= 1;
            self.climbed = true;
            self.calm_since = None;
        }
    }

    /// Frames stopped on purpose; the wait for the next one is no slowness.
    pub fn rest(&mut self) {
        (self.slow, self.calm_since) = (0, None);
    }
}

/// True while this PC runs on its battery, or saves power.
#[cfg(windows)]
pub fn on_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut now = SYSTEM_POWER_STATUS::default();
    // SAFETY: a query into a live local.
    unsafe { GetSystemPowerStatus(&mut now) }.is_ok() && (now.ACLineStatus == 0 || now.SystemStatusFlag == 1)
}

#[cfg(not(windows))]
pub fn on_battery() -> bool {
    false
}
