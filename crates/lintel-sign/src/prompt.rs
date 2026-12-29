//! Asks for a passphrase without showing it. A pipe works too, one line each.

use std::io::{BufRead, Write};

use zeroize::{Zeroize, Zeroizing};

pub fn passphrase(label: &str) -> Result<Zeroizing<String>, String> {
    eprint!("{label}");
    let _ = std::io::stderr().flush();
    let mut line = Zeroizing::new(String::new());
    let read = {
        let _hidden = Hidden::new();
        std::io::stdin().lock().read_line(&mut line)
    };
    eprintln!();
    read.map_err(|e| e.to_string())?;
    let phrase = Zeroizing::new(line.trim_end_matches(['\r', '\n']).to_string());
    line.zeroize();
    if phrase.is_empty() { Err("no passphrase".into()) } else { Ok(phrase) }
}

/// Echo is off while this lives, and back afterwards, also after an error.
#[cfg(windows)]
struct Hidden(Option<(windows::Win32::Foundation::HANDLE, windows::Win32::System::Console::CONSOLE_MODE)>);

#[cfg(windows)]
impl Hidden {
    fn new() -> Self {
        use windows::Win32::System::Console::{
            CONSOLE_MODE, ENABLE_ECHO_INPUT, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE, SetConsoleMode,
        };
        // SAFETY: plain calls on this process's own standard input; a pipe has
        // no console mode, so the first call fails and nothing is changed.
        unsafe {
            let Ok(input) = GetStdHandle(STD_INPUT_HANDLE) else { return Self(None) };
            let mut mode = CONSOLE_MODE::default();
            if GetConsoleMode(input, &mut mode).is_err() {
                return Self(None);
            }
            let quiet = CONSOLE_MODE(mode.0 & !ENABLE_ECHO_INPUT.0);
            Self(SetConsoleMode(input, quiet).is_ok().then_some((input, mode)))
        }
    }
}

#[cfg(windows)]
impl Drop for Hidden {
    fn drop(&mut self) {
        if let Some((input, mode)) = self.0 {
            // SAFETY: the same handle and the mode it had before.
            let _ = unsafe { windows::Win32::System::Console::SetConsoleMode(input, mode) };
        }
    }
}

#[cfg(not(windows))]
struct Hidden;

#[cfg(not(windows))]
impl Hidden {
    fn new() -> Self {
        Self
    }
}
