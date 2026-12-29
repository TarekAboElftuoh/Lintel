//! Display-only formatting (blueprint 1.5). Never store, send, log or compare
//! the returned text: it carries direction marks.

pub const LRI: char = '\u{2066}';
pub const FSI: char = '\u{2068}';
pub const PDI: char = '\u{2069}';

/// A number with its unit, an IP, a fingerprint or a code.
pub fn ltr(text: &str) -> String {
    format!("{LRI}{text}{PDI}")
}

/// A file or device name. Direction marks inside it are removed first, so a
/// name cannot close its own isolate.
pub fn own(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !is_bidi_control(*c)).collect();
    format!("{FSI}{clean}{PDI}")
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Decimal units: 1 GB = 10^9 bytes.
pub fn size(bytes: u64) -> String {
    ltr(&match bytes {
        0 => "0 MB".to_string(),
        1_000_000_000.. => format!("{:.1} GB", bytes as f64 / 1e9),
        999_500.. => format!("{:.0} MB", bytes as f64 / 1e6),
        _ => format!("{:.0} KB", (bytes as f64 / 1e3).max(1.0)),
    })
}

pub fn speed(bytes_per_sec: u64) -> String {
    let mbps = bytes_per_sec as f64 / 1e6;
    ltr(&if mbps > 0.0 && mbps < 1.0 {
        format!("{mbps:.1} MB/s")
    } else {
        format!("{mbps:.0} MB/s")
    })
}

/// `XXX XXX`, never mirrored.
pub fn sas(code: u32) -> String {
    ltr(&format!("{:03} {:03}", code / 1000 % 1000, code % 1000))
}

/// Shortens in the middle and keeps the extension.
pub fn middle_ellipsis(name: &str, max: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= max || max < 3 {
        return name.to_string();
    }
    let ext = chars
        .iter()
        .rposition(|c| *c == '.')
        .map_or(0, |dot| chars.len() - dot);
    let tail = if ext + 1 < max {
        ext.max((max - 1) / 2)
    } else {
        (max - 1) / 2
    };
    let head: String = chars[..max - 1 - tail].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{head}…{end}")
}
