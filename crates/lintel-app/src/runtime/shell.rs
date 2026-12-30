//! CLI argument parsing, local-only named-pipe `--send` handoff, and HKCU
//! Explorer context-menu registration (`"Send with Lintel"`, no admin UAC).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use tokio::sync::mpsc;

use crate::port::Command;

const MAX_IPC_PAYLOAD: usize = 64 * 1024;
const MENU_LABEL: &str = "Send with Lintel";
const FILE_KEY: &str = r"Software\Classes\*\shell\LintelSend";
const DIR_KEY: &str = r"Software\Classes\Directory\shell\LintelSend";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CliArgs {
    pub state: Option<String>,
    pub lang: Option<String>,
    pub sheet: Option<String>,
    pub size: Option<(f32, f32)>,
    /// Opens the send browser at this folder.
    pub browse: Option<PathBuf>,
    pub send_paths: Vec<PathBuf>,
    pub register_context_menu: bool,
    pub unregister_context_menu: bool,
    pub smoke_check: bool,
}

impl CliArgs {
    pub fn from_env() -> Self {
        parse_cli_args(std::env::args_os().skip(1))
    }
}

pub fn parse_cli_args<I, S>(args: I) -> CliArgs
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut out = CliArgs::default();
    let mut collecting_send = false;
    for raw in args {
        let os: OsString = raw.into();
        let text = os.to_string_lossy();
        if text == "--send" {
            collecting_send = true;
            continue;
        }
        if let Some(rest) = text.strip_prefix("--send=") {
            collecting_send = false;
            if !rest.is_empty() { out.send_paths.push(PathBuf::from(rest)); }
            continue;
        }
        if text.starts_with("--") {
            collecting_send = false;
            if let Some(v) = text.strip_prefix("--state=") { out.state = Some(v.to_string()); }
            else if let Some(v) = text.strip_prefix("--lang=") { out.lang = Some(v.to_string()); }
            else if let Some(v) = text.strip_prefix("--sheet=") { out.sheet = Some(v.to_string()); }
            else if let Some(v) = text.strip_prefix("--browse=") { out.browse = Some(PathBuf::from(v)); }
            else if let Some(v) = text.strip_prefix("--size=")
                && let Some((w, h)) = v.split_once('x')
                && let (Ok(w), Ok(h)) = (w.parse(), h.parse())
            { out.size = Some((w, h)); }
            else if text == "--register-context-menu" { out.register_context_menu = true; }
            else if text == "--unregister-context-menu" { out.unregister_context_menu = true; }
            else if text == "--smoke-check" { out.smoke_check = true; }
        } else if collecting_send {
            out.send_paths.push(PathBuf::from(os));
        }
    }
    out
}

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
        loop {
            if server.connect().await.is_err() { break; }
            let (client, tx_c) = (server, tx.clone());
            tokio::spawn(async move {
                let mut buf = Vec::new();
                if client.take(MAX_IPC_PAYLOAD as u64).read_to_end(&mut buf).await.is_ok()
                    && let Ok(items) = serde_json::from_slice::<Vec<String>>(&buf)
                {
                    let paths: Vec<PathBuf> = items.into_iter().filter(|s| !s.is_empty()).map(PathBuf::from).collect();
                    let _ = tx_c.send(if paths.is_empty() { Command::Show } else { Command::AddFiles(paths) });
                }
            });
            let Ok(next) = ServerOptions::new().reject_remote_clients(true).create(&name) else { break };
            server = next;
        }
    }
    #[cfg(not(windows))]
    let _ = tx;
}

/// Formats Explorer HKCU verb command: quotes exe and `"%1"`, never invokes `cmd.exe`.
pub fn format_verb_command(exe: &Path) -> String {
    format!("\"{}\" --send \"%1\"", exe.display())
}

pub fn register_context_menu(exe: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        let (cmd, icon) = (format_verb_command(exe), format!("\"{}\",0", exe.display()));
        for base in [FILE_KEY, DIR_KEY] {
            win_reg::set_sz(base, None, MENU_LABEL)?;
            win_reg::set_sz(base, Some("Icon"), &icon)?;
            win_reg::set_sz(&format!(r"{base}\command"), None, &cmd)?;
        }
    }
    #[cfg(not(windows))]
    let _ = exe;
    Ok(())
}

pub fn unregister_context_menu() -> io::Result<()> {
    #[cfg(windows)]
    for base in [FILE_KEY, DIR_KEY] { win_reg::delete_tree(base)?; }
    Ok(())
}

#[cfg(windows)]
mod win_reg {
    use std::io;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    fn wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn set_sz(subkey: &str, name: Option<&str>, value: &str) -> io::Result<()> {
        let sub_w = wide_nul(subkey);
        let mut hkey = HKEY::default();
        let st = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), None, PCWSTR::null(),
                REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut hkey, None,
            )
        };
        if st.is_err() { return Err(io::Error::from_raw_os_error(st.0 as i32)); }
        let name_w = name.map(wide_nul);
        let name_ptr = name_w.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr()));
        let val_w = wide_nul(value);
        let bytes = unsafe { std::slice::from_raw_parts(val_w.as_ptr().cast::<u8>(), val_w.len() * 2) };
        let res = unsafe { RegSetValueExW(hkey, name_ptr, None, REG_SZ, Some(bytes)) };
        let _ = unsafe { RegCloseKey(hkey) };
        if res.is_err() { Err(io::Error::from_raw_os_error(res.0 as i32)) } else { Ok(()) }
    }

    pub fn delete_tree(subkey: &str) -> io::Result<()> {
        let sub_w = wide_nul(subkey);
        let st = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr())) };
        if st.is_ok() || st == ERROR_FILE_NOT_FOUND { Ok(()) }
        else { Err(io::Error::from_raw_os_error(st.0 as i32)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_send_paths_and_flags() {
        let cli = parse_cli_args([
            "--lang=en", "--sheet=offer", "--size=900x600",
            "--send", r"C:\Users\me\a.txt", r"C:\Users\me\My Folder", "--state=active",
        ]);
        assert_eq!(cli.lang.as_deref(), Some("en"));
        assert_eq!(cli.sheet.as_deref(), Some("offer"));
        assert_eq!(cli.size, Some((900.0, 600.0)));
        assert_eq!(cli.state.as_deref(), Some("active"));
        assert_eq!(cli.send_paths, vec![PathBuf::from(r"C:\Users\me\a.txt"), PathBuf::from(r"C:\Users\me\My Folder")]);
    }

    #[test]
    fn parses_equals_send_and_menu_flags() {
        let cli = parse_cli_args([r"--send=C:\x.png", "--register-context-menu", "--unregister-context-menu"]);
        assert_eq!(cli.send_paths, vec![PathBuf::from(r"C:\x.png")]);
        assert!(cli.register_context_menu && cli.unregister_context_menu);
    }

    #[test]
    fn verb_command_quotes_paths_without_cmd() {
        let cmd = format_verb_command(Path::new(r"C:\Program Files\Lintel\lintel-app.exe"));
        assert_eq!(cmd, r#""C:\Program Files\Lintel\lintel-app.exe" --send "%1""#);
        assert!(!cmd.to_ascii_lowercase().contains("cmd.exe"));
    }
}
