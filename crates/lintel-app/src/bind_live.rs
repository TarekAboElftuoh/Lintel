//! Live-backend binding from `LiveView` into Slint `AppState`.

use std::rc::Rc;

use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::bind::text::{device_hint, device_kind, history_row, item_detail, item_kind};
use crate::format::{ltr, middle_ellipsis, own, size};
use crate::port::{Channel, DeviceId, LiveDevice, LiveView, UiModel};
use crate::runtime::qr;
use crate::strings::{fill, tr};
use crate::{AppState, DeviceInfo, MainWindow, Sheet, TrayItem};

fn rows<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(items)))
}

/// New rows, or `None` when they are what is shown already: a new model would
/// throw away a name that is being typed, and disarm a button.
fn changed<T: Clone + PartialEq + 'static>(shown: &ModelRc<T>, items: Vec<T>) -> Option<ModelRc<T>> {
    (!shown.iter().eq(items.iter().cloned())).then(|| rows(items))
}

fn mmss(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

pub fn apply_live(ui: &MainWindow, _model: &UiModel, live: &LiveView, arabic: bool) {
    let app = ui.global::<AppState>();

    // The stage and every row number count connected, paired devices only.
    let devices: Vec<&LiveDevice> = live.devices.iter().filter(|d| d.paired).collect();
    let chosen_now = app.get_selected_id();
    app.set_devices(rows(devices.iter().map(|d| {
        let synced = live.prefs.clipboard && d.id == chosen_now.as_str();
        DeviceInfo {
            id: d.id.as_str().into(),
            label: own(&d.label).into(),
            transport: device_hint(&d.lanes, synced, arabic).into(),
            paired: true,
            kind: device_kind(true, &d.label),
            name: d.label.as_str().into(),
            wifi: d.lanes[0], usb: d.lanes[1], direct: d.lanes[2], bluetooth: d.lanes[3],
        }
    }).collect()));
    // Not paired: no name to show, so the row says what it does.
    app.set_nearby(rows(live.devices.iter().filter(|d| !d.paired).map(|d| DeviceInfo {
        id: d.id.as_str().into(),
        label: fill("device.pair", arabic, &[("route", &tr(d.channel.key(), arabic))]).into(),
        kind: device_kind(false, ""),
        usb: d.channel == Channel::Usb,
        ..Default::default()
    }).collect()));
    let trusted = live.trusted.iter().map(|(id, name)| DeviceInfo {
        id: id.as_str().into(),
        label: own(name).into(),
        paired: true,
        kind: device_kind(true, name),
        name: name.as_str().into(),
        ..Default::default()
    });
    if let Some(rows) = changed(&app.get_trusted(), trusted.collect()) { app.set_trusted(rows); }

    let tray: Vec<TrayItem> = live
        .tray
        .iter()
        .map(|item| TrayItem {
            name: own(&item.name).into(),
            detail: item_detail(item.bytes, item.folder, arabic).into(),
            kind: if item.folder { 3 } else { item_kind(&item.name) },
        })
        .collect();
    app.set_tray(rows(tray));
    // No size until a folder in the tray is counted.
    app.set_send_label(match live.tray_total_bytes {
        0 => tr("dock.send.empty", arabic).into(),
        bytes => fill("dock.send", arabic, &[("size", &size(bytes))]).into(),
    });

    if app.get_choice_seq() != live.choice.0 {
        app.set_choice_seq(live.choice.0);
        app.set_selected_id(live.choice.1.as_str().into());
    }
    // A device that is no longer paired cannot stay the choice.
    if !app.get_selected_id().is_empty() && !live.trusted.iter().any(|(id, _)| *id == app.get_selected_id().as_str()) {
        app.set_selected_id(SharedString::new());
    }
    // A fresh pairing becomes the selection, so held files can be sent.
    if let Some(sas) = &live.sas
        && sas.phase == 2
        && app.get_sas_phase() != 2
    {
        app.set_selected_id(sas.peer_id.as_str().into());
    }
    // One trusted device and no choice yet: it is the choice, as in the
    // prototype. Two or more are never guessed at. Sending still takes a tap.
    let mut trusted = devices.iter();
    if app.get_selected_id().is_empty()
        && let (Some(only), None) = (trusted.next(), trusted.next())
    {
        app.set_selected_id(only.id.as_str().into());
    }
    let chosen = app.get_selected_id();
    let row = devices.iter().position(|d| d.id == chosen.as_str());
    app.set_selected_row(row.map_or(-1, |row| row as i32));
    let paired_name = row.map(|row| own(&devices[row].label));
    app.set_can_send(paired_name.is_some());
    app.set_selected_paired_name(paired_name.unwrap_or_default().into());

    // Each prompt's identity is set in the same pass as the text it describes.
    if let Some(sas) = &live.sas {
        app.set_sas_attempt(sas.attempt_id.to_string().into());
        app.set_sas_phase(i32::from(sas.phase));
        app.set_sas_name(own(&sas.matched_name).into());
        app.set_sas_raw_name(sas.matched_name.as_str().into());
        app.set_sas_peer(sas.peer_id.as_str().into());
        app.set_sas_code(ltr(&sas.code).into());
        app.set_sas_transport(tr(sas.channel.key(), arabic).into());
        app.set_sas_time(ltr(&mmss(sas.remaining_secs)).into());
    } else {
        app.set_sas_phase(4);
        for clear in [
            AppState::set_sas_attempt, AppState::set_sas_name, AppState::set_sas_peer,
            AppState::set_sas_code, AppState::set_sas_transport, AppState::set_sas_time,
        ] {
            clear(&app, SharedString::new());
        }
    }

    if let Some(offer) = &live.offer {
        let total = size(offer.bytes);
        let title = own(&offer.title);
        let count = offer.entries.to_string();
        let vals = [("title", title.as_str()), ("count", count.as_str()), ("size", total.as_str())];
        app.set_offer_peer(DeviceId::Paired(offer.peer_key).encode().into());
        app.set_offer_transfer(offer.transfer_id.to_string().into());
        app.set_offer_name(fill("offer.title", arabic, &[("name", &own(&offer.peer_name))]).into());
        let summary = if offer.entries == 1 { "offer.one" } else { "offer.summary" };
        app.set_offer_summary(fill(summary, arabic, &vals).into());
    }

    // Read once: re-reading on every snapshot would undo a fresh toggle.
    if app.get_prefs_rev() != live.prefs_rev {
        app.set_prefs_rev(live.prefs_rev);
        app.set_receive_trusted(live.prefs.trusted);
        app.set_receive_background(live.prefs.background);
        app.set_receive_clipboard(live.prefs.clipboard);
        app.set_receive_skip(live.prefs.skip);
    }

    app.set_folder(ltr(&middle_ellipsis(&live.prefs.folder, 46)).into());
    app.set_folder_custom(live.prefs.custom_folder);
    app.set_cable(live.cable);
    app.set_no_wifi(live.no_wifi);
    app.set_qr_time(ltr(&mmss(live.qr_remaining_secs)).into());

    app.set_portal_link(ltr(&live.portal.url).into());
    app.set_portal_fingerprint(ltr(&live.portal.fingerprint).into());
    app.set_portal_time(ltr(&mmss(live.portal.remaining_secs)).into());
    let (request_id, request) = live
        .portal
        .pending
        .as_ref()
        .map(|(id, ip)| (id.to_string(), fill("portal.request", arabic, &[("ip", &ltr(ip))])))
        .unwrap_or_default();
    app.set_portal_request_id(request_id.into());
    app.set_portal_request(request.into());

    let qr_img = if app.get_sheet() == Sheet::Portal && live.portal.active {
        qr::render_image(live.portal.url.as_bytes()).unwrap_or_default()
    } else if let Some(bytes) = &live.qr_payload {
        qr::render_image(bytes).unwrap_or_default()
    } else {
        Image::default()
    };
    app.set_qr_image(qr_img);

    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let history = live.history.iter().map(|h| history_row(h, now, arabic)).collect();
    if let Some(rows) = changed(&app.get_history(), history) { app.set_history(rows); }

    if let Some(sheet) = live.open_sheet
        && app.get_sheet_seq() != live.sheet_seq
    {
        app.set_sheet_seq(live.sheet_seq);
        app.set_sheet(sheet);
    }
}
