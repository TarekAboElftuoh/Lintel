//! The real Windows runtime without its window, for checks against a phone:
//! `drive DATA_FOLDER`, then one command per line on standard input.
//! `connect` `code` `close` open and close pairing, `pair [usb|wifi]` dials the
//! first device nearby, `match`, `send PATH`, `pause`, `cancel`, `accept`,
//! `own [off]` ("No router"), `qr FILE`, `portal`, `allow`, `clip on|off`, `folder [PATH]`, `unpair`, `show`, `quit`.

use std::io::BufRead;
use std::sync::Arc;
use std::time::Instant;

use lintel_app::Sheet;
use lintel_app::drop::Payload;
use lintel_app::port::{Channel, Command, DeviceId, LiveView, State, UiPort};
use lintel_app::runtime::LivePort;
use lintel_app::runtime::paths::AppPaths;

fn line(view: &LiveView, state: State, done: u64, total: u64) -> String {
    let near: Vec<_> = view.devices.iter().map(|d| format!("{}:{:?}", if d.paired { &d.label } else { "?" }, d.channel)).collect();
    let sas = view.sas.as_ref().map(|s| format!(" code {} phase {}", s.code, s.phase)).unwrap_or_default();
    let offer = view.offer.as_ref().map(|o| format!(" offer {}", o.title)).unwrap_or_default();
    let portal = if view.portal.active { format!(" portal {} asks {:?}", view.portal.url, view.portal.pending) } else { String::new() };
    format!("{state:?} {done}/{total} cable={} known={} near={near:?}{sas}{offer}{portal}", view.cable, view.trusted.len())
}

fn main() -> std::io::Result<()> {
    let Some(dir) = std::env::args().nth(1).map(std::path::PathBuf::from) else {
        return Err(std::io::Error::other("name a data folder"));
    };
    let paths = AppPaths {
        portable: true, vault: dir.join("vault.dpapi"), inbox: dir.join("Received"), temp_dir: dir.join("tmp"),
        pipe_name: format!(r"\\.\pipe\Lintel-drive-{}", std::process::id()), data_dir: dir,
    };
    let mut port = LivePort::start_with_app_paths(paths, Arc::new(|| {}))?;
    let (tx, commands) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for text in std::io::stdin().lock().lines().map_while(Result::ok) { if tx.send(text).is_err() { return; } }
    });
    let (start, mut last, mut routes) = (Instant::now(), String::new(), Vec::new());
    loop {
        let model = port.snapshot();
        let view = model.live.clone().unwrap_or_default();
        let now = line(&view, model.state, if model.state == State::Done { model.done } else { 0 }, model.total);
        let up: Vec<_> = Channel::ALL.iter().zip(&model.routes).filter(|(_, r)| r.present())
            .map(|(c, r)| format!("{c:?}{}", if r.severed { " lost" } else { "" })).collect();
        if now != last || up != routes {
            println!("[{:7.2}] {now} routes={up:?}", start.elapsed().as_secs_f64());
            (last, routes) = (now, up);
        }
        if matches!(model.state, State::Active | State::Degraded) && start.elapsed().as_millis() % 1000 < 60 {
            let speeds: Vec<_> = model.routes.iter().map(|r| r.bytes_per_sec() / 100_000).map(|n| n as f64 / 10.0).collect();
            println!("[{:7.2}]   {} MB, MB/s {speeds:?}", start.elapsed().as_secs_f64(), model.done / 1_000_000);
        }
        if let Ok(text) = commands.recv_timeout(std::time::Duration::from_millis(50)) {
            let (word, rest) = text.trim().split_once(' ').unwrap_or((text.trim(), ""));
            let key = view.trusted.first().and_then(|(id, _)| DeviceId::paired_key(id));
            let command = match (word, key) {
                ("connect", _) => Some(Command::SheetChanged(Sheet::Connect)),
                ("code", _) => Some(Command::SheetChanged(Sheet::Sas)),
                ("portal", _) => Some(Command::SheetChanged(Sheet::Portal)),
                ("close", _) => Some(Command::SheetChanged(Sheet::None)),
                ("pair", _) => view.devices.iter()
                    .filter(|d| !d.paired && (rest.is_empty() || format!("{:?}", d.channel).eq_ignore_ascii_case(rest)))
                    .find_map(|d| match DeviceId::parse(&d.id) { Some(DeviceId::Nearby(id)) => Some(Command::PairWith { nearby_id: id }), _ => None }),
                ("match", _) => view.sas.as_ref().map(|s| Command::SasAnswer { attempt_id: s.attempt_id, matched: true }),
                ("allow", _) => view.portal.pending.as_ref().map(|p| Command::PortalAnswer { request_id: p.0, allow: true }),
                ("add", _) => Some(Command::AddFiles(vec![rest.into()])),
                ("send", Some(peer_key)) => Some(Command::SendTo { peer_key, payload: Payload::Files(vec![rest.into()]) }),
                ("unpair", Some(peer_key)) => Some(Command::Unpair { peer_key }),
                ("accept", _) => view.offer.as_ref().map(|o| Command::Accept { peer_key: o.peer_key, transfer_id: o.transfer_id, conflict: 0 }),
                ("clip", _) => Some(Command::ReceiveSettings { trusted: true, background: true, clipboard: rest == "on", skip: false }),
                ("folder", _) => Some(Command::Folder((!rest.is_empty()).then(|| rest.into()))),
                ("pause", _) => Some(Command::PauseToggle),
                ("cancel", _) => Some(Command::Abort),
                ("own", _) => Some(Command::OwnNetwork(rest != "off")),
                // The code itself goes into a file: it is a secret for two minutes.
                ("qr", _) => { if let Some(code) = &view.qr_payload { std::fs::write(rest, code)?; } None }
                ("show", _) => { last.clear(); None }
                ("quit", _) => return Ok(()),
                _ => { println!("? {text}"); None }
            };
            match command { Some(c) => port.command(c), None => println!("nothing done for {word}") }
        }
    }
}
