//! Canonical relative paths. The receiver validates; a sender is never trusted.
//!
//! This is the lexical half of the defence. The filesystem layer must still open
//! relative to a directory handle and refuse reparse points at every level.

use crate::error::PathError;

/// Longest component, in UTF-8 bytes.
pub const MAX_COMPONENT_BYTES: usize = 255;
/// Most components in one path.
pub const MAX_DEPTH: usize = 64;

/// A validated relative path, `/`-separated. Only [`RelPath::parse`] builds one.
/// `Debug` is redacted so paths do not reach logs.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct RelPath(String);

impl RelPath {
    pub fn parse(raw: &str) -> Result<Self, PathError> {
        if raw.is_empty() {
            return Err(PathError::Empty);
        }
        if raw.starts_with(['/', '\\']) {
            return Err(PathError::Absolute);
        }
        if let [drive, b':', ..] = raw.as_bytes()
            && drive.is_ascii_alphabetic()
        {
            return Err(PathError::DrivePrefix);
        }
        if raw.chars().any(char::is_control) {
            return Err(PathError::ControlChar);
        }
        if raw.contains(':') {
            return Err(PathError::Colon);
        }
        if raw.chars().any(is_illegal_char) {
            return Err(PathError::IllegalChar);
        }
        let mut depth = 0;
        for part in raw.split(['/', '\\']) {
            depth += 1;
            if depth > MAX_DEPTH {
                return Err(PathError::TooDeep);
            }
            check_component(part)?;
        }
        Ok(Self(raw.replace('\\', "/")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn components(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }
}

impl core::fmt::Debug for RelPath {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("RelPath(<redacted>)")
    }
}

/// Windows/FAT illegal filename characters and Unicode BiDi override format
/// codepoints (`Cf`) that enable filename-extension spoofing (e.g. RLO).
fn is_illegal_char(c: char) -> bool {
    matches!(
        c,
        '<' | '>'
            | '"'
            | '|'
            | '?'
            | '*'
            | '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
    )
}

fn check_component(part: &str) -> Result<(), PathError> {
    match part {
        "" => Err(PathError::EmptyComponent),
        "." | ".." => Err(PathError::DotComponent),
        _ if part.len() > MAX_COMPONENT_BYTES => Err(PathError::ComponentTooLong),
        _ if part.ends_with(['.', ' ']) => Err(PathError::TrailingDotOrSpace),
        _ if is_reserved(part) => Err(PathError::ReservedName),
        _ => Ok(()),
    }
}

/// Windows device names, with or without an extension (`nul.tar.gz`, `CON .txt`).
fn is_reserved(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(number) = upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"))
    else {
        return false;
    };
    let mut chars = number.chars();
    // Windows also reserves the superscript digits.
    matches!(chars.next(), Some('1'..='9' | '¹' | '²' | '³')) && chars.next().is_none()
}
