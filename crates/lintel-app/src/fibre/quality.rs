//! What gives way when a machine cannot keep up: first strands, then every
//! second frame. It comes back after a calm while.

use std::time::{Duration, Instant};

use super::shader::QUALITY_STEPS;

const SLOW_LIMIT: u32 = 30;
const CALM: Duration = Duration::from_secs(20);
/// A step back up that failed is tried again later and later, up to this.
const CALM_MOST: Duration = Duration::from_secs(320);

pub struct Quality {
    /// Steps down from the best: the strand counts, then half the rate.
    level: usize,
    slow: u32,
    calm_since: Option<Instant>,
    calm: Duration,
    climbed: bool,
}

impl Quality {
    pub fn new() -> Self {
        Self { level: 0, slow: 0, calm_since: None, calm: CALM, climbed: false }
    }

    pub fn strands(&self) -> i32 {
        QUALITY_STEPS[self.level.min(QUALITY_STEPS.len() - 1)]
    }

    /// Draw every how many steps of the clock.
    pub fn every(&self) -> u32 {
        if self.level < QUALITY_STEPS.len() { 1 } else { 2 }
    }

    /// `work` is the time that drawing took on this side, `gap` the time since
    /// the frame before, which also grows when the graphics card is behind.
    pub fn note(&mut self, now: Instant, work: Duration, gap: Option<Duration>, step: Duration) {
        let step = step * self.every();
        if work * 4 > step * 3 || gap.is_some_and(|gap| gap * 2 > step * 3) {
            self.slow += 1;
            self.calm_since = None;
            if self.slow >= SLOW_LIMIT {
                self.slow = 0;
                if self.level < QUALITY_STEPS.len() {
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
