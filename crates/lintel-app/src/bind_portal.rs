//! What the sheet for browsers shows.

use crate::AppState;
use crate::format::ltr;
use crate::port::{LivePortal, LiveRoom, RoomState};
use crate::strings::{fill, tr};

/// The state of things in one line: nobody yet, somebody, and what came.
pub fn state(portal: &LivePortal, arabic: bool) -> String {
    let Some(ip) = &portal.connected else { return tr("portal.wait", arabic) };
    let (ip, count) = (ltr(ip), ltr(&portal.received.to_string()));
    let key = if portal.received > 0 { "portal.got" } else { "portal.on" };
    fill(key, arabic, &[("ip", &ip), ("count", &count)])
}

fn spaced(code: &str) -> String {
    code.split_at_checked(3).map(|(a, b)| ltr(&format!("{a} {b}"))).unwrap_or_default()
}

/// The site's room: where the phone goes, its number, and how far it is.
pub fn apply_room(app: &AppState<'_>, room: Option<&LiveRoom>, arabic: bool) {
    let state = room.map(|r| r.state).unwrap_or_default();
    // Until the server knows the number it leads nowhere, so none is shown.
    let shown = room.filter(|_| !matches!(state, RoomState::Joining | RoomState::Offline));
    let address = shown.and_then(|r| r.url.strip_prefix("https://")?.split("/#").next());
    app.set_room_address(address.map(ltr).unwrap_or_default().into());
    app.set_room_code(shown.map(|r| spaced(&r.code)).unwrap_or_default().into());
    app.set_room_on(state == RoomState::Connecting);
    let line = match state {
        RoomState::Joining => "room.join",
        RoomState::Waiting => "room.wait",
        RoomState::Connecting => "room.pair",
        RoomState::Offline => "room.offline",
        RoomState::Failed => "room.failed",
    };
    app.set_room_state(tr(line, arabic).into());
}

pub fn apply(app: &AppState<'_>, portal: &LivePortal, arabic: bool) {
    app.set_portal_local(portal.active);
    // The square code carries a secret behind `#`; what is typed does not.
    let address = portal.url.split("/#").next().unwrap_or_default();
    app.set_portal_address(if address.is_empty() { String::new() } else { ltr(address) }.into());
    app.set_portal_code(spaced(&portal.code).into());
    app.set_portal_fingerprint(ltr(&portal.fingerprint).into());
    app.set_portal_state(state(portal, arabic).into());
    app.set_portal_on(portal.connected.is_some());
    let pending = portal.pending.as_ref();
    app.set_portal_request_id(pending.map(|(id, _)| id.to_string()).unwrap_or_default().into());
    let question = pending.map(|(_, ip)| fill("portal.request", arabic, &[("ip", &ltr(ip))]));
    app.set_portal_request(question.unwrap_or_default().into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_follows_the_browser() {
        let mut portal = LivePortal { active: true, ..Default::default() };
        assert_eq!(state(&portal, false), tr("portal.wait", false));
        portal.connected = Some("192.168.1.7".into());
        assert!(state(&portal, false).contains("192.168.1.7"));
        portal.received = 3;
        assert!(state(&portal, false).contains('3') && state(&portal, true).contains('3'));
    }
}
