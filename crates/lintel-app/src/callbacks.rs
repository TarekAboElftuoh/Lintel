//! Every `AppState` callback, wired once so Rows D and E need no edits here.

use lintel_app::drop::Run;
use lintel_app::port::{Command, DeviceId};
use lintel_app::scene::{Rect, SharedScene};
use lintel_app::{AppState, MainWindow, Sheet};
use slint::ComponentHandle;

pub fn wire(ui: &MainWindow, scene: &SharedScene, run: &Run) {
    let app = ui.global::<AppState>();
    let send = |command: Command| {
        let run = run.clone();
        move || run(command.clone())
    };
    app.on_send({
        let (run, ui) = (run.clone(), ui.as_weak());
        move || {
            let Some(ui) = ui.upgrade() else { return };
            let chosen = ui.global::<AppState>().get_selected_id();
            if let Some(peer_key) = DeviceId::paired_key(&chosen) {
                run(Command::Send { peer_key });
            }
        }
    });
    app.on_pause(send(Command::PauseToggle));
    app.on_cancel(send(Command::Abort));
    app.on_qr_new(send(Command::NewQr));
    app.on_own_network({ let run = run.clone(); move |on| run(Command::OwnNetwork(on)) });
    app.on_peer_unpair({
        let run = run.clone();
        move |id| {
            if let Some(peer_key) = DeviceId::paired_key(&id) {
                run(Command::Unpair { peer_key });
            }
        }
    });
    app.on_pair_with({
        let run = run.clone();
        move |id| {
            if let Some(DeviceId::Nearby(nearby_id)) = DeviceId::parse(&id) {
                run(Command::PairWith { nearby_id });
            }
        }
    });
    // The send browser: files and folders together.
    lintel_app::drop::browser::wire(ui, scene, run);
    app.on_remove_item({
        let run = run.clone();
        move |i| run(Command::RemoveItem(i.max(0) as usize))
    });
    app.on_text_add({
        let (run, scene) = (run.clone(), scene.clone());
        move |text| {
            scene.borrow_mut().wave_all();
            run(Command::AddText(text.into()));
        }
    });
    app.on_peer_rename({
        let run = run.clone();
        move |id, name| {
            if let Some(peer_key) = DeviceId::paired_key(&id) {
                run(Command::Rename { peer_key, name: name.into() });
            }
        }
    });
    let entry = |build: fn(u64) -> Command| {
        let run = run.clone();
        move |id: slint::SharedString| if let Ok(id) = id.parse() { run(build(id)) }
    };
    app.on_history_show(entry(|id| Command::Reveal { id }));
    app.on_history_again(entry(|id| Command::SendAgain { id }));
    app.on_history_clear(send(Command::ClearHistory));
    app.on_receive_changed({
        let (run, ui) = (run.clone(), ui.as_weak());
        move || {
            let Some(ui) = ui.upgrade() else { return };
            let app = ui.global::<AppState>();
            // Until the stored prefs are on screen the toggles hold defaults.
            if app.get_prefs_rev() == 0 {
                return;
            }
            run(Command::ReceiveSettings {
                trusted: app.get_receive_trusted(),
                background: app.get_receive_background(),
                clipboard: app.get_receive_clipboard(),
                skip: app.get_receive_skip(),
            });
        }
    });

    app.on_folder_pick({
        let ui = ui.as_weak();
        move || {
            let ui = ui.clone();
            // The system's window blocks until the user has chosen.
            std::thread::spawn(move || {
                let Some(folder) = lintel_app::update::pick::folder() else { return };
                let _ = ui.upgrade_in_event_loop(move |ui| {
                    ui.global::<AppState>().invoke_folder_chosen(folder.to_string_lossy().as_ref().into());
                });
            });
        }
    });
    app.on_folder_chosen({
        let run = run.clone();
        move |folder| run(Command::Folder(Some(folder.as_str().into())))
    });
    app.on_folder_reset(send(Command::Folder(None)));
    app.on_open_site(lintel_app::runtime::reveal::open_site);

    // Each answer quotes the prompt that is on screen right now.
    let answer = |ui: &MainWindow| {
        let (run, ui) = (run.clone(), ui.as_weak());
        move |build: &dyn Fn(&AppState) -> Option<Command>| {
            let Some(ui) = ui.upgrade() else { return };
            let app = ui.global::<AppState>();
            let Some(command) = build(&app) else { return };
            if command.closes_sheet() {
                app.set_sheet(Sheet::None);
            }
            run(command);
        }
    };
    let sas = answer(ui);
    app.on_sas_answer(move |matched| {
        sas(&|app| {
            let attempt_id = app.get_sas_attempt().parse().ok()?;
            Some(Command::SasAnswer { attempt_id, matched })
        });
    });
    let offer = answer(ui);
    app.on_offer_answer(move |accept, conflict| {
        offer(&|app| {
            let peer_key = DeviceId::paired_key(&app.get_offer_peer())?;
            let transfer_id = app.get_offer_transfer().parse().ok()?;
            Some(if accept {
                let conflict = conflict.clamp(0, 2) as u8;
                Command::Accept { peer_key, transfer_id, conflict }
            } else {
                Command::Decline { peer_key, transfer_id }
            })
        });
    });
    app.on_local_page({
        let run = run.clone();
        move |on| run(Command::LocalPage(on))
    });
    let portal = answer(ui);
    app.on_portal_answer(move |allow| {
        portal(&|app| {
            let request_id = app.get_portal_request_id().parse().ok()?;
            Some(Command::PortalAnswer { request_id, allow })
        });
    });

    app.on_device_moved({
        let scene = scene.clone();
        move |index, x, y, width, height| {
            let rect = Rect {
                x,
                y,
                width,
                height,
            };
            scene.borrow_mut().set_device(index.max(0) as usize, rect);
        }
    });
    app.on_calm_moved({
        let scene = scene.clone();
        move |x, y, width, height| {
            let calm = Rect {
                x,
                y,
                width,
                height,
            };
            scene.borrow_mut().calm = calm;
        }
    });
}
