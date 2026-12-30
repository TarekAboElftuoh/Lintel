//! Small display values that the live and the demo binding share.

use crate::HistoryRow;
use crate::format::{ltr, middle_ellipsis, own, size};
use crate::port::{Channel, LiveHistory};
use crate::strings::{fill, tr};

/// The big number alone; its unit is drawn next to it.
pub fn figure(bytes_per_sec: u64) -> String {
    let mbps = bytes_per_sec as f64 / 1e6;
    if (0.05..1.0).contains(&mbps) {
        format!("{mbps:.1}")
    } else {
        format!("{mbps:.0}")
    }
}

/// "702 MB of 4.2 GB, 37 s left"; no guess while nothing moves.
pub fn left(done: u64, total: u64, bytes_per_sec: u64, arabic: bool) -> String {
    let (moved, all) = (size(done), size(total));
    if total == 0 {
        return String::new();
    }
    if bytes_per_sec == 0 || done >= total {
        return fill("dock.done.of", arabic, &[("done", &moved), ("total", &all)]);
    }
    let secs = (total - done).div_ceil(bytes_per_sec);
    let (key, n) = match secs {
        0..=90 => ("eta.secs", secs),
        91..=5400 => ("eta.mins", (secs + 30) / 60),
        _ => ("eta.hours", (secs + 1800) / 3600),
    };
    let left = fill(key, arabic, &[("n", &ltr(&n.to_string()))]);
    fill("dock.done.left", arabic, &[("done", &moved), ("total", &all), ("left", &left)])
}

/// Second line of a node: the lanes that are up, and whether copied text is shared.
pub fn device_hint(lanes: &[bool; 4], synced: bool, arabic: bool) -> String {
    let up = Channel::ALL.iter().zip(lanes).filter(|(_, up)| **up);
    let hint = up.map(|(channel, _)| tr(channel.key(), arabic)).collect::<Vec<_>>().join(" · ");
    if synced { fill("device.clip", arabic, &[("hint", &hint)]) } else { hint }
}

/// "5 min" since `at`, both in Unix seconds.
pub fn ago(at: u64, now: u64, arabic: bool) -> String {
    let (key, n) = match now.saturating_sub(at) {
        0..=59 => return tr("ago.now", arabic),
        s @ 60..=3599 => ("ago.mins", s / 60),
        s @ 3600..=86_399 => ("ago.hours", s / 3600),
        s => ("ago.days", s / 86_400),
    };
    fill(key, arabic, &[("n", &ltr(&n.to_string()))])
}

/// One line of History. Names and sizes are isolated, so nothing else in the
/// line would tell an Arabic one where to start.
pub fn history_row(entry: &LiveHistory, now: u64, arabic: bool) -> HistoryRow {
    let more = if entry.more > 0 { format!(" {}", ltr(&format!("+{}", entry.more))) } else { String::new() };
    let start = if arabic { "\u{200F}" } else { "" };
    HistoryRow {
        id: entry.id.to_string().into(),
        title: format!("{start}{}{more}", own(&middle_ellipsis(&entry.title, 48))).into(),
        detail: format!("{start}{}", [own(&entry.name), size(entry.bytes), ago(entry.at, now, arabic)].join("  ·  ")).into(),
        received: entry.received,
        again: entry.again,
    }
}

/// Icon only. Peers do not announce what they are, so a paired device counts
/// as a phone unless its name says computer; an unpaired one gets no claim.
pub fn device_kind(paired: bool, name: &str) -> i32 {
    let name = name.to_lowercase();
    let computer = ["desktop", "laptop", "-pc", "لابتوب", "كمبيوتر"];
    if !paired {
        2
    } else {
        i32::from(computer.iter().any(|word| name.contains(word)))
    }
}

/// A folder says what it is until its files are counted.
pub fn item_detail(bytes: u64, folder: bool, arabic: bool) -> String {
    if folder && bytes == 0 { tr("browse.folder", arabic) } else { size(bytes) }
}

/// 0 file, 1 photo, 2 video, by extension.
pub fn item_kind(name: &str) -> i32 {
    let ext = name.rsplit_once('.').map(|(_, ext)| ext.to_lowercase());
    match ext.as_deref() {
        Some("jpg" | "jpeg" | "png" | "heic" | "webp" | "gif" | "avif" | "dng") => 1,
        Some("mp4" | "mov" | "mkv" | "webm" | "avi" | "3gp" | "m4v") => 2,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_left_is_only_given_while_bytes_move() {
        let text = left(702_000_000, 4_200_000_000, 96_000_000, false);
        let want = [ltr("702 MB"), ltr("4.2 GB"), ltr("37")];
        assert_eq!(text, format!("{} of {}, {} s left", want[0], want[1], want[2]));
        assert!(!left(702_000_000, 4_200_000_000, 0, false).contains("left"));
        assert!(!left(5, 5, 1, false).contains("left"));
        assert_eq!(left(0, 0, 0, true), "");
        assert_eq!(figure(134_000_000), "134");
        assert_eq!((figure(200_000), figure(0)), ("0.2".into(), "0".into()));
    }

    #[test]
    fn age_is_one_short_unit() {
        let ages = [5, 60, 7200, 200_000].map(|s| ago(1_000_000, 1_000_000 + s, false));
        assert_eq!(ages, ["now".into(), format!("{} min", ltr("1")), format!("{} h", ltr("2")), format!("{} d", ltr("2"))]);
        assert_eq!(ago(50, 10, false), "now", "a clock that was set back");
    }

    #[test]
    fn an_unpaired_device_gets_no_kind() {
        assert_eq!(device_kind(false, "DESKTOP-1"), 2);
        assert_eq!(device_kind(true, "DESKTOP-1"), 1);
        assert_eq!(device_kind(true, "OnePlus 12R"), 0);
    }
}
