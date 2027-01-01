//! `lintel-app [--state=NAME] [--lang=ar|en] [--sheet=connect|sas|...] [--size=WxH]
//! [--browse=FOLDER]`
//! Runs the live engine runtime by default; `--state=NAME` drives the mock port.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod callbacks;
mod watch;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

use lintel_app::fibre::presence::Presence;
use lintel_app::port::{Command, MockPort, State, UiPort};
use lintel_app::runtime::{LivePort, paths, shell, store};
use lintel_app::scene::SharedScene;
use lintel_app::{AppState, MainWindow, Sheet, Theme, Tr, bind, drop, fibre, strings, update};
#[cfg(windows)]
use lintel_app::{raise, tray};
use slint::ComponentHandle;

fn sheet(name: &str) -> Sheet {
    match name {
        "connect" => Sheet::Connect,
        "sas" => Sheet::Sas,
        "offer" => Sheet::Offer,
        "portal" => Sheet::Portal,
        "history" => Sheet::History,
        "settings" => Sheet::Settings,
        "device" => Sheet::Device,
        _ => Sheet::None,
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let from = update::args::UpdateArgs::from_env();
    if let Some(parent) = from.guard {
        std::process::exit(update::guard::run(&from, parent));
    }
    let cli = shell::CliArgs::from_env();
    let app_paths = match paths::AppPaths::detect() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Lintel cannot open its data folder: {err}");
            std::process::exit(1);
        }
    };
    if cli.smoke_check {
        if let Err(err) = store::IdentityStore::load_or_create(app_paths.vault.clone()) {
            eprintln!("smoke-check failed: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if cli.register_context_menu {
        if app_paths.portable {
            eprintln!("Context menu registration is disabled in Portable mode.");
            return Ok(());
        }
        if let Ok(exe) = std::env::current_exe() {
            let _ = shell::register_context_menu(&exe);
        }
        return Ok(());
    }
    if cli.unregister_context_menu {
        if !app_paths.portable {
            let _ = shell::unregister_context_menu();
        }
        return Ok(());
    }
    // One Lintel at a time: the one that runs takes the files, or shows itself.
    // An update is started beside the old version on purpose.
    if cli.state.is_none() && from.token.is_none() && !from.failed {
        // Windows starts Lintel at every sign-in: one that runs already is left in peace.
        if cli.background && shell::is_running(&app_paths.pipe_name) { return Ok(()); }
        #[cfg(windows)]
        tray::allow_front();
        if shell::try_forward_send_to(&cli.send_paths, &app_paths.pipe_name) { return Ok(()); }
    }

    // Must run before the first window. Slint asks for GLES 2.0 by default.
    let backend = slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into());
    if let Err(error) = backend.require_opengl_es_with_version(3, 0).select() {
        eprintln!("OpenGL ES 3.0 unavailable ({error}); using the default backend");
    }
    let ui = MainWindow::new()?;
    let arabic = Rc::new(Cell::new(cli.lang.as_deref() == Some("ar")));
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

    let (data_dir, update_paths) = (app_paths.data_dir.clone(), app_paths.clone());
    let port: Rc<RefCell<Box<dyn UiPort>>> = if let Some(wanted) = cli.state.as_deref() {
        let state = State::ALL
            .into_iter()
            .find(|s| s.name() == wanted)
            .unwrap_or_default();
        Rc::new(RefCell::new(Box::new(MockPort::in_state(state))))
    } else {
        Rc::new(RefCell::new(Box::new(LivePort::start_with_app_paths(app_paths, notify).map_err(|e| format!("runtime: {e}"))?)))
    };
    if !cli.send_paths.is_empty() {
        port.borrow_mut().command(Command::AddFiles(cli.send_paths.clone()));
    }

    let refresh = {
        let (ui, port, arabic, mini) = (ui.as_weak(), port.clone(), arabic.clone(), mini.clone());
        let scene = scene.clone();
        // The stored language counts from the first report on, unless `--lang=` set one.
        let settled = Cell::new(cli.lang.is_some());
        Rc::new(move || {
            if let Some(ui) = ui.upgrade() {
                let model = port.borrow().snapshot();
                if let Some(live) = &model.live {
                    if !settled.replace(true) { arabic.set(live.prefs.arabic); }
                    update::look_in((&live.prefs.folder).into());
                }
                scene.borrow_mut().update(&model, arabic.get());
                bind::apply(&ui, &model, arabic.get());
                update::refresh(&ui, model.busy(), arabic.get());
                mini.sync_from_main(&ui);
                ui.window().request_redraw();
            }
        })
    };

    let presence = Rc::new(Presence::default());
    let ui_weak_for_loop = ui.as_weak();
    let seen = presence.flag();
    let _ = wakeup_slot.set(Box::new(move || {
        #[cfg(windows)]
        if raise::pending() {
            let _ = slint::invoke_from_event_loop(|| tray::answer(raise::take()));
        }
        // Nobody looks: what is new is shown when the window is back.
        if !seen.load(Ordering::Relaxed) {
            return;
        }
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
    let last = port.clone();
    let now = { let port = port.clone(); move || port.borrow().snapshot() };
    update::wire(&ui, update_paths, from.failed, { let now = now.clone(); move || now().busy() });
    update::watch(&ui, &data_dir, from.token, now);

    ui.global::<AppState>().on_language({
        let run = run.clone();
        move |wanted| {
            arabic.set(wanted);
            run(Command::Language { arabic: wanted });
        }
    });

    watch::observe(&ui, &port, &run, &refresh, &presence);

    refresh();
    ui.global::<Theme>().set_still(fibre::query_reduced_motion());
    ui.global::<AppState>().set_splash(cli.state.is_none() && cli.sheet.is_none() && !from.failed && !cli.background);
    if let Some(name) = cli.sheet.as_deref() {
        ui.global::<AppState>().set_sheet(sheet(name));
    } else if from.failed {
        ui.global::<AppState>().set_sheet(Sheet::Settings);
    }
    if let Some(dir) = cli.browse {
        drop::browser::open(&ui, Some(dir));
    }
    if let Some((w, h)) = cli.size {
        ui.window().set_size(slint::LogicalSize::new(w, h));
    }

    if let Err(error) = fibre::install(ui.as_weak(), scene.clone(), presence.clone()) {
        eprintln!("no fibre layer: {error}");
    }
    let _drop_target = drop::attach(ui.as_weak(), scene, run);
    #[cfg(windows)]
    {
        lintel_app::icon::attach(ui.as_weak());
        lintel_app::chrome::attach(ui.as_weak());
        tray::attach(ui.as_weak(), presence.clone(), cli.background);
        fibre::presence::attach(ui.as_weak(), presence);
    }

    let ended = ui.run();
    last.borrow_mut().finish();
    ended
}
