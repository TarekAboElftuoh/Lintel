//! `UiModel` to `AppState`. All text is built here, at display time.

use std::borrow::Cow;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::format::{ltr, own, size, speed};
use crate::port::{Alert, Channel, LiveView, State, UiModel};
use crate::strings::{fill, tr};
use crate::{AppState, MainWindow, RouteInfo, Screen, Theme, Tr};

#[path = "bind_demo.rs"]
mod demo;
#[path = "bind_text.rs"]
pub(crate) mod text;

fn rows<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(items)))
}

fn screen(state: State) -> Screen {
    match state {
        State::Idle => Screen::Idle,
        State::Held => Screen::Held,
        State::Pairing => Screen::Pairing,
        State::Waiting => Screen::Waiting,
        State::Active => Screen::Active,
        State::Degraded => Screen::Degraded,
        State::Stalled => Screen::Stalled,
        State::Verifying => Screen::Verifying,
        State::Done => Screen::Done,
        State::Failed => Screen::Failed,
    }
}

/// What to do next, by who is there. A first device on the network is worth
/// a hint only while nothing was ever paired: later it is a known one waking up.
fn idle_key(model: &UiModel) -> &'static str {
    match &model.live {
        // The headline says it all.
        Some(live) if live.devices.iter().any(|d| d.paired) => "",
        Some(live) if live.trusted.is_empty() && !live.devices.is_empty() => "sub.nearby",
        Some(_) => "sub.idle.none",
        None => "",
    }
}

/// Headline and subline for a model. `peer` is the authenticated name.
pub fn headline(model: &UiModel, peer: &str, arabic: bool) -> (String, String) {
    let state = model.shown_state();
    let key = match state {
        State::Stalled if model.paused => "state.paused".to_string(),
        State::Idle if model.error == Some(2) => "state.declined".to_string(),
        State::Pairing => "state.pairing.sas".to_string(),
        State::Active if model.receiving => "state.active.receive".to_string(),
        State::Active => "state.active.send".to_string(),
        other => format!("state.{}", other.name()),
    };
    let head = fill(&key, arabic, &[("name", &own(peer))]);
    let sub = match state {
        State::Stalled if model.paused => String::new(),
        State::Idle if model.error == Some(2) => String::new(),
        State::Idle => Some(idle_key(model)).filter(|key| !key.is_empty()).map_or_else(String::new, |key| tr(key, arabic)),
        State::Stalled => tr("sub.stalled", arabic),
        State::Done if !model.failed.is_empty() => {
            let count = model.failed.len().to_string();
            fill("sub.done.skipped", arabic, &[("count", &count)])
        }
        State::Done if !peer.is_empty() => {
            let key = if model.receiving { "sub.done.from" } else { "sub.done.to" };
            fill(key, arabic, &[("name", &own(peer))])
        }
        State::Failed => model.error.map_or_else(String::new, |code| {
            let key = format!("error.{code}");
            let text = fill(&key, arabic, &[("side", &tr("side.this", arabic))]);
            if text == key {
                tr("error.unknown", arabic)
            } else {
                text
            }
        }),
        _ => String::new(),
    };
    (head, sub)
}

fn routes(model: &UiModel, arabic: bool) -> Vec<RouteInfo> {
    // Speed words only while bytes can move; otherwise just the route name.
    let moving = matches!(model.shown_state(), State::Active | State::Degraded);
    let total: u64 = model.routes.iter().map(|r| r.bytes_per_sec()).sum();
    // Over the site it may be mobile data, so it is not called Wi-Fi.
    let browser = model.live.as_ref().is_some_and(|live| live.browser);
    let name = |channel: Channel| if browser && channel == Channel::Wifi { "connect.browser" } else { channel.key() };
    Channel::ALL
        .iter()
        .zip(&model.routes)
        .filter(|(_, route)| route.present())
        .map(|(channel, route)| {
            let bps = if moving { route.bytes_per_sec() } else { 0 };
            let text = if route.severed {
                tr("route.severed", arabic)
            } else if bps > 0 {
                speed(bps)
            } else if moving {
                tr("route.spare", arabic)
            } else {
                String::new()
            };
            RouteInfo {
                label: tr(name(*channel), arabic).into(),
                speed: text.into(),
                severed: route.severed,
                kind: *channel as i32,
                lit: bps > 0,
                share: if total == 0 {
                    0.0
                } else {
                    // Coarse, so the bar only moves when there is something to see.
                    (bps as f32 / total as f32 * 50.0).round() / 50.0
                },
            }
        })
        .collect()
}

