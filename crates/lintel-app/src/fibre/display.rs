//! The refresh rate of the display that shows the window. Windows may take
//! 20 ms to answer, which would cost some frames each second: it is asked on a
//! thread of its own, and the answer counts from the next reading on.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use slint::winit_030::WinitWindowAccessor;

#[derive(Default)]
pub struct Display {
    /// In thousandths of a hertz; 0 until the first answer.
    mhz: Arc<AtomicU32>,
    asking: Arc<AtomicBool>,
}

impl Display {
    /// The last answer. Asks again meanwhile, one question at a time. Only the
    /// very first one is waited for: nothing moves yet.
    pub fn rate(&self, window: &slint::Window) -> Option<u32> {
        let monitor = window.with_winit_window(|w| w.current_monitor()).flatten()?;
        if self.mhz.load(Ordering::Acquire) == 0 {
            self.mhz.store(monitor.refresh_rate_millihertz()?, Ordering::Release);
        } else if !self.asking.swap(true, Ordering::AcqRel)
        {
            let (mhz, asking) = (self.mhz.clone(), self.asking.clone());
            let thread = std::thread::Builder::new().name("lintel-display".into()).spawn(move || {
                if let Some(now) = monitor.refresh_rate_millihertz() { mhz.store(now, Ordering::Release); }
                asking.store(false, Ordering::Release);
            });
            if thread.is_err() { self.asking.store(false, Ordering::Release); }
        }
        Some(self.mhz.load(Ordering::Acquire)).filter(|mhz| *mhz > 0)
    }
}
