//! The signed updater (D1, D4). Every step is a press of the user: look on
//! GitHub or take a file, fetch it, then restart into it. Work runs on its own
//! thread; a result that is no longer wanted is dropped.

pub mod args;
pub mod bundle;
mod fault;
pub mod guard;
pub mod health;
mod net;
mod pick;
pub mod stage;
mod start;
#[cfg(test)]
mod tests;
mod text;
mod zip;

use std::cell::RefCell;
use std::path::PathBuf;

use lintel_update::{Keyring, MANIFEST_NAME, MAX_MANIFEST, Refused, SIGNATURE_LEN, SIGNATURE_NAME, installed_build};
use slint::ComponentHandle;

pub use fault::Fault;
pub use start::watch;

use crate::runtime::paths::AppPaths;
use crate::{AppState, MainWindow, Tr, UpdatePress};
use bundle::{Gate, Release, Source};
use stage::{Slots, Staged};

#[derive(Default)]
pub(crate) enum Step {
    #[default]
    Idle,
    Checking,
    Found(Release),
    Loading { version: String, percent: u64 },
    Ready { version: String, staged: Staged },
    Failed(Fault),
}

impl Step {
    fn is_read(&self) -> bool {
        matches!(self, Self::Found(_) | Self::Failed(_))
    }
}

struct Updater {
    ui: slint::Weak<MainWindow>,
    paths: AppPaths,
    slots: Slots,
    step: Step,
    /// Number of the newest piece of work.
    wanted: u64,
    /// A press was refused because of a transfer; said until that is over.
    told_busy: bool,
}

thread_local! {
    static UPDATER: RefCell<Option<Updater>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&mut Updater)) {
    UPDATER.with(|slot| {
        if let Some(updater) = slot.borrow_mut().as_mut() { f(updater) }
    });
}

fn look_online(gate: &Gate) -> Result<Release, Fault> {
    // No key, no question: the answer could not be believed.
    if gate.keys.is_empty() { return Err(Refused::NoKey.into()); }
    let raw = net::small(&net::latest(MANIFEST_NAME), MAX_MANIFEST)?;
    let signature = net::small(&net::latest(SIGNATURE_NAME), SIGNATURE_LEN)?;
    Ok(bundle::admit(&raw, &signature, gate)?.0)
}

/// Writes the exe beside the running one; `moved` hears each new percent.
pub(crate) fn fetch(release: &Release, slots: Slots, moved: &dyn Fn(u64)) -> Result<Staged, Fault> {
    let exe = &release.exe;
    let url = match &release.source {
        Source::Exe(path) => {
            let mut file = std::fs::File::open(path).map_err(|_| Fault::Beside)?;
            return stage::copy(slots, exe, &mut file);
        }
        Source::Zip(path, zip) => return stage::copy(slots, exe, &mut &bundle::unpack(path, zip, exe)?[..]),
        Source::Net => net::asset(&release.version, &exe.name),
    };
    let new = slots.new.clone();
    let mut writer = stage::Writer::new(slots, exe.clone())?;
    let (mut shown, mut failed) = (0, None);
    let got = net::get(&url, &mut |part| match writer.write(part) {
        Ok(seen) => {
            let percent = seen * 100 / exe.size.max(1);
            if percent != shown { shown = percent; moved(percent); }
            true
        }
        Err(fault) => { failed = Some(fault); false }
    });
    if let Err(fault) = got {
        drop(writer);
        let _ = std::fs::remove_file(new);
        return Err(failed.unwrap_or(fault.into()));
    }
    writer.finish()
}

impl Updater {
    fn gate(&self) -> Gate {
        Gate { keys: Keyring::pinned(), installed: installed_build(), highest: start::highest(&self.paths.data_dir) }
    }

    fn set(&mut self, step: Step) {
        self.step = step;
        if let Some(ui) = self.ui.upgrade() { self.show(&ui, ui.global::<Tr>().get_arabic()); }
    }

    /// The transfer that stopped a press is over: nothing more to say about it.
    fn settle(&mut self, busy: bool) {
        self.told_busy &= busy;
    }

    fn show(&self, ui: &MainWindow, arabic: bool) {
        text::show(ui, &self.step, self.told_busy, arabic);
    }

