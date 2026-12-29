//! Row C: OpenGL ES 3.0 / Desktop GL 3.3 Optical Fibers layer (blueprint 2.2).

mod gl;
mod gl_state;
mod shader;
mod state;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use slint::ComponentHandle;

use crate::MainWindow;
use crate::scene::SharedScene;

/// Re-check OS reduced-motion setting periodically without per-frame overhead.
const SETTINGS_POLL: Duration = Duration::from_secs(2);

/// Installs the window's only rendering notifier. `scene` is read each frame;
/// `ui` is used for `request_redraw()` only while light is moving.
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
                let logical_w = phys.width as f32 / scale;
                let logical_h = phys.height as f32 / scale;

                // Read here, not pushed by callbacks: the light then always meets
                // the nodes where this very frame draws them.
                scene.borrow_mut().place(&ui.get_fibre());
                light.step(&scene.borrow(), logical_w, logical_h);
                if let Some(renderer) = renderer.as_mut() {
                    renderer.draw(&light, phys.width as i32, phys.height as i32, scale);
                }
                if light.needs_frame() {
                    win.request_redraw();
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
