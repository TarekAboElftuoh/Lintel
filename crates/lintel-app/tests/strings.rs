//! Both tables match, every state has copy, and direction marks stay balanced.

use std::collections::{BTreeMap, BTreeSet};

use lintel_app::bind::headline;
use lintel_app::format::{FSI, LRI, PDI, middle_ellipsis, own, sas, size, speed};
use lintel_app::port::{MockPort, State, UiPort};
use lintel_app::strings::{AR_JSON, EN_JSON, fill};

fn table(json: &str) -> BTreeMap<String, String> {
    serde_json::from_str(json).expect("string table")
}

fn placeholders(text: &str) -> BTreeSet<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|s| s.split('}').next())
        .collect()
}

/// Every LRI/FSI is closed by a PDI, in order.
fn balanced(text: &str) -> bool {
    let depth = text.chars().try_fold(0u32, |depth, c| match c {
        LRI | FSI => Some(depth + 1),
        PDI => depth.checked_sub(1),
        _ => Some(depth),
    });
    depth == Some(0)
}

#[test]
fn tables_agree_and_hold_no_marks() {
    let (ar, en) = (table(AR_JSON), table(EN_JSON));
    assert_eq!(ar.keys().collect::<Vec<_>>(), en.keys().collect::<Vec<_>>());
    for (key, text) in &ar {
        assert_eq!(placeholders(text), placeholders(&en[key]), "{key}");
        for value in [text, &en[key]] {
            assert!(!value.is_empty(), "{key} is empty");
            assert!(!value.contains([LRI, FSI, PDI]), "{key} would double-wrap");
        }
    }
}

#[test]
fn mixed_arabic_and_units_are_isolated() {
    assert_eq!(size(4_200_000_000), "\u{2066}4.2 GB\u{2069}");
    assert_eq!(size(999_999), "\u{2066}1 MB\u{2069}");
    assert_eq!(speed(185_000_000), "\u{2066}185 MB/s\u{2069}");
    assert_eq!(sas(42_007), "\u{2066}042 007\u{2069}");
    let line = fill(
        "dock.done.of",
        true,
        &[("done", &size(1)), ("total", &size(3_100_000_000))],
    );
    assert_eq!(line, "\u{2066}1 KB\u{2069} من \u{2066}3.1 GB\u{2069}");
    assert!(balanced(&line));
}

#[test]
fn a_name_cannot_break_out_of_its_isolate() {
    assert_eq!(own("a\u{2069}\u{202E}b"), "\u{2068}ab\u{2069}");
    let line = fill("state.waiting", true, &[("name", &own("{name}"))]);
    assert_eq!(line, "مستني موافقة \u{2068}{name}\u{2069}");
}

#[test]
fn long_names_keep_their_extension() {
    assert_eq!(
        middle_ellipsis("holiday-video-final.mp4", 12),
        "holida…l.mp4"
    );
    assert_eq!(middle_ellipsis("short.txt", 12), "short.txt");
}

#[test]
fn every_state_has_balanced_copy_in_both_languages() {
    for state in State::ALL {
        let mut model = MockPort::in_state(state).snapshot();
        assert_eq!(model.state, state);
        for (arabic, paused) in [(true, false), (false, false), (true, true)] {
            model.paused = paused;
            let (head, sub) = headline(&model, "Phone", arabic);
            for text in [&head, &sub] {
                assert!(balanced(text), "{}: {text}", state.name());
                assert!(!text.contains(['{', '}']), "{}: {text}", state.name());
                assert!(
                    !text.starts_with("state.") && !text.starts_with("sub."),
                    "{text}"
                );
            }
            assert!(!head.is_empty());
        }
    }
}

#[test]
fn declined_and_paused_use_their_own_copy() {
    let mut declined = MockPort::in_state(State::Idle).snapshot();
    declined.error = Some(2);
    assert_eq!(
        headline(&declined, "Phone", false).0,
        "\u{2068}Phone\u{2069} said no"
    );

    let mut paused = MockPort::in_state(State::Degraded).snapshot();
    paused.paused = true;
    assert_eq!(
        headline(&paused, "Phone", false),
        ("Paused".into(), "No data is moving.".into())
    );
}
