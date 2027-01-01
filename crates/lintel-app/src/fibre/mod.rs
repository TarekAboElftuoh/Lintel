//! Row C: OpenGL ES 3.0 / Desktop GL 3.3 Optical Fibers layer (blueprint 2.2).

mod clock;
mod display;
mod gl;
mod pace;
pub mod presence;
#[cfg(debug_assertions)]
pub mod preview;
mod quality;
mod shader;
mod shader_light;
mod state;
mod tether;
mod tone;
mod uniforms;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_clock;
#[cfg(test)]
mod tests_drift;
#[cfg(test)]
mod tests_pace;

use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;

use crate::{AppState, MainWindow, Theme};
use crate::scene::SharedScene;

/// Re-check the power source periodically without per-frame overhead.
const SETTINGS_POLL: Duration = Duration::from_secs(2);

/// Installs the window's only rendering notifier. `scene` is read each frame.
/// While strands move or drift, the next frame comes at the display's own pace
/// (`clock.rs`); while nobody can see the window (`presence.rs`), none does.
pub fn install(
    ui: slint::Weak<MainWindow>,
    scene: SharedScene,
    presence: Rc<presence::Presence>,
) -> Result<(), slint::SetRenderingNotifierError> {
    let Some(window) = ui.upgrade() else {
        return Ok(());
    };
    let mut renderer: Option<gl::Renderer> = None;
    let mut light = state::Light::new();
    light.set_reduced_motion(query_reduced_motion());
    let mut last_settings = Instant::now();
    let mut clock = clock::Clock::new();
    let display = display::Display::default();
    let mut quality = quality::Quality::new();
    let mut battery = quality::on_battery();
    let mut last_frame: Option<Instant> = None;
    let mut turns = presence.turns();
    // One timer: starting it again replaces the pending frame.
    let next = slint::Timer::default();

    window
        .window()
        .set_rendering_notifier(move |stage, api| match stage {
            slint::RenderingState::RenderingSetup => {
                if let Some(old) = renderer.take() {
                    old.destroy();
                }
                renderer = gl::Renderer::new(api);
            }
            slint::RenderingState::BeforeRendering => {
                let Some(ui) = ui.upgrade() else {
                    return;
                };
                let started = Instant::now();
                let win = ui.window();
                let phys = win.size();
                if !win.is_visible() || phys.width == 0 || phys.height == 0 {
                    return;
                }
                #[cfg(debug_assertions)]
                preview::count_frame(started, presence.seen());
                let scale = win.scale_factor().max(0.5);
                if turns != presence.turns() {
                    // Out of sight for a while: go on from here, without a jump.
                    turns = presence.turns();
                    light.rest();
                    quality.rest();
                    clock.stop();
                    last_frame = None;
                }
                if !presence.seen() || win.is_minimized() {
                    // A frame somebody else asked for: the same light, and no next one.
                    if let Some(renderer) = renderer.as_ref() {
                        renderer.draw(&light, quality.strands(), phys.width as i32, phys.height as i32, scale);
                    }
                    return;
                }
                if last_settings.elapsed() >= SETTINGS_POLL {
                    battery = quality::on_battery();
                    last_settings = Instant::now();
                }
                if clock.wants_reading(started) {
                    clock.read(started, display.rate(win), clock::compositor_beat());
                    quality.on(clock.mhz(), battery);
                }
                // The same answer as the sheets and buttons have (src/watch.rs).
                light.set_reduced_motion(ui.global::<Theme>().get_still());
                let logical_h = phys.height as f32 / scale;

                // Read here, not pushed by callbacks: the light then always meets
                // the nodes where this very frame draws them.
                scene.borrow_mut().place(&ui.get_fibre());
                light.step(&scene.borrow(), logical_h);
                if let Some(renderer) = renderer.as_ref() {
                    renderer.draw(&light, quality.strands(), phys.width as i32, phys.height as i32, scale);
                }
                let gap = last_frame.map(|last| started.saturating_duration_since(last));
                quality.note(started, started.elapsed(), gap, clock.step());
                clock.limit(quality.ceiling());
                let rail = light.rail();
                if !light.needs_frame() && !light.drifts() && rail == ui.global::<AppState>().get_rail() {
                    // At rest: the next frame is the first of a new count.
                    clock.stop();
                    last_frame = None;
                    return;
                }
                last_frame = Some(started);
                let wait = clock.wait(Instant::now());
                let (ui, presence) = (ui.as_weak(), presence.clone());
                next.start(slint::TimerMode::SingleShot, wait, move || {
                    let Some(ui) = ui.upgrade() else { return };
                    if !presence.seen() {
                        return;
                    }
                    // Here, in step with the light: an `animate` in Slint
                    // redraws at a pace of its own.
                    ui.global::<AppState>().set_rail(rail);
                    // Past Slint's own throttle, which counts whole milliseconds
                    // and would make 72 frames a second uneven. While an `animate`
                    // runs Slint draws anyway, and this frame is one of those.
                    let slint_draws = ui.window().has_active_animations();
                    if slint_draws || ui.window().with_winit_window(|w| w.request_redraw()).is_none() {
                        ui.window().request_redraw();
                    }
                });
            }
            slint::RenderingState::RenderingTeardown => {
                if let Some(r) = renderer.take() {
                    r.destroy();
                }
            }
            _ => {}
        })
}

#[cfg(windows)]
pub fn query_reduced_motion() -> bool {
    #[cfg(debug_assertions)]
    if preview::still() { return true; }
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut i32).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && enabled == 0
}

#[cfg(not(windows))]
pub fn query_reduced_motion() -> bool {
    false
}
