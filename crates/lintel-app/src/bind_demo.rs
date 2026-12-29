//! `--state=` previews: what the live binding can also show, nothing more.

use slint::ComponentHandle;

use super::rows;
use super::text::{device_hint, device_kind, item_kind};
use crate::format::{ltr, own, sas, size};
use crate::port::{Channel, DeviceId};
use crate::strings::{fill, tr};
use crate::{AppState, DeviceInfo, HistoryRow, MainWindow, TrayItem};

pub const PEER: &str = "OnePlus 12R";

/// How many demo devices are connected. In a debug build `LINTEL_DEMO` sets it:
/// `2`, or `0,1,0` to step through the list, one entry every four seconds.
fn connected() -> usize {
    #[cfg(debug_assertions)]
    if let Ok(steps) = std::env::var("LINTEL_DEMO") {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let at = START.get_or_init(std::time::Instant::now).elapsed().as_secs() as usize / 4;
        let steps: Vec<usize> = steps.split(',').filter_map(|n| n.parse().ok()).collect();
        return steps.get(at).or(steps.last()).copied().unwrap_or(0);
    }
    2
}

/// Demo devices and tray, all of them paired and connected.
pub fn apply(ui: &MainWindow, arabic: bool) {
    let app = ui.global::<AppState>();
    let paired = |key: u8, name: &str, channel| DeviceInfo {
        id: DeviceId::Paired([key; 32]).encode().into(),
        label: own(name).into(),
        transport: device_hint(channel, false, arabic).into(),
        paired: true,
        kind: device_kind(true, name),
    };
    let mut devices = vec![
        paired(0, PEER, Channel::Wifi),
        paired(1, "لابتوب الشغل", Channel::Usb),
        paired(2, "Galaxy Tab S9", Channel::Wifi),
    ];
    devices.truncate(connected());
    if app.get_selected_id().is_empty() {
        app.set_selected_id(DeviceId::Paired([0; 32]).encode().into());
    }
    app.set_selected_row(if devices.is_empty() { -1 } else { 0 });
    app.set_devices(rows(devices));
    app.set_nearby(rows(vec![DeviceInfo {
        id: DeviceId::Nearby([0; 16]).encode().into(),
        label: fill("device.pair", arabic, &[("route", &tr("route.wifi", arabic))]).into(),
        kind: device_kind(false, ""),
        ..Default::default()
    }]));
    #[cfg(debug_assertions)]
    if std::env::var_os("LINTEL_DEMO").is_some() {
        let ui = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(250), move || {
            if let Some(ui) = ui.upgrade() { apply(&ui, ui.global::<crate::Tr>().get_arabic()) }
        });
    }
    app.set_selected_paired_name(own(PEER).into());
    let item = |name: &str, bytes| TrayItem {
        name: own(name).into(),
        detail: size(bytes).into(),
        kind: item_kind(name),
    };
    app.set_tray(rows(vec![
        item("صور الساحل.zip", 3_100_000_000),
        item("فيديو الفرح.mp4", 1_100_000_000),
    ]));
    app.set_send_label(fill("dock.send", arabic, &[("size", &size(4_200_000_000))]).into());
    app.set_sas_code(sas(482_916).into());
    let via = fill("route.via", arabic, &[("route", &tr("route.wifi", arabic))]);
    app.set_sas_transport(via.into());
    app.set_sas_time(fill("sas.expires", arabic, &[("time", &ltr("1:47"))]).into());
    sheets(&app, arabic);
}

/// Mock content for Row E's sheets.
fn sheets(app: &AppState<'_>, arabic: bool) {
    let expires = |key: &str| fill(key, arabic, &[("time", &ltr("1:47"))]).into();
    let size = size(1_600_000_000);
    let title = own("صور الرحلة");
    let values = [
        ("title", title.as_str()),
        ("count", "214"),
        ("size", size.as_str()),
    ];
    app.set_offer_name(fill("offer.title", arabic, &[("name", &own(PEER))]).into());
    app.set_offer_summary(fill("offer.summary", arabic, &values).into());
    app.set_qr_time(expires("qr.expires"));
    app.set_portal_link(ltr("https://192.168.1.2:8443/").into());
    app.set_portal_fingerprint(ltr("3F2A 91C4 07BE 55D1").into());
    app.set_portal_time(expires("portal.expires"));
    let ip = ltr("192.168.1.7");
    app.set_portal_request(fill("portal.request", arabic, &[("ip", &ip)]).into());
    let row = |name: &str, bytes| HistoryRow {
        name: own(name).into(),
        detail: crate::format::size(bytes).into(),
    };
    app.set_history(rows(vec![row("مشروع التخرج.zip", 742_000_000), row("IMG_2041.jpg", 6_000_000)]));
}
