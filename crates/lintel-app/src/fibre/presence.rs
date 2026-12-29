//! Whether anyone can see the window. While nobody can, nothing is drawn: no
//! fibres, no refresh of the UI. The transfer never notices, it has its own
//! threads.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Why the window cannot be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Cause {
    /// Minimized, or hidden by the app.
    Away = 1,
    /// The session is locked.
    Locked = 2,
    /// The display is off.
    Dark = 4,
    /// On another virtual desktop.
    Cloaked = 8,
    /// Another window lies over all of it.
    Covered = 16,
}

/// Looking for a window on top costs a walk over all windows.
const COVER_LOOK: Duration = Duration::from_secs(1);

type Listener = Rc<dyn Fn(bool)>;

pub struct Presence {
    causes: Cell<u8>,
    seen: Arc<AtomicBool>,
    turns: Cell<u32>,
    looked: Cell<Option<Instant>>,
    /// A thread waits for the end of `Cloaked` and `Covered`.
    watched: Arc<AtomicBool>,
    listeners: RefCell<Vec<Listener>>,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            causes: Cell::new(0),
            seen: Arc::new(AtomicBool::new(true)),
            turns: Cell::new(0),
            looked: Cell::new(None),
            watched: Arc::default(),
            listeners: RefCell::default(),
        }
    }
}

impl Presence {
    pub fn seen(&self) -> bool {
        self.causes.get() == 0
    }

    /// The same for other threads, which need not even wake the UI then.
    pub fn flag(&self) -> Arc<AtomicBool> {
        self.seen.clone()
    }

    /// Counts the changes: a new number means the last frame is old.
    pub fn turns(&self) -> u32 {
        self.turns.get()
    }

    /// Runs soon after each change, on the UI thread.
    pub fn on_change(&self, listener: impl Fn(bool) + 'static) {
        self.listeners.borrow_mut().push(Rc::new(listener));
    }

    pub fn set(&self, cause: Cause, on: bool) {
        let before = self.causes.get();
        let now = if on { before | cause as u8 } else { before & !(cause as u8) };
        self.causes.set(now);
        if (before == 0) == (now == 0) {
            return;
        }
        self.seen.store(now == 0, Ordering::Relaxed);
        self.turns.set(self.turns.get().wrapping_add(1));
        self.tell();
    }

    /// Later, not here: this can run in the middle of a window message.
    fn tell(&self) {
        for listener in self.listeners.borrow().iter().cloned() {
            let seen = self.seen.clone();
            slint::Timer::single_shot(Duration::ZERO, move || listener(seen.load(Ordering::Relaxed)));
        }
    }

    /// The user is at the window, so it is there, whatever was heard before.
    fn touched(&self) {
        for cause in [Cause::Away, Cause::Locked, Cause::Dark, Cause::Cloaked, Cause::Covered] {
            if self.causes.get() & cause as u8 != 0 { self.set(cause, false); }
        }
    }

    fn cover_due(&self, now: Instant) -> bool {
        let due = self.looked.get().is_none_or(|at| now.saturating_duration_since(at) >= COVER_LOOK);
        if due { self.looked.set(Some(now)); }
        due
    }
}

#[cfg(windows)]
#[path = "presence_win.rs"]
mod win;
#[cfg(windows)]
pub use win::{attach, look};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_seen_only_when_nothing_hides_it() {
        let p = Presence::default();
        let flag = p.flag();
        assert!(p.seen());
        p.set(Cause::Covered, true);
        assert!(!p.seen() && !flag.load(Ordering::Relaxed));
        p.set(Cause::Locked, true);
        p.set(Cause::Covered, false);
        assert!(!p.seen(), "still locked");
        p.set(Cause::Locked, false);
        assert!(p.seen() && flag.load(Ordering::Relaxed));
        assert_eq!(p.turns(), 2, "one way out, one way back");
        p.set(Cause::Locked, false);
        assert_eq!(p.turns(), 2, "hearing it twice is no change");
    }

    #[test]
    fn the_user_at_the_window_ends_every_cause() {
        let p = Presence::default();
        for cause in [Cause::Away, Cause::Locked, Cause::Dark, Cause::Cloaked, Cause::Covered] {
            p.set(cause, true);
        }
        p.touched();
        assert!(p.seen());
    }

    #[test]
    fn a_window_on_top_is_looked_for_once_a_second() {
        let (p, t) = (Presence::default(), Instant::now());
        assert!(p.cover_due(t) && !p.cover_due(t + COVER_LOOK / 2) && p.cover_due(t + COVER_LOOK));
    }
}
