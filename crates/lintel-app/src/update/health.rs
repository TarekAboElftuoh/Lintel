//! "Window and vault are open", said once over a one-time local pipe.

use std::time::Duration;

const TOKEN_LEN: usize = 32;

/// Only what a guard makes: 16 random bytes in hex. So the argument can never
/// name another pipe.
fn pipe(token: &str) -> Option<String> {
    let sound = token.len() == TOKEN_LEN && token.bytes().all(|b| b.is_ascii_hexdigit());
    sound.then(|| format!(r"\\.\pipe\Lintel-Update-v1-{token}"))
}

/// The new version's side.
pub fn report(token: &str) -> bool {
    use std::io::Write;
    let Some(name) = pipe(token) else { return false };
    let Ok(mut pipe) = std::fs::OpenOptions::new().write(true).open(name) else { return false };
    pipe.write_all(token.as_bytes()).is_ok() && pipe.flush().is_ok()
}

#[cfg(windows)]
pub struct Listener {
    runtime: tokio::runtime::Runtime,
    server: tokio::net::windows::named_pipe::NamedPipeServer,
    token: String,
}

#[cfg(windows)]
impl Listener {
    pub fn open(token: &str) -> Option<Self> {
        use tokio::net::windows::named_pipe::ServerOptions;
        let name = pipe(token)?;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
        let server = {
            let _inside = runtime.enter();
            ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(name).ok()?
        };
        Some(Self { runtime, server, token: token.into() })
    }

    /// False when `limit` is over, or as soon as `alive` says no.
    pub fn wait(&mut self, limit: Duration, mut alive: impl FnMut() -> bool) -> bool {
        use tokio::io::AsyncReadExt;
        let Self { runtime, server, token } = self;
        let heard = async {
            loop {
                let mut said = [0; TOKEN_LEN];
                if server.connect().await.is_ok()
                    && server.read_exact(&mut said).await.is_ok()
                    && said == token.as_bytes()
                {
                    return true;
                }
                let _ = server.disconnect();
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        let died = async {
            while alive() { tokio::time::sleep(Duration::from_millis(100)).await; }
            false
        };
        runtime.block_on(async {
            tokio::select! {
                biased;
                well = heard => well,
                well = died => well,
                () = tokio::time::sleep(limit) => false,
            }
        })
    }
}

#[cfg(not(windows))]
pub struct Listener;

#[cfg(not(windows))]
impl Listener {
    pub fn open(_: &str) -> Option<Self> {
        None
    }

    pub fn wait(&mut self, _: Duration, _: impl FnMut() -> bool) -> bool {
        false
    }
}
