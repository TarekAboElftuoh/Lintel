//! `lintel-app [--state=NAME] [--lang=ar|en] [--sheet=connect|sas|...] [--size=WxH]
//! [--browse=FOLDER]`
//! Runs the live engine runtime by default; `--state=NAME` drives the mock port.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod callbacks;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use lintel_app::port::{Command, DeviceId, MockPort, State, UiPort};
use lintel_app::runtime::{LivePort, shell};
use lintel_app::scene::SharedScene;
use lintel_app::{AppState, MainWindow, Sheet, Tr, bind, drop, fibre, strings};
use slint::ComponentHandle;

fn sheet(name: &str) -> Sheet {
    match name {
        "connect" => Sheet::Connect,
        "sas" => Sheet::Sas,
        "offer" => Sheet::Offer,
        "portal" => Sheet::Portal,
        "history" => Sheet::History,
        "receive" => Sheet::Receive,
        "text" => Sheet::Text,
        _ => Sheet::None,
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let cli = shell::CliArgs::from_env();
    if cli.register_context_menu {
        if let Ok(exe) = std::env::current_exe() {
            let _ = shell::register_context_menu(&exe);
        }
        return Ok(());
    }
    if cli.unregister_context_menu {
        let _ = shell::unregister_context_menu();
        return Ok(());
    }
    if !cli.send_paths.is_empty() && cli.state.is_none() && shell::try_forward_send(&cli.send_paths) {
        return Ok(());
    }

    // Must run before the first window. Slint asks for GLES 2.0 by default.
    let backend = slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into());
    if let Err(error) = backend.require_opengl_es_with_version(3, 0).select() {
        eprintln!("OpenGL ES 3.0 unavailable ({error}); using the default backend");
    }
    let ui = MainWindow::new()?;
    let arabic = Rc::new(Cell::new(cli.lang.as_deref() != Some("en")));
    ui.global::<Tr>()
        .on_lookup(|key, arabic| strings::tr(&key, arabic).into());

    let scene = SharedScene::default();
    let mini = Rc::new(drop::mini::MiniController::default());
    let wakeup_slot: Arc<OnceLock<Box<dyn Fn() + Send + Sync>>> = Arc::new(OnceLock::new());
    let notify: Arc<dyn Fn() + Send + Sync> = {
        let slot = wakeup_slot.clone();
        Arc::new(move || {
            if let Some(f) = slot.get() {
                f();
            }
        })
    };

    let port: Rc<RefCell<Box<dyn UiPort>>> = if let Some(wanted) = cli.state.as_deref() {
        let state = State::ALL
            .into_iter()
            .find(|s| s.name() == wanted)
            .unwrap_or_default();
        Rc::new(RefCell::new(Box::new(MockPort::in_state(state))))
    } else {
        Rc::new(RefCell::new(Box::new(LivePort::start(notify))))
    };
    if !cli.send_paths.is_empty() {
        port.borrow_mut().command(Command::AddFiles(cli.send_paths.clone()));
    }

    let refresh = {
        let (ui, port, arabic, mini) = (ui.as_weak(), port.clone(), arabic.clone(), mini.clone());
        let scene = scene.clone();
        Rc::new(move || {
            if let Some(ui) = ui.upgrade() {
                let model = port.borrow().snapshot();
                scene.borrow_mut().update(&model, arabic.get());
                bind::apply(&ui, &model, arabic.get());
                mini.sync_from_main(&ui);
                ui.window().request_redraw();
            }
        })
    };

    let ui_weak_for_loop = ui.as_weak();
    let _ = wakeup_slot.set(Box::new(move || {
        let ui_weak = ui_weak_for_loop.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.window().request_redraw();
            }
        });
    }));

    let run: drop::Run = {
        let (port, refresh) = (port.clone(), refresh.clone());
        Rc::new(move |command| {
            port.borrow_mut().command(command);
            refresh();
        })
    };
    callbacks::wire(&ui, &scene, &run);

    ui.global::<AppState>().on_toggle_language({
        let refresh = refresh.clone();
        move || {
            arabic.set(!arabic.get());
            refresh();
        }
    });

    // Lightweight observer for Slint-side sheet/selection mutations; 0 redraws when idle.
    let last_sheet = Rc::new(Cell::new(Sheet::None));
    let last_selected = Rc::new(RefCell::new(slint::SharedString::new()));
    let last_snapshot = Rc::new(RefCell::new(port.borrow().snapshot()));
    let poll = slint::Timer::default();
    poll.start(slint::TimerMode::Repeated, Duration::from_millis(250), {
        let (ui, port, run, refresh) = (ui.as_weak(), port.clone(), run.clone(), refresh.clone());
        move || {
            let Some(ui) = ui.upgrade() else { return };
            let app = ui.global::<AppState>();
            let cur_sheet = app.get_sheet();
            if cur_sheet != last_sheet.get() {
                last_sheet.set(cur_sheet);
                run(Command::SheetChanged(cur_sheet));
            }
            let cur_sel = app.get_selected_id();
            if cur_sel != *last_selected.borrow() {
                *last_selected.borrow_mut() = cur_sel.clone();
                run(Command::SelectDevice(DeviceId::parse(&cur_sel)));
            }
            let latest = port.borrow().snapshot();
            if *last_snapshot.borrow() != latest {
                *last_snapshot.borrow_mut() = latest;
                refresh();
            }
        }
    });

    refresh();
    if let Some(name) = cli.sheet.as_deref() {
        ui.global::<AppState>().set_sheet(sheet(name));
    }
    if let Some(dir) = cli.browse {
        drop::browser::open(&ui, Some(dir));
    }
    if let Some((w, h)) = cli.size {
        ui.window().set_size(slint::LogicalSize::new(w, h));
    }

    if let Err(error) = fibre::install(ui.as_weak(), scene.clone()) {
        eprintln!("no fibre layer: {error}");
    }
    let _drop_target = drop::attach(ui.as_weak(), scene, run);
    #[cfg(windows)]
    {
        lintel_app::icon::attach(ui.as_weak());
        lintel_app::chrome::attach(ui.as_weak());
    }

    ui.run()
}
