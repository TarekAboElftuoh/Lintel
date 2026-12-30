//! Lintel Windows app: shell, UI port and the seams for Rows C and D.

slint::include_modules!();

pub mod bind;
pub mod bind_live;
pub mod bind_portal;
#[cfg(windows)]
pub mod chrome;
pub mod drop;
pub mod fibre;
pub mod format;
#[cfg(windows)]
pub mod icon;
pub mod port;
pub mod raise;
pub mod runtime;
pub mod scene;
pub mod strings;
#[cfg(windows)]
pub mod tray;
pub mod update;
