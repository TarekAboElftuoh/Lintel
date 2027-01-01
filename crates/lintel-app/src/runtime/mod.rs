//! Dedicated Tokio runtime thread hosting `lintel-core`, `lintel-crypto`, and `lintel-portal`.

pub mod actor;
pub mod actor_ops;
mod actor_parts;
pub mod commands;
pub(crate) mod bluetooth;
pub mod bridge;
mod clip_picture;
mod clip_sync;
pub mod clipboard;
pub mod discovery;
mod discovery_run;
mod dpapi;
pub mod handoff;
pub(crate) mod history;
pub(crate) mod lanes;
pub(crate) mod listen;
mod guests;
mod nearby;
pub mod net_if;
mod net_notify;
pub(crate) mod net_watch;
mod outgoing;
mod own_net;
pub mod pairing;
mod pairing_dial;
pub mod pairing_ops;
pub mod paths;
pub mod portal;
mod portal_ops;
pub(crate) mod prefs;
mod prefixed;
pub mod publish;
pub mod qr;
mod room;
mod room_ws;
pub mod sas;
mod settings;
#[cfg(windows)]
mod registry;
pub mod reveal;
pub mod shell;
pub mod startup;
pub mod store;
pub(crate) mod usb;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_adapters;
#[cfg(test)]
mod tests_bt;
#[cfg(test)]
mod tests_clip;
#[cfg(test)]
mod tests_history;
#[cfg(test)]
mod tests_hotplug;
#[cfg(test)]
mod tests_hw;
#[cfg(test)]
mod tests_guest;
#[cfg(test)]
mod tests_lanes;
#[cfg(test)]
mod tests_net;
#[cfg(test)]
mod tests_publish;
#[cfg(test)]
mod tests_routing;

use std::io;
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use crate::port::{Command, UiModel, UiPort};

/// Non-blocking `UiPort` backed by a background Tokio runtime thread.
pub struct LivePort {
    tx: mpsc::UnboundedSender<Command>,
    shared: Arc<Mutex<UiModel>>,
    _thread: Option<std::thread::JoinHandle<()>>,
    /// Hears when the runtime has said goodbye.
    over: std::sync::mpsc::Receiver<()>,
}

impl LivePort {
    /// Fails when the runtime or its thread cannot be made: no half-alive app.
    pub fn start_with_app_paths(paths: paths::AppPaths, notify: Arc<dyn Fn() + Send + Sync>) -> io::Result<Self> {
        startup::allow(paths.portable);
        let (tx, rx) = mpsc::unbounded_channel();
        let tx_ipc = tx.clone();
        let shared = Arc::new(Mutex::new(UiModel::default()));
        let shared_bg = shared.clone();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let (over_tx, over) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("lintel-runtime".into())
            .spawn(move || {
                rt.block_on(async move {
                    tokio::spawn(shell::run_handoff_server_on(tx_ipc, paths.pipe_name));
                    actor::RuntimeActor::run(paths.vault, paths.inbox, shared_bg, notify, rx).await;
                });
                let _ = over_tx.send(());
            })?;
        Ok(Self { tx, shared, _thread: Some(thread), over })
    }
}

impl UiPort for LivePort {
    fn command(&mut self, command: Command) {
        let _ = self.tx.send(command);
    }

    fn finish(&mut self) {
        let _ = self.tx.send(Command::Quit);
        let _ = self.over.recv_timeout(std::time::Duration::from_secs(1));
    }

    fn snapshot(&self) -> UiModel {
        self.shared
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}
