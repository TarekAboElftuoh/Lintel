//! Row C: OpenGL ES 3.0 / Desktop GL 3.3 Optical Fibers layer (blueprint 2.2).

mod gl;
mod gl_state;
mod pace;
#[cfg(debug_assertions)]
pub mod preview;
mod shader;
mod shader_light;
mod state;
mod tether;
mod tone;
mod uniforms;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_drift;
#[cfg(test)]
mod tests_pace;

use std::time::{Duration, Instant};

use slint::ComponentHandle;

use crate::{AppState, MainWindow};
use crate::scene::SharedScene;

/// Re-check OS reduced-motion setting periodically without per-frame overhead.
const SETTINGS_POLL: Duration = Duration::from_secs(2);
/// Moving light gets 60 frames a second. Asking for the next one at once would
/// not wait for the display everywhere, and then takes a whole core.
const LIGHT_FRAME: Duration = Duration::from_millis(16);
/// Drift alone is slow, so it gets 30: every second refresh of a 60 Hz display.
const DRIFT_FRAME: Duration = Duration::from_millis(33);

/// Installs the window's only rendering notifier. `scene` is read each frame;
/// `ui` is used for `request_redraw()` at 60 frames a second
/// while light is moving, and at a slow pace while strands only drift.
pub fn install(
    ui: slint::Weak<MainWindow>,
    scene: SharedScene,
) -> Result<(), slint::SetRenderingNotifierError> {
    let Some(window) = ui.upgrade() else {
        return Ok(());
    };
    let mut renderer: Option<gl::Renderer> = None;
    let mut light = state::Light::new();
    light.set_reduced_motion(query_reduced_motion());
    let mut last_settings = Instant::now();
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
                if last_settings.elapsed() >= SETTINGS_POLL {
                    light.set_reduced_motion(query_reduced_motion());
                    last_settings = Instant::now();
                }
                let scale = win.scale_factor().max(0.5);
                let logical_h = phys.height as f32 / scale;

                // Read here, not pushed by callbacks: the light then always meets
                // the nodes where this very frame draws them.
                scene.borrow_mut().place(&ui.get_fibre());
                light.step(&scene.borrow(), logical_h);
                if let Some(renderer) = renderer.as_mut() {
                    renderer.draw(&light, phys.width as i32, phys.height as i32, scale);
                }
                let rail = light.rail();
                let pace = if light.needs_frame() || rail != ui.global::<AppState>().get_rail() {
                    LIGHT_FRAME
                } else if light.drifts() {
                    DRIFT_FRAME
                } else {
                    return;
                };
                if !win.is_minimized() {
                    let ui = ui.as_weak();
                    let wait = pace.saturating_sub(started.elapsed());
                    next.start(slint::TimerMode::SingleShot, wait, move || {
                        if let Some(ui) = ui.upgrade() {
                            // Here, in step with the light: an `animate` in Slint
                            // redraws as fast as it can.
                            ui.global::<AppState>().set_rail(rail);
                            ui.window().request_redraw();
                        }
                    });
                }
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
fn query_reduced_motion() -> bool {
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
fn query_reduced_motion() -> bool {
    false
}
