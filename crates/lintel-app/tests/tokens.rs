//! design/tokens.json is the source of truth: contrast floors hold, and
//! ui/theme.slint carries the same colours.

use serde_json::Value;

const TOKENS: &str = include_str!("../../../design/tokens.json");
const THEME: &str = include_str!("../ui/theme.slint");
const APP: &str = include_str!("../ui/app.slint");

fn tokens() -> Value {
    serde_json::from_str(TOKENS).expect("tokens.json")
}

fn luminance(hex: &str) -> f64 {
    let value = u32::from_str_radix(hex.trim_start_matches('#'), 16).expect("hex colour");
    let channel = |shift: u32| {
        let c = f64::from((value >> shift) & 0xff) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

fn contrast(tokens: &Value, a: &str, b: &str) -> f64 {
    let get = |name: &str| luminance(tokens["color"][name].as_str().expect(name));
    let (x, y) = (get(a), get(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn text_meets_its_floor() {
    let tokens = tokens();
    let floor = tokens["contrast"]["text-min"].as_f64().expect("text-min");
    let grounds = ["canvas", "well"];
    let mut pairs: Vec<(&str, &str)> =
        ["text", "text-dim", "unlit", "main", "ok", "warn", "danger"]
            .into_iter()
            .flat_map(|fg| grounds.map(|bg| (fg, bg)))
            .collect();
    pairs.extend([
        ("on-main", "main"),
        ("on-main", "main-hover"),
        ("on-main", "danger"),
    ]);
    pairs.extend([("text", "aim"), ("text-dim", "aim"), ("danger", "danger-well")]);
    for (fg, bg) in pairs {
        let ratio = contrast(&tokens, fg, bg);
        assert!(ratio >= floor, "{fg} on {bg}: {ratio:.2}");
    }
}

#[test]
fn control_edges_and_graphics_meet_their_floor() {
    let tokens = tokens();
    let floor = tokens["contrast"]["graphic-min"]
        .as_f64()
        .expect("graphic-min");
    for (fg, bg) in [("edge", "canvas"), ("edge", "well"), ("main", "aim")] {
        let ratio = contrast(&tokens, fg, bg);
        assert!(ratio >= floor, "{fg} on {bg}: {ratio:.2}");
    }
    // Blueprint 1.1: unlit falls short on the drop target, so it is never used there.
    assert!(contrast(&tokens, "unlit", "aim") < 4.5);
}

#[test]
fn theme_matches_tokens() {
    let tokens = tokens();
    let mut count = 0;
    for (group, prefix) in [("color", ""), ("brand", "brand-")] {
        for (name, value) in tokens[group].as_object().expect(group) {
            let line = format!("property <color> {prefix}{name}: {};", value.as_str().expect("hex"));
            assert!(THEME.contains(&line), "theme.slint lacks `{line}`");
            count += 1;
        }
    }
    assert_eq!(THEME.matches("property <color>").count(), count);
    for (group, prefix) in [("radius", "radius-"), ("space", "space-")] {
        for (name, value) in tokens[group].as_object().expect(group) {
            let line = format!("{prefix}{name}: {value}px;");
            assert!(THEME.contains(&line), "theme.slint lacks `{line}`");
        }
    }
}

#[test]
fn sizes_type_and_motion_match_tokens() {
    let tokens = tokens();
    let has = |line: String| assert!(THEME.contains(&line), "theme.slint lacks `{line}`");
    for name in ["regular", "numeric-weight", "bold", "label"] {
        has(format!("property <int> {name}: {};", tokens["font"][name]));
    }
    for name in [
        "column",
        "target",
        "primary-height",
        "edge-width",
        "focus-width",
        "focus-offset",
    ] {
        has(format!(" {name}: {}px;", tokens["size"][name]));
    }
    for (name, value) in tokens["type"].as_object().expect("type") {
        has(format!("type-{name}: {value}px;"));
    }
    for (name, value) in tokens["motion"].as_object().expect("motion") {
        match name.as_str() {
            "easing" => {}
            // A guard runs its full time in any case; all else lands at once
            // with Reduce Motion.
            guard if guard.starts_with("arm-") => has(format!("{name}: {value}ms;")),
            ms if ms.ends_with("-ms") => has(format!("{name}: root.still ? 0ms : {value}ms;")),
            px if px.ends_with("-travel") => has(format!("{name}: {value}px;")),
            _ => has(format!("{name}: {value};")),
        }
    }
    for side in ["width", "height"] {
        let line = format!(
            "min-{side}: {}px;",
            tokens["size"][format!("window-min-{side}")]
        );
        assert!(APP.contains(&line), "app.slint lacks `{line}`");
    }
}

/// Every colour and every type size comes from the theme, so none can drift.
#[test]
fn no_look_is_typed_by_hand() {
    let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = 0;
    for dir in [ui.clone(), ui.join("sheets")] {
        for entry in std::fs::read_dir(dir).expect("ui folder") {
            let path = entry.expect("entry").path();
            if path.extension().is_none_or(|ext| ext != "slint") || path.ends_with("theme.slint") {
                continue;
            }
            files += 1;
            let text = std::fs::read_to_string(&path).expect("slint file");
            for (at, line) in text.lines().enumerate() {
                let hex = line.split('#').skip(1).any(|rest| {
                    rest.len() >= 3 && rest.bytes().take(3).all(|b| b.is_ascii_hexdigit())
                });
                let size = line.split("font-size:").skip(1).any(|rest| {
                    rest.trim_start().starts_with(|c: char| c.is_ascii_digit())
                });
                assert!(!hex && !size, "{}:{}: {line}", path.display(), at + 1);
            }
        }
    }
    assert!(files > 20, "only {files} files looked at");
}
