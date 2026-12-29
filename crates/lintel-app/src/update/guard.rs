//! The guard of a swap. It is the previous exe, started as `X.old` right
//! before the app exits, so the system itself has ended every socket, pipe
//! and vault write of the old copy before the new one starts.

use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::Duration;

use lintel_crypto::Secret;
use lintel_update::hex;

use super::args::UpdateArgs;
use super::health::Listener;
use super::stage::Slots;

const PARENT_LEAVES: Duration = Duration::from_secs(20);
const NEW_REPORTS: Duration = Duration::from_secs(20);

/// What a swap needs from the system; the tests bring their own.
pub trait Host {
    /// True once the copy that was replaced has exited.
    fn parent_left(&mut self) -> bool;
    fn start_new(&mut self) -> bool;
    /// Waits for "window and vault are open", at most 20 s.
    fn reported_well(&mut self) -> bool;
    fn stop_new(&mut self);
    fn restore(&mut self) -> bool;
    fn start_old(&mut self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Updated,
    /// The app never exited, so nothing was started beside it.
    CalledOff,
    RolledBack,
    /// The old exe could not be moved back. It is started where it is.
    OldStartedInPlace,
}

pub fn supervise(host: &mut impl Host) -> Outcome {
    if !host.parent_left() {
        host.restore();
        return Outcome::CalledOff;
    }
    if host.start_new() && host.reported_well() {
        return Outcome::Updated;
    }
    // It must be gone before the old copy opens the vault and the pipe.
    host.stop_new();
    let restored = host.restore();
    host.start_old();
    if restored { Outcome::RolledBack } else { Outcome::OldStartedInPlace }
}

struct Windows {
    slots: Slots,
    parent: u32,
    lang: Option<String>,
    child: Option<(Child, Listener)>,
}

impl Windows {
    fn spawn(&self, exe: &PathBuf, flag: &str) -> Option<Child> {
        let mut command = Command::new(exe);
        command.arg(flag);
        if let Some(lang) = &self.lang { command.arg(format!("--lang={lang}")); }
        command.spawn().ok()
    }
}

impl Host for Windows {
    fn parent_left(&mut self) -> bool {
        exited(self.parent, PARENT_LEAVES)
    }

    fn start_new(&mut self) -> bool {
        let Ok(token) = Secret::<16>::random() else { return false };
        let token = hex(token.expose());
        // The pipe is there before the one who will use it.
        let Some(listener) = Listener::open(&token) else { return false };
        let child = self.spawn(&self.slots.exe, &format!("--updated={token}"));
        self.child = child.map(|child| (child, listener));
        self.child.is_some()
    }

    fn reported_well(&mut self) -> bool {
        self.child.as_mut().is_some_and(|(child, listener)| {
            listener.wait(NEW_REPORTS, || matches!(child.try_wait(), Ok(None)))
        })
    }

    fn stop_new(&mut self) {
        if let Some((mut child, _)) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn restore(&mut self) -> bool {
        // A virus scanner may hold the new file for a moment.
        (0..20).any(|_| {
            let done = self.slots.restore().is_ok();
            if !done { std::thread::sleep(Duration::from_millis(250)); }
            done
        })
    }

    fn start_old(&mut self) {
        let old = if self.slots.old.is_file() { &self.slots.old } else { &self.slots.exe };
        let _ = self.spawn(old, "--update-failed");
    }
}

/// Runs instead of the app, and gives its exit code. Its paths come from its
/// own place alone.
pub fn run(args: &UpdateArgs, parent: u32) -> i32 {
    let slots = std::env::current_exe().ok().and_then(|own| Slots::of_guard(&own));
    let Some(slots) = slots else { return 1 };
    let mut host = Windows { slots, parent, lang: args.lang.clone(), child: None };
    match supervise(&mut host) {
        Outcome::Updated => 0,
        _ => 1,
    }
}

/// Starts the guard for this process. The caller exits next.
pub fn hand_over(slots: &Slots, arabic: bool) -> bool {
    let started = Command::new(&slots.old)
        .arg(format!("--update-guard={}", std::process::id()))
        .arg(if arabic { "--lang=ar" } else { "--lang=en" })
        .spawn();
    if started.is_err() {
        let _ = slots.restore();
    }
    started.is_ok()
}

#[cfg(windows)]
fn exited(process: u32, limit: Duration) -> bool {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    // SAFETY: the handle is only waited on, and closed once.
    unsafe {
        // Gone already: there is nothing left to open.
        let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, process) else { return true };
        let left = WaitForSingleObject(handle, limit.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(handle);
        left
    }
}

#[cfg(not(windows))]
fn exited(_: u32, _: Duration) -> bool {
    false
}
