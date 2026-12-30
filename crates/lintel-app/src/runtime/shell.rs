//! CLI argument parsing and the HKCU
//! Explorer context-menu registration (`"Send with Lintel"`, no admin UAC).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

pub use super::handoff::{
    handoff_pipe_name, is_running, run_handoff_server, run_handoff_server_on, try_forward_send, try_forward_send_to,
};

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
    /// Started with Windows: stay by the clock until called.
    pub background: bool,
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
            else if text == super::startup::BACKGROUND_FLAG { out.background = true; }
        } else if collecting_send {
            out.send_paths.push(PathBuf::from(os));
        }
    }
    out
}

/// Formats Explorer HKCU verb command: quotes exe and `"%1"`, never invokes `cmd.exe`.
pub fn format_verb_command(exe: &Path) -> String {
    format!("\"{}\" --send \"%1\"", exe.display())
}

/// Whether Explorer's entries start this very program.
pub(crate) fn context_menu_is(exe: &Path) -> bool {
    #[cfg(windows)]
    {
        let wanted = Some(format_verb_command(exe));
        [FILE_KEY, DIR_KEY].iter().all(|base| super::registry::get_sz(&format!(r"{base}\command"), None) == wanted)
    }
    #[cfg(not(windows))]
    { let _ = exe; true }
}

pub fn register_context_menu(exe: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        let (cmd, icon) = (format_verb_command(exe), format!("\"{}\",0", exe.display()));
        for base in [FILE_KEY, DIR_KEY] {
            super::registry::set_sz(base, None, MENU_LABEL)?;
            super::registry::set_sz(base, Some("Icon"), &icon)?;
            super::registry::set_sz(&format!(r"{base}\command"), None, &cmd)?;
        }
    }
    #[cfg(not(windows))]
    let _ = exe;
    Ok(())
}

pub fn unregister_context_menu() -> io::Result<()> {
    #[cfg(windows)]
    for base in [FILE_KEY, DIR_KEY] { super::registry::delete_tree(base)?; }
    Ok(())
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
