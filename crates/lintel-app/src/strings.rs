//! Copy comes from `design/strings.*.json`, embedded at build time.

use std::collections::HashMap;
use std::sync::LazyLock;

pub const AR_JSON: &str = include_str!("../../../design/strings.ar.json");
pub const EN_JSON: &str = include_str!("../../../design/strings.en.json");

type Table = HashMap<String, String>;

fn parse(json: &str) -> Table {
    serde_json::from_str(json).expect("embedded string table is valid")
}

static AR: LazyLock<Table> = LazyLock::new(|| parse(AR_JSON));
static EN: LazyLock<Table> = LazyLock::new(|| parse(EN_JSON));

/// The text for `key`, or the key itself so a gap is visible on screen.
pub fn tr(key: &str, arabic: bool) -> String {
    let table = if arabic { &AR } else { &EN };
    table.get(key).cloned().unwrap_or_else(|| key.to_string())
}

/// Fills `{placeholders}`. Values must already be wrapped with `ltr` or `own`.
pub fn fill(key: &str, arabic: bool, values: &[(&str, &str)]) -> String {
    let template = tr(key, arabic);
    let mut out = String::with_capacity(template.len());
    let mut rest = template.as_str();
    // One pass, so a value that looks like a placeholder is left alone.
    while let Some(start) = rest.find('{') {
        let Some(end) = rest[start..].find('}').map(|i| start + i) else {
            break;
        };
        let name = &rest[start + 1..end];
        out.push_str(&rest[..start]);
        match values.iter().find(|(key, _)| *key == name) {
            Some((_, value)) => out.push_str(value),
            None => out.push_str(&rest[start..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}
