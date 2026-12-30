//! When to draw the next frame: on the grid of the display, at its own rate or
//! a whole part of it, under a ceiling of 120, 90, 60 or 30 a second that the
//! machine's load and power choose (`quality.rs`). `FramePace.kt` has the same
//! formula. Deadlines are absolute, so timer errors never add up, and extra
//! redraws in between do not move them.

use std::time::{Duration, Instant};

/// The ceilings, from the best down.
pub const CEILINGS: [u32; 4] = [120, 90, 60, 30];
const FALLBACK_MHZ: u32 = 60_000;
/// Drawing starts this long after the display's own beat, never just before it.
const AFTER_BEAT: Duration = Duration::from_micros(1200);
/// How often the display is asked again: it may be another one by now.
const REREAD: Duration = Duration::from_secs(1);

/// What the system says about the display: a moment it refreshed, and its period.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    pub at: Instant,
    pub period: Duration,
}

/// `fps = refresh / n`: the smallest whole `n` that stays under `ceiling`, with
/// 2 % room for displays that run a little fast. An uneven 120 on a 144 Hz
/// display would stutter; an even 72 does not.
pub fn refreshes_per_frame(mhz: u32, ceiling: u32) -> u32 {
    u64::from(mhz).div_ceil(u64::from(ceiling) * 1020).max(1) as u32
}

/// The ceilings that make a difference on this display: at 60 Hz only 120
/// (which is 60 there) and 30.
pub fn ceilings_for(mhz: u32) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for ceiling in CEILINGS {
        let same = |last: &u32| refreshes_per_frame(mhz, *last) == refreshes_per_frame(mhz, ceiling);
        if !out.last().is_some_and(same) { out.push(ceiling); }
    }
    out
}

fn period_of(mhz: u32) -> Duration {
    Duration::from_nanos(1_000_000_000_000 / u64::from(mhz))
}

pub struct Clock {
    step: Duration,
    mhz: u32,
    ceiling: u32,
    /// When the next frame should start.
    due: Option<Instant>,
    read: Option<Instant>,
}

impl Clock {
    pub fn new() -> Self {
        let mut clock = Self { step: Duration::ZERO, mhz: FALLBACK_MHZ, ceiling: CEILINGS[0], due: None, read: None };
        clock.tune(FALLBACK_MHZ, None);
        clock
    }

    /// Time between two frames at the display's pace.
    pub fn step(&self) -> Duration {
        self.step
    }

    /// The display's own rate, in thousandths of a hertz.
    pub fn mhz(&self) -> u32 {
        self.mhz
    }

    /// Another ceiling counts from the next frame on.
    pub fn limit(&mut self, ceiling: u32) {
        if ceiling == self.ceiling { return; }
        let refresh = self.step / refreshes_per_frame(self.mhz, self.ceiling);
        self.ceiling = ceiling;
        self.step = refresh * refreshes_per_frame(self.mhz, ceiling);
    }

    pub fn wants_reading(&self, now: Instant) -> bool {
        self.read.is_none_or(|read| now.saturating_duration_since(read) >= REREAD)
    }

    /// Takes the rate of the window's own monitor. `beat` is the compositor's,
    /// and counts only while it is about the same display.
    pub fn read(&mut self, now: Instant, mhz: Option<u32>, beat: Option<Beat>) {
        self.read = Some(now);
        self.tune(mhz.filter(|mhz| *mhz >= 20_000).unwrap_or(FALLBACK_MHZ), beat);
    }

    fn tune(&mut self, mhz: u32, beat: Option<Beat>) {
        self.mhz = mhz;
        let rough = period_of(mhz);
        // Windows rounds 59.94 Hz down to 59; the beat knows it exactly.
        let beat = beat.filter(|beat| beat.period.abs_diff(rough) * 50 <= rough);
        self.step = beat.map_or(rough, |beat| beat.period) * refreshes_per_frame(mhz, self.ceiling);
        let (Some(beat), Some(due)) = (beat, self.due) else { return };
        // Moves the next frame to the nearest beat, half a refresh at most.
        let on = beat.at + AFTER_BEAT;
        let period = beat.period.as_nanos().max(1) as i128;
        let off = if due >= on { (due - on).as_nanos() as i128 } else { -((on - due).as_nanos() as i128) };
        let late = off.rem_euclid(period);
        let span = |nanos: i128| Duration::from_nanos(nanos as u64);
        self.due = Some(if late * 2 <= period { due - span(late) } else { due + span(period - late) });
    }

    /// How long to wait for the next frame, one step from the last one.
    pub fn wait(&mut self, now: Instant) -> Duration {
        let step = self.step;
        let due = match self.due {
            // Drawn in between for another reason: the planned frame stands.
            Some(due) if due > now + self.step / 4 && due <= now + step * 2 => due,
            Some(due) if due + step * 8 > now && due <= now + step * 2 => {
                let mut next = due + step;
                while next <= now + self.step / 8 {
                    next += step;
                }
                next
            }
            // The first frame, or the first one after a pause.
            _ => now + step,
        };
        self.due = Some(due);
        // Slint's timers count whole milliseconds, and would cut the rest off.
        Duration::from_millis((due - now).as_nanos().div_ceil(1_000_000) as u64)
    }

    /// Nothing is drawn any more: the next frame starts a new count.
    pub fn stop(&mut self) {
        (self.due, self.read) = (None, None);
    }
}

/// The compositor's last refresh, on the clock of `Instant`.
#[cfg(windows)]
pub fn compositor_beat() -> Option<Beat> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let mut info = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let (mut ticks, mut per_sec) = (0i64, 0i64);
    // SAFETY: plain queries into live locals; the size is set as asked.
    unsafe {
        DwmGetCompositionTimingInfo(HWND::default(), &mut info).ok()?;
        QueryPerformanceFrequency(&mut per_sec).ok()?;
        QueryPerformanceCounter(&mut ticks).ok()?;
    }
    let now = Instant::now();
    // The struct is packed: copy before use.
    let (blank, period) = (info.qpcVBlank, info.qpcRefreshPeriod);
    let per_sec = u64::try_from(per_sec).ok().filter(|n| *n > 0)?;
    let span = |ticks: u64| Duration::from_nanos((u128::from(ticks) * 1_000_000_000 / u128::from(per_sec)) as u64);
    // It may name the refresh to come instead of the last one.
    let ticks = u64::try_from(ticks).ok()?;
    let at = if blank <= ticks { now.checked_sub(span(ticks - blank))? } else { now + span(blank - ticks) };
    (period > 0).then(|| Beat { at, period: span(period) })
}

#[cfg(not(windows))]
pub fn compositor_beat() -> Option<Beat> {
    None
}