/// Headline and subline for a state the user must act on. Inline, like the
/// other copy that has no entry in `design/strings.*.json`.
pub fn alert_text(alert: &Alert, arabic: bool) -> (String, String) {
    match alert {
        Alert::VaultUnreadable(path) => {
            let path = ltr(path);
            if arabic {
                ("مش قادرين نفتح الأجهزة المحفوظة".into(), format!("الملف متغيّرش. انقله أو رجّعه وبعدين شغّل Lintel تاني: {path}"))
            } else {
                ("Saved pairings can't be opened".into(), format!("The file was left untouched. Restore or move it, then restart Lintel: {path}"))
            }
        }
        Alert::SaveFailed if arabic => (
            "التغيير متحفظش".into(),
            "مقدرناش نكتب على الديسك، وممكن يرجع القديم بعد إعادة التشغيل.".into(),
        ),
        Alert::SaveFailed => (
            "Change not saved".into(),
            "It could not be written to disk and may be undone after a restart.".into(),
        ),
    }
}

/// What the engine reports. Until its first report nothing is known, so the
/// window shows an empty stage. Only a `--state=` preview gives `None`.
fn reported(model: &UiModel) -> Option<Cow<'_, LiveView>> {
    let starting = || (*model == UiModel::default()).then(|| Cow::Owned(LiveView::default()));
    model.live.as_ref().map(Cow::Borrowed).or_else(starting)
}

/// Pushes one snapshot and the language into the window.
pub fn apply(ui: &MainWindow, model: &UiModel, arabic: bool) {
    ui.global::<Theme>().set_rtl(arabic);
    ui.global::<Tr>().set_arabic(arabic);
    let reported = reported(model);
    let peer = if let Some(live) = &reported {
        crate::bind_live::apply_live(ui, model, live, arabic);
        live.peer_name.as_str()
    } else {
        demo::apply(ui, arabic);
        demo::PEER
    };
    let app = ui.global::<AppState>();
    let alert = reported.as_ref().and_then(|live| live.alert.as_ref());
    let (head, sub) = alert.map_or_else(
        || headline(model, peer, arabic),
        |alert| alert_text(alert, arabic),
    );
    app.set_screen(screen(model.shown_state()));
    app.set_headline(head.into());
    app.set_subline(sub.into());
    app.set_paused(model.paused);
    app.set_peer_label(if peer.is_empty() { SharedString::new() } else { own(peer).into() });
    let bps = if matches!(model.shown_state(), State::Active | State::Degraded) {
        model.routes.iter().map(|r| r.bytes_per_sec()).sum()
    } else {
        0
    };
    let ratio = if model.total == 0 {
        0.0
    } else {
        model.done as f64 / model.total as f64
    };
    app.set_speed(text::figure(bps).into());
    app.set_percent(ltr(&format!("{}%", (ratio * 100.0) as u32)).into());
    app.set_eta(text::left(model.done, model.total, bps, arabic).into());
    app.set_end_note(if model.shown_state() == State::Done && model.total > 0 && model.failed.is_empty() {
        fill("dock.end", arabic, &[("size", &size(model.total))]).into()
    } else {
        SharedString::new()
    });
    app.set_progress(ratio as f32);
    app.set_routes(rows(routes(model, arabic)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{MockPort, UiPort};

    #[test]
    fn a_starting_engine_never_shows_the_preview_devices() {
        let starting = UiModel::default();
        assert!(reported(&starting).is_some_and(|live| live.devices.is_empty() && live.tray.is_empty()));
        for state in State::ALL {
            assert!(reported(&MockPort::in_state(state).snapshot()).is_none(), "{state:?}");
        }
    }
}
