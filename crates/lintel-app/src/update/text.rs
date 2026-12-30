//! What the updater says, built at display time in the language that is on.

use lintel_update::{Refused, VERSION};
use slint::ComponentHandle;

use super::{Fault, Step};
use super::bundle::Source;
use crate::format::{ltr, size};
use crate::strings::{fill, tr};
use crate::{AppState, MainWindow, UpdateStep};

pub(super) fn fault_key(fault: Fault) -> &'static str {
    match fault {
        Fault::Refused(Refused::NoKey) => "update.fail.key",
        Fault::Refused(Refused::BadSignature | Refused::BadManifest) => "update.fail.trust",
        Fault::Refused(Refused::WrongTarget) => "update.fail.target",
        Fault::Refused(Refused::UpToDate) => "update.latest",
        Fault::Refused(Refused::Downgrade) => "update.fail.older",
        Fault::Refused(Refused::Damaged) => "update.fail.damaged",
        Fault::Refused(Refused::NeedsStep) => "update.fail.step",
        Fault::Offline => "update.fail.offline",
        Fault::Missing => "update.fail.missing",
        Fault::Beside => "update.fail.beside",
        Fault::Disk => "update.fail.disk",
        Fault::RolledBack => "update.fail.back",
    }
}

pub(super) fn line(step: &Step, arabic: bool) -> (UpdateStep, String) {
    let with = |key: &str, version: &str, more: &[(&str, &str)]| {
        let version = ltr(version);
        let values: Vec<_> = [("version", version.as_str())].into_iter().chain(more.iter().copied()).collect();
        fill(key, arabic, &values)
    };
    match step {
        Step::Idle => (UpdateStep::Idle, String::new()),
        Step::Checking => (UpdateStep::Checking, tr("update.checking", arabic)),
        Step::Found(release) => (UpdateStep::Found, match release.source {
            Source::Net => with("update.found", &release.version, &[("size", &size(release.exe.size))]),
            _ => with("update.found.local", &release.version, &[]),
        }),
        Step::Loading { version, percent } => {
            (UpdateStep::Loading, with("update.loading", version, &[("percent", &ltr(&format!("{percent}%")))]))
        }
        Step::Ready { version, .. } => (UpdateStep::Ready, with("update.ready", version, &[])),
        // Nothing went wrong, so no other way is offered.
        Step::Failed(fault @ Fault::Refused(Refused::UpToDate)) => (UpdateStep::Idle, tr(fault_key(*fault), arabic)),
        Step::Failed(fault) => (UpdateStep::Failed, tr(fault_key(*fault), arabic)),
    }
}

/// The line of the step, or why the last press did nothing.
pub(super) fn says(step: &Step, told_busy: bool, arabic: bool) -> (UpdateStep, String) {
    let (shown, text) = line(step, arabic);
    (shown, if told_busy { tr("update.busy", arabic) } else { text })
}

pub(super) fn show(ui: &MainWindow, step: &Step, told_busy: bool, arabic: bool) {
    let app = ui.global::<AppState>();
    let (shown, text) = says(step, told_busy, arabic);
    app.set_update_version(fill("update.version", arabic, &[("version", &ltr(VERSION))]).into());
    app.set_update_local(matches!(step, Step::Found(release) if release.source != Source::Net));
    app.set_update_line(text.into());
    app.set_update_step(shown);
}
