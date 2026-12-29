//! The swap on real files, the guard's decisions, and what is said about them.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use lintel_update::{Hasher, Keyring, MANIFEST_NAME, Refused, SIGNATURE_NAME, hex, sign};

use super::args::UpdateArgs;
use super::bundle::{Gate, Source, find, from_path};
use super::guard::{Host, Outcome, supervise};
use super::health::{Listener, report};
use super::stage::Slots;
use super::start::{highest, remember, well};
use super::{Fault, Step, fetch, text, zip};
use crate::port::{Alert, LiveView, UiModel};

const SEED: [u8; 32] = [5; 32];
const NEW: &[u8] = b"the new program";

struct Bench(PathBuf);

impl Bench {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("lintel-update-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("app")).unwrap();
        fs::write(dir.join("app/Lintel.exe"), b"the old program").unwrap();
        Self(dir)
    }

    fn slots(&self) -> Slots {
        Slots::of(&self.0.join("app/Lintel.exe"))
    }

    /// A folder as it is published: exe, Portable zip, manifest, signature.
    fn release(&self, folder: &str, version: &str, build: u64) -> PathBuf {
        let dir = self.0.join(folder);
        fs::create_dir_all(&dir).unwrap();
        let packed = zip::pack("Lintel.exe", NEW, true);
        let row = |kind: &str, name: &str, data: &[u8]| {
            fs::write(dir.join(name), data).unwrap();
            let mut hasher = Hasher::default();
            hasher.update(data);
            let (size, sha) = hasher.finish();
            format!(r#"{{"target":"windows-x64","kind":"{kind}","name":"{name}","size":{size},"sha256":"{}"}}"#, hex(&sha))
        };
        let files = [row("exe", "new.exe", NEW), row("portable-zip", "new.zip", &packed)].join(",");
        let raw = format!(r#"{{"schema":1,"app":"online.ta13.lintel","version":"{version}","build":{build},"files":[{files}]}}"#);
        fs::write(dir.join(MANIFEST_NAME), &raw).unwrap();
        fs::write(dir.join(SIGNATURE_NAME), sign(&SEED, raw.as_bytes()).1).unwrap();
        dir
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn gate() -> Gate {
    Gate { keys: Keyring::of(&[sign(&SEED, b"").0]), installed: 1_000, highest: 0 }
}

#[test]
fn an_exe_or_a_zip_is_swapped_in_and_put_back() {
    let bench = Bench::new("swap");
    let dir = bench.release("in", "2.0.0", 2_000_000);
    for name in ["new.exe", "new.zip", MANIFEST_NAME] {
        let release = from_path(&dir.join(name), &gate()).unwrap();
        let slots = fetch(&release, bench.slots(), &|_| {}).unwrap().swap().unwrap();
        assert_eq!(fs::read(&slots.exe).unwrap(), NEW, "{name}");
        assert_eq!(fs::read(&slots.old).unwrap(), b"the old program");
        assert_eq!(Slots::of_guard(&slots.old), Some(slots.clone()));
        slots.restore().unwrap();
        assert_eq!(fs::read(&slots.exe).unwrap(), b"the old program");
        assert!(![&slots.new, &slots.old, &slots.bad].iter().any(|p| p.exists()));
        assert!(slots.restore().is_err(), "nothing to go back to, and nothing lost");
        assert!(slots.exe.exists());
    }
    assert_eq!(Slots::of_guard(&bench.slots().exe), None, "only X.old is a guard");
}

#[test]
fn a_changed_file_never_gets_beside_the_exe() {
    let bench = Bench::new("changed");
    let dir = bench.release("in", "2.0.0", 2_000_000);
    fs::write(dir.join("new.exe"), b"the bad program").unwrap();
    let mut packed = fs::read(dir.join("new.zip")).unwrap();
    packed[40] ^= 1;
    fs::write(dir.join("new.zip"), packed).unwrap();
    for name in ["new.exe", "new.zip"] {
        let release = from_path(&dir.join(name), &gate()).unwrap();
        assert_eq!(fetch(&release, bench.slots(), &|_| {}).err(), Some(Refused::Damaged.into()), "{name}");
        assert!(!bench.slots().new.exists());
    }
    fs::write(dir.join("new.exe"), [NEW, b" and more"].concat()).unwrap();
    let release = from_path(&dir.join("new.exe"), &gate()).unwrap();
    assert_eq!(fetch(&release, bench.slots(), &|_| {}).err(), Some(Refused::Damaged.into()));
    assert_eq!(fs::read(bench.slots().exe).unwrap(), b"the old program");
}

#[cfg(windows)]
#[test]
fn a_checked_file_cannot_be_written_before_the_swap() {
    let bench = Bench::new("held");
    let dir = bench.release("in", "2.0.0", 2_000_000);
    let staged = fetch(&from_path(&dir, &gate()).unwrap(), bench.slots(), &|_| {}).unwrap();
    assert!(fs::write(bench.slots().new, b"swapped later").is_err());
    assert_eq!(fs::read(staged.swap().unwrap().exe).unwrap(), NEW);
}

#[test]
fn received_files_are_searched_for_the_newest_genuine_release() {
    let bench = Bench::new("inbox");
    assert_eq!(find(&bench.0, &gate()), None);
    bench.release("a", "2.0.0", 2_000_000);
    let best = bench.release("b", "2.1.0", 2_001_000);
    bench.release("old", "0.0.9", 9);
    let forged = bench.release("forged", "9.0.0", 9_000_000);
    fs::write(forged.join(SIGNATURE_NAME), [1; 64]).unwrap();
    let found = find(&bench.0, &gate()).unwrap();
    assert_eq!((found.version.as_str(), found.source), ("2.1.0", Source::Exe(best.join("new.exe"))));
    assert_eq!(from_path(&forged, &gate()), Err(Refused::BadSignature.into()));
    let old = Gate { installed: 3_000_000, ..gate() };
    assert_eq!(from_path(&best, &old), Err(Refused::Downgrade.into()));
    fs::remove_file(best.join(SIGNATURE_NAME)).unwrap();
    assert_eq!(from_path(&best, &gate()), Err(Fault::Beside));
}

#[derive(Default)]
struct Fake { parent: bool, starts: bool, well: bool, restores: bool, did: Vec<&'static str> }

impl Host for Fake {
    fn parent_left(&mut self) -> bool { self.parent }
    fn start_new(&mut self) -> bool { self.did.push("new"); self.starts }
    fn reported_well(&mut self) -> bool { self.well }
    fn stop_new(&mut self) { self.did.push("stop"); }
    fn restore(&mut self) -> bool { self.did.push("restore"); self.restores }
    fn start_old(&mut self) { self.did.push("old"); }
}

#[test]
fn the_guard_keeps_a_good_start_and_undoes_every_other() {
    let run = |parent, starts, well, restores| {
        let mut host = Fake { parent, starts, well, restores, did: Vec::new() };
        (supervise(&mut host), host.did)
    };
    assert_eq!(run(true, true, true, true), (Outcome::Updated, vec!["new"]));
    let undone = vec!["new", "stop", "restore", "old"];
    assert_eq!(run(true, true, false, true), (Outcome::RolledBack, undone.clone()), "crashed or silent");
    assert_eq!(run(true, false, false, true), (Outcome::RolledBack, undone.clone()), "would not start");
    assert_eq!(run(true, true, false, false), (Outcome::OldStartedInPlace, undone));
    assert_eq!(run(false, true, true, true), (Outcome::CalledOff, vec!["restore"]), "two copies never run");
}

#[cfg(windows)]
#[test]
fn only_the_right_token_counts_as_a_report() {
    let token = |digit: &str| digit.repeat(32);
    let mut listener = Listener::open(&token("a")).unwrap();
    let said = std::thread::spawn(move || report(&"a".repeat(32)));
    assert!(listener.wait(Duration::from_secs(10), || true));
    assert!(said.join().unwrap());
    let mut silent = Listener::open(&token("b")).unwrap();
    assert!(!silent.wait(Duration::from_millis(200), || true), "too late");
    let begun = Instant::now();
    assert!(!silent.wait(Duration::from_secs(60), || false), "it died");
    assert!(begun.elapsed() < Duration::from_secs(30));
    assert!(!report(&token("c")) && !report(r"..\other") && Listener::open("short").is_none());
}

#[test]
fn a_start_counts_only_with_an_open_vault() {
    let with = |alert| UiModel { live: Some(LiveView { alert, ..Default::default() }), ..Default::default() };
    assert_eq!(well(&UiModel::default()), None);
    assert_eq!(well(&with(None)), Some(true));
    assert_eq!(well(&with(Some(Alert::VaultUnreadable("x".into())))), Some(false));
    let bench = Bench::new("highest");
    assert_eq!(highest(&bench.0), 0);
    for (build, kept) in [(5, 5), (3, 5), (9, 9)] {
        remember(&bench.0, build);
        assert_eq!(highest(&bench.0), kept);
    }
}

#[test]
fn arguments_and_words() {
    let parse = |args: &[&str]| UpdateArgs::parse(args.iter().map(|a| a.to_string()));
    assert_eq!(parse(&["--update-guard=12", "--lang=en"]), UpdateArgs { guard: Some(12), lang: Some("en".into()), ..Default::default() });
    assert_eq!(parse(&["--send", "--update-guard=12"]), UpdateArgs::default(), "a file name is no option");
    let refused = [Refused::NoKey, Refused::BadSignature, Refused::BadManifest, Refused::WrongTarget,
        Refused::UpToDate, Refused::Downgrade, Refused::Damaged, Refused::NeedsStep].map(Fault::Refused);
    let faults = [Fault::Offline, Fault::Missing, Fault::Beside, Fault::Disk, Fault::RolledBack];
    for fault in refused.into_iter().chain(faults) {
        for arabic in [true, false] {
            let said = text::line(&Step::Failed(fault), arabic).1;
            assert!(!said.starts_with("update."), "{said}");
        }
    }
}

/// A snapshot comes four times a second during a transfer, each with a refresh.
#[test]
fn a_press_refused_for_a_transfer_is_explained_until_it_ends() {
    let slots = Slots::of(std::path::Path::new("Lintel.exe"));
    let mut updater = super::Updater {
        ui: slint::Weak::default(), paths: crate::runtime::paths::AppPaths::detect().unwrap(),
        slots, step: Step::Checking, wanted: 0, told_busy: true,
    };
    let mut line = |busy| {
        updater.settle(busy);
        text::says(&updater.step, updater.told_busy, false).1
    };
    assert_eq!([line(true), line(true)], ["Wait for the transfer to finish"; 2]);
    assert_eq!([line(false), line(true)], ["Asking GitHub"; 2], "over, and not said again by itself");
}

#[test]
fn a_closed_sheet_forgets_an_answer_but_no_work() {
    assert!(Step::Failed(Fault::Missing).is_read() && Step::Failed(Fault::RolledBack).is_read());
    assert!(!Step::Checking.is_read() && !Step::Loading { version: "2.0.0".into(), percent: 5 }.is_read());
    let bench = Bench::new("left");
    let release = from_path(&bench.release("in", "2.0.0", 2_000_000), &gate()).unwrap();
    let staged = fetch(&release, bench.slots(), &|_| {}).unwrap();
    assert!(!Step::Ready { version: "2.0.0".into(), staged }.is_read() && Step::Found(release).is_read());
}
