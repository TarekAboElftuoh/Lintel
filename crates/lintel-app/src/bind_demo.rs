//! `--state=` previews: what the live binding can also show, nothing more.

use slint::ComponentHandle;

use super::rows;
use super::text::{device_hint, device_kind, history_row, item_kind};
use crate::format::{ltr, own, sas, size};
use crate::bind_portal;
use crate::port::{Channel, DeviceId, LiveHistory, LivePortal, LiveRoom, RoomState};
use crate::strings::{fill, tr};
use crate::{AppState, DeviceInfo, MainWindow, TrayItem};

pub const PEER: &str = "OnePlus 12R";

/// How many demo devices are connected. In a debug build `LINTEL_DEMO` sets it:
/// `2`, or `0,1,0` to step through the list, one entry every four seconds.
fn connected() -> usize {
    stepped("LINTEL_DEMO").unwrap_or(2)
}

/// The entry of a list like `0,1,2` in `name` whose turn it is.
#[cfg(debug_assertions)]
fn stepped(name: &str) -> Option<usize> {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let steps: Vec<usize> = std::env::var(name).ok()?.split(',').filter_map(|n| n.parse().ok()).collect();
    let at = START.get_or_init(std::time::Instant::now).elapsed().as_secs() as usize / 4;
    steps.get(at).or(steps.last()).copied()
}

#[cfg(not(debug_assertions))]
fn stepped(_: &str) -> Option<usize> {
    None
}

/// Demo devices and tray, all of them paired and connected.
pub fn apply(ui: &MainWindow, arabic: bool) {
    let app = ui.global::<AppState>();
    let paired = |key: u8, name: &str, channel| DeviceInfo {
        id: DeviceId::Paired([key; 32]).encode().into(),
        label: own(name).into(),
        transport: device_hint(&Channel::ALL.map(|c| c == channel || c == Channel::Bluetooth), false, arabic).into(),
        paired: true,
        kind: device_kind(true, name),
        name: name.into(),
        wifi: channel == Channel::Wifi, usb: channel == Channel::Usb, bluetooth: true, direct: false,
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
    if ["LINTEL_DEMO", "LINTEL_MBPS", "LINTEL_SAS"].iter().any(|name| std::env::var_os(name).is_some()) {
        if let Some(bps) = crate::fibre::preview::bytes_per_sec() {
            app.set_speed(super::text::figure(bps).into());
        }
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
    // `LINTEL_SAS=0,1,2` steps through the phases: compare, waiting, matched.
    let phase = stepped("LINTEL_SAS").unwrap_or(0);
    app.set_sas_phase(phase as i32);
    let name = if phase == 2 { PEER } else { "" };
    app.set_sas_name(own(name).into());
    app.set_sas_raw_name(name.into());
    app.set_sas_code(sas(482_916).into());
    crate::bind_live::set_digits(&app, "482 916");
    app.set_sas_transport(tr("route.wifi", arabic).into());
    app.set_sas_time(ltr("1:47").into());
    sheets(&app, arabic);
}

/// Mock content for Row E's sheets.
fn sheets(app: &AppState<'_>, arabic: bool) {
    let size = size(1_600_000_000);
    let title = own("صور الرحلة");
    let values = [
        ("title", title.as_str()),
        ("count", "214"),
        ("size", size.as_str()),
    ];
    app.set_offer_name(fill("offer.title", arabic, &[("name", &own(PEER))]).into());
    app.set_offer_summary(fill("offer.summary", arabic, &values).into());
    app.set_qr_time(ltr("1:47").into());
    bind_portal::apply_room(app, Some(&LiveRoom {
        code: "482913".into(), url: "https://ta13.online/Lintel/#r=482913".into(), state: RoomState::Waiting,
    }), arabic);
    app.set_qr_image(crate::runtime::qr::render_image(b"https://ta13.online/Lintel/#r=482913").unwrap_or_default());
    bind_portal::apply(app, &LivePortal {
        url: "https://192.168.1.2:8443/#".into(), code: "482913".into(), fingerprint: "3F2A 91C4 07BE 55D1".into(),
        pending: Some((1, "192.168.1.7".into())), ..Default::default()
    }, arabic);
    let row = |id, title: &str, name: &str, bytes, received, at| {
        let (title, name) = (title.into(), name.into());
        let entry = LiveHistory { id, title, name, more: u32::from(id == 2) * 2, bytes, received, at, again: !received };
        history_row(&entry, 200_000, arabic)
    };
    app.set_history(rows(vec![
        row(3, "صور الرحلة", PEER, 1_600_000_000, true, 199_980),
        row(2, "مشروع التخرج.zip", PEER, 742_000_000, false, 198_000),
        row(1, "IMG_2041.jpg", "لابتوب الشغل", 6_000_000, true, 20_000),
    ]));
    app.set_trusted(app.get_devices());
    app.set_folder(ltr("C:\\Users\\Tarek\\Downloads\\Lintel").into());
    app.set_cable(true);
}