    /// Runs `work` on a thread and shows what it returns, unless something
    /// newer was started or the panel was closed meanwhile.
    fn spawn(&mut self, work: impl FnOnce(slint::Weak<MainWindow>, u64) -> Option<Step> + Send + 'static) {
        self.wanted += 1;
        let (number, ui) = (self.wanted, self.ui.clone());
        std::thread::spawn(move || {
            let step = work(ui.clone(), number);
            let _ = ui.upgrade_in_event_loop(move |_| with(|u| {
                if let Some(step) = step && u.wanted == number { u.set(step); }
            }));
        });
    }

    /// Opened: only the received files are looked at, nothing is asked online.
    fn open(&mut self) {
        if matches!(self.step, Step::Checking | Step::Loading { .. } | Step::Ready { .. }) { return; }
        self.set(Step::Idle);
        let (gate, inbox) = (self.gate(), self.paths.inbox.clone());
        self.spawn(move |_, _| bundle::find(&inbox, &gate).map(Step::Found));
    }

    fn check(&mut self) {
        self.set(Step::Checking);
        let gate = self.gate();
        self.spawn(move |_, _| Some(look_online(&gate).map_or_else(Step::Failed, Step::Found)));
    }

    fn pick_file(&mut self) {
        let (gate, slots) = (self.gate(), self.slots.clone());
        self.spawn(move |_, _| {
            let picked: PathBuf = pick::file()?;
            let taken = bundle::from_path(&picked, &gate).and_then(|release| {
                let staged = fetch(&release, slots, &|_| {})?;
                Ok(Step::Ready { version: release.version, staged })
            });
            Some(taken.unwrap_or_else(Step::Failed))
        });
    }

    fn get(&mut self) {
        let Step::Found(release) = std::mem::take(&mut self.step) else { return };
        let version = release.version.clone();
        self.set(Step::Loading { version: version.clone(), percent: 0 });
        let slots = self.slots.clone();
        self.spawn(move |ui, number| {
            let moved = |percent| {
                let version = release.version.clone();
                let _ = ui.upgrade_in_event_loop(move |_| with(|u| {
                    if u.wanted == number { u.set(Step::Loading { version, percent }); }
                }));
            };
            Some(match fetch(&release, slots, &moved) {
                Ok(staged) => Step::Ready { version, staged },
                Err(fault) => Step::Failed(fault),
            })
        });
    }

    fn install(&mut self, arabic: bool) {
        let Step::Ready { staged, .. } = std::mem::take(&mut self.step) else { return };
        match staged.swap() {
            Ok(slots) if guard::hand_over(&slots, arabic) => { let _ = slint::quit_event_loop(); }
            _ => self.set(Step::Failed(Fault::Disk)),
        }
    }
}

/// `busy` says whether a transfer runs: then nothing here may start.
pub fn wire(ui: &MainWindow, paths: AppPaths, rolled_back: bool, busy: impl Fn() -> bool + Clone + 'static) {
    let Ok(exe) = std::env::current_exe() else { return };
    let step = if rolled_back { Step::Failed(Fault::RolledBack) } else { Step::Idle };
    let updater = Updater { ui: ui.as_weak(), paths, slots: Slots::of(&exe), step, wanted: 0, told_busy: false };
    UPDATER.with(|slot| *slot.borrow_mut() = Some(updater));
    let weak = ui.as_weak();
    ui.global::<AppState>().on_update_press(move |press| {
        let arabic = weak.upgrade().is_none_or(|ui| ui.global::<Tr>().get_arabic());
        let refused = press != UpdatePress::Open && busy();
        with(|u| {
            u.told_busy = refused;
            match press {
                // What was found or fetched already stays.
                _ if refused => if let Some(ui) = weak.upgrade() { u.show(&ui, arabic); },
                UpdatePress::Open => u.open(),
                UpdatePress::Check => u.check(),
                UpdatePress::File => u.pick_file(),
                UpdatePress::Get => u.get(),
                UpdatePress::Install => u.install(arabic),
            }
        });
    });
}

/// The sheet was closed: what was found or refused is read, and the next look
/// starts afresh. Work that runs, and a file that is ready, stay.
pub fn left() {
    with(|u| if u.step.is_read() { u.set(Step::Idle); });
}

/// The same step in the language that is on now. Called with every snapshot.
pub fn refresh(ui: &MainWindow, busy: bool, arabic: bool) {
    with(|u| {
        u.settle(busy);
        u.show(ui, arabic);
    });
}
