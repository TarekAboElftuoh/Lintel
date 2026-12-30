//! Lintel comes and goes with Windows, and is in Explorer's menu for files and
//! folders. Both only for this user, without asking for administrator rights.
//! A portable copy touches neither: it leaves no trace on a PC.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::runtime::shell;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Lintel";

/// Started by Windows: no window, no splash, only the icon by the clock.
pub const BACKGROUND_FLAG: &str = "--background";

/// Set by an installed copy that really runs: no test and no preview gets here.
static ALLOWED: AtomicBool = AtomicBool::new(false);

/// With `LINTEL_NO_STARTUP` set, a second copy leaves the first one's entries alone.
pub(crate) fn allow(portable: bool) {
    let on = !portable && std::env::var_os("LINTEL_NO_STARTUP").is_none();
    ALLOWED.store(on, Ordering::Release);
}

pub(crate) fn allowed() -> bool { ALLOWED.load(Ordering::Acquire) }

pub(crate) fn run_command(exe: &Path) -> String {
    format!("\"{}\" {BACKGROUND_FLAG}", exe.display())
}

/// Makes both true to what the user chose. Only what differs is written, so
/// "off" in Windows' own list of startup apps stays the user's word.
pub(crate) fn settle(stays: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    // The program may have moved since, or been updated in another folder.
    if !shell::context_menu_is(&exe) { let _ = shell::register_context_menu(&exe); }
    let wanted = stays.then(|| run_command(&exe));
    #[cfg(windows)]
    if super::registry::get_sz(RUN_KEY, Some(NAME)) != wanted {
        let _ = match &wanted {
            Some(command) => super::registry::set_sz(RUN_KEY, Some(NAME), command),
            None => super::registry::delete_value(RUN_KEY, NAME),
        };
    }
    #[cfg(not(windows))]
    let _ = (RUN_KEY, NAME, wanted);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::shell::parse_cli_args;

    #[test]
    fn what_windows_runs_is_quoted_and_understood() {
        let command = run_command(Path::new(r"C:\Program Files\Lintel\lintel-app.exe"));
        assert_eq!(command, r#""C:\Program Files\Lintel\lintel-app.exe" --background"#);
        assert!(parse_cli_args([BACKGROUND_FLAG]).background);
        assert!(!parse_cli_args(["--send", "--backgrounds"]).background);
    }

    #[cfg(windows)]
    #[test]
    fn registry_values_come_back_and_go() {
        use crate::runtime::registry::{delete_tree, delete_value, get_sz, set_sz};
        let key = format!(r"Software\LintelTest-{}", std::process::id());
        assert_eq!(get_sz(&key, Some("a")), None);
        set_sz(&key, Some("a"), "نص \"x\"").unwrap();
        assert_eq!(get_sz(&key, Some("a")).as_deref(), Some("نص \"x\""));
        delete_value(&key, "a").unwrap();
        delete_value(&key, "a").unwrap();
        assert_eq!(get_sz(&key, Some("a")), None);
        delete_tree(&key).unwrap();
    }
}
