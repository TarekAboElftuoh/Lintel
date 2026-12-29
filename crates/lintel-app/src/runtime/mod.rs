//! Dedicated Tokio runtime thread hosting `lintel-core`, `lintel-crypto`, and `lintel-portal`.

pub mod actor;
pub mod actor_ops;
mod actor_parts;
pub mod commands;
pub mod adb;
pub(crate) mod bluetooth;
pub mod bridge;
mod clip_sync;
pub mod clipboard;
pub mod discovery;
mod discovery_run;
mod dpapi;
pub(crate) mod history;
pub(crate) mod lanes;
pub(crate) mod listen;
pub mod net_if;
mod net_notify;
pub(crate) mod net_watch;
mod outgoing;
pub mod pairing;
pub mod pairing_ops;
pub mod paths;
pub mod portal;
mod prefixed;
pub mod publish;
pub mod qr;
pub mod sas;
mod reveal;
pub mod shell;
pub mod store;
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
mod tests_lanes;
#[cfg(test)]
mod tests_net;
#[cfg(test)]
mod tests_publish;
#[cfg(test)]
mod tests_routing;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use crate::port::{Command, UiModel, UiPort};

/// Non-blocking `UiPort` backed by a background Tokio runtime thread.
pub struct LivePort {
    tx: mpsc::UnboundedSender<Command>,
    shared: Arc<Mutex<UiModel>>,
    _thread: Option<std::thread::JoinHandle<()>>,
}

impl LivePort {
    pub fn start(notify: Arc<dyn Fn() + Send + Sync>) -> Self {
        match paths::AppPaths::detect() {
            Ok(p) => Self::start_with_app_paths(p, notify),
            Err(_) => Self::start_with_paths(store::IdentityStore::default_path(), default_inbox(), notify),
        }
    }

    pub fn start_with_app_paths(paths: paths::AppPaths, notify: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self::start_inner(paths.vault, paths.inbox, paths.pipe_name, notify)
    }

    pub fn start_with_paths(
        store_path: PathBuf,
        inbox: PathBuf,
        notify: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::start_inner(store_path, inbox, shell::handoff_pipe_name(), notify)
    }

    fn start_inner(
        store_path: PathBuf,
        inbox: PathBuf,
        pipe_name: String,
        notify: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let tx_ipc = tx.clone();
        let shared = Arc::new(Mutex::new(UiModel::default()));
        let shared_bg = shared.clone();
        let thread = std::thread::Builder::new()
            .name("lintel-runtime".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                rt.block_on(async move {
                    tokio::spawn(shell::run_handoff_server_on(tx_ipc, pipe_name));
                    actor::RuntimeActor::run(store_path, inbox, shared_bg, notify, rx).await;
                });
            })
            .ok();
        Self { tx, shared, _thread: thread }
    }
}

impl UiPort for LivePort {
    fn command(&mut self, command: Command) {
        let _ = self.tx.send(command);
    }

    fn snapshot(&self) -> UiModel {
        self.shared
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

fn default_inbox() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join("Downloads").join("Lintel")
}
