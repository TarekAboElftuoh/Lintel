//! A second start of Lintel hands its files to the one that runs: a local-only
//! named pipe, reachable by this user alone.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::mpsc;

use crate::port::Command;

const MAX_IPC_PAYLOAD: usize = 64 * 1024;
/// Explorer starts Lintel once for each selected file: they belong together.
const BURST: Duration = Duration::from_millis(400);

pub fn handoff_pipe_name() -> String {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_else(|_| "user".into())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(32)
        .collect();
    let suffix = if user.is_empty() { "user" } else { &user };
    format!(r"\\.\pipe\Lintel-SendHandoff-v1-{suffix}")
}

/// Forwards `--send` paths to an existing local instance; returns `true` on handoff.
pub fn try_forward_send(paths: &[PathBuf]) -> bool { try_forward_send_to(paths, &handoff_pipe_name()) }

/// Without paths it asks that instance to show its window.
pub fn try_forward_send_to(paths: &[PathBuf], pipe_name: &str) -> bool {
    #[cfg(windows)]
    {
        use std::io::Write;
        let list: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let Ok(payload) = serde_json::to_vec(&list) else { return false };
        if payload.len() > MAX_IPC_PAYLOAD { return false; }
        let Ok(mut pipe) = std::fs::OpenOptions::new().write(true).open(pipe_name) else {
            return false;
        };
        pipe.write_all(&payload).is_ok() && pipe.flush().is_ok()
    }
    #[cfg(not(windows))]
    { let _ = (paths, pipe_name); false }
}

/// Whether another Lintel of this user is there. It hears nothing of the question.
pub fn is_running(pipe_name: &str) -> bool {
    cfg!(windows) && std::fs::OpenOptions::new().write(true).open(pipe_name).is_ok()
}

/// Local-only named-pipe server (`reject_remote_clients`) queueing `--send` paths.
pub async fn run_handoff_server(tx: mpsc::UnboundedSender<Command>) { run_handoff_server_on(tx, handoff_pipe_name()).await; }

pub async fn run_handoff_server_on(tx: mpsc::UnboundedSender<Command>, name: String) {
    #[cfg(windows)]
    {
        use tokio::io::AsyncReadExt;
        use tokio::net::windows::named_pipe::ServerOptions;
        let Ok(mut server) = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(&name)
        else { return };
        let burst: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        loop {
            if server.connect().await.is_err() { break; }
            let (client, tx_c, burst) = (server, tx.clone(), burst.clone());
            tokio::spawn(async move {
                let mut buf = Vec::new();
                if client.take(MAX_IPC_PAYLOAD as u64).read_to_end(&mut buf).await.is_ok()
                    && let Ok(items) = serde_json::from_slice::<Vec<String>>(&buf)
                {
                    let paths: Vec<PathBuf> = items.into_iter().filter(|s| !s.is_empty()).map(PathBuf::from).collect();
                    if paths.is_empty() { let _ = tx_c.send(Command::Show); return; }
                    let heard = {
                        let mut waiting = burst.lock().unwrap_or_else(PoisonError::into_inner);
                        waiting.extend(paths);
                        waiting.len()
                    };
                    tokio::time::sleep(BURST).await;
                    let mut waiting = burst.lock().unwrap_or_else(PoisonError::into_inner);
                    // The last of the burst speaks for all of it.
                    if waiting.len() == heard { let _ = tx_c.send(Command::Handoff(std::mem::take(&mut *waiting))); }
                }
            });
            let Ok(next) = ServerOptions::new().reject_remote_clients(true).create(&name) else { break };
            server = next;
        }
    }
    #[cfg(not(windows))]
    let _ = tx;
}
