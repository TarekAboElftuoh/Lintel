//! What the sheet for browsers shows.

use crate::AppState;
use crate::format::ltr;
use crate::port::LivePortal;
use crate::strings::{fill, tr};

/// The state of things in one line: nobody yet, somebody, and what came.
pub fn state(portal: &LivePortal, arabic: bool) -> String {
    let Some(ip) = &portal.connected else { return tr("portal.wait", arabic) };
    let (ip, count) = (ltr(ip), ltr(&portal.received.to_string()));
    let key = if portal.received > 0 { "portal.got" } else { "portal.on" };
    fill(key, arabic, &[("ip", &ip), ("count", &count)])
}

pub fn apply(app: &AppState<'_>, portal: &LivePortal, arabic: bool) {
    // The square code carries a secret behind `#`; what is typed does not.
    let address = portal.url.split("/#").next().unwrap_or_default();
    app.set_portal_address(if address.is_empty() { String::new() } else { ltr(address) }.into());
    let code = portal.code.split_at_checked(3).map(|(a, b)| ltr(&format!("{a} {b}"))).unwrap_or_default();
    app.set_portal_code(code.into());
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
