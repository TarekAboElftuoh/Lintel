//! Row D unit tests: DPI-scaled hit-testing, drop-routing rules, path/text
//! collection, folder expansion, and mini-target row hit-testing / U6 default.

use std::path::PathBuf;

use crate::drop::data::{Payload, clean_text, collect_paths, expand_paths};
use crate::drop::mini::{ENABLED_BY_DEFAULT, MiniController, MiniRow, mini_row_at};
use crate::drop::target::client_to_logical;
use crate::drop::{DropAction, TargetKind, route_drop};
use crate::scene::{Rect, Scene};

#[test]
fn dpi_scaled_hit_test_matches_live_device_bounds() {
    let mut scene = Scene::default();
    scene.set_device(
        0,
        Rect {
            x: 100.0,
            y: 80.0,
            width: 200.0,
            height: 72.0,
        },
    );
    scene.set_device(
        1,
        Rect {
            x: 320.0,
            y: 80.0,
            width: 200.0,
            height: 72.0,
        },
    );

    // 100% DPI (96): (150, 100) -> logical (150, 100) -> device 0.
    let (x, y) = client_to_logical(150, 100, 96);
    assert_eq!(scene.device_at(x, y), Some(0));

    // 150% DPI (144): physical (570, 150) -> logical (380, 100) -> device 1.
    let (x, y) = client_to_logical(570, 150, 144);
    assert_eq!(scene.device_at(x, y), Some(1));

    // 200% DPI (192): physical (168, 200) -> logical (84, 100) -> inside 18px grow of device 0.
    let (x, y) = client_to_logical(168, 200, 192);
    assert_eq!(scene.device_at(x, y), Some(0));

    // 200% DPI (192): physical (160, 200) -> logical (80, 100) -> outside 18px grow (100 - 18 = 82).
    let (x, y) = client_to_logical(160, 200, 192);
    assert_eq!(scene.device_at(x, y), None);

    // Zero DPI falls back cleanly to 96 (1.0x).
    assert_eq!(client_to_logical(120, 90, 0), (120.0, 90.0));
}

#[test]
fn drop_routing_rules_paired_tray_and_sheet() {
    let files = Payload::Files(vec![PathBuf::from("photo.jpg")]);
    let paired = TargetKind::Paired { peer_key: [7; 32] };

    // Paired device -> start/queue send immediately.
    assert_eq!(
        route_drop(false, paired.clone(), files.clone()),
        DropAction::SendTo {
            peer_key: [7; 32],
            payload: files.clone(),
        }
    );

    // Elsewhere -> queue to tray.
    assert_eq!(
        route_drop(false, TargetKind::Tray, files.clone()),
        DropAction::QueueTray {
            payload: files.clone(),
        }
    );

    // Open sheet refuses any drop.
    assert_eq!(
        route_drop(true, paired.clone(), files),
        DropAction::Refused
    );

    // Empty file list or whitespace-only text is refused.
    assert_eq!(
        route_drop(false, paired, Payload::Files(vec![])),
        DropAction::Refused
    );
    assert_eq!(
        route_drop(false, TargetKind::Tray, Payload::Text("   \t\n".into())),
        DropAction::Refused
    );
}

#[test]
fn path_collection_rejects_empty_invalid_and_deduplicates() {
    assert_eq!(collect_paths(Vec::<PathBuf>::new()), None);
    assert_eq!(
        collect_paths([
            PathBuf::from(""),
            PathBuf::from("   "),
            PathBuf::from("bad\0name.txt"),
        ]),
        None
    );

    let collected = collect_paths([
        PathBuf::from("C:\\a.txt"),
        PathBuf::from(""),
        PathBuf::from("C:\\b.txt"),
        PathBuf::from("C:\\a.txt"),
    ]);
    assert_eq!(
        collected,
        Some(vec![PathBuf::from("C:\\a.txt"), PathBuf::from("C:\\b.txt")])
    );

    assert_eq!(clean_text("\0\0".into()), None);
    assert_eq!(clean_text("   \n".into()), None);
    assert_eq!(
        clean_text("https://local.test\0\0".into()),
        Some("https://local.test".into())
    );
}

#[test]
fn expand_paths_walks_real_directory() {
    let base = std::env::temp_dir().join(format!("lintel-drop-test-{}", std::process::id()));
    let nested = base.join("sub");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&nested).expect("create temp dir");
    let f1 = base.join("a.txt");
    let f2 = nested.join("b.txt");
    std::fs::write(&f1, b"hello").expect("write f1");
    std::fs::write(&f2, b"world").expect("write f2");

    let mut expanded = expand_paths(vec![base.clone()]);
    expanded.sort();
    let mut expected = vec![f1, f2];
    expected.sort();
    assert_eq!(expanded, expected);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn mini_target_is_off_by_default_and_hit_tests_56px_rows() {
    const { assert!(!ENABLED_BY_DEFAULT) };
    let ctrl = MiniController::default();
    assert!(!ctrl.is_enabled());
    // U6: offered once after the first successful drag.
    assert!(ctrl.note_first_drag());
    assert!(!ctrl.note_first_drag());

    // 2 paired devices + "Add to tray" = 3 rows of 56 px.
    assert_eq!(mini_row_at(-1.0, 2), None);
    assert_eq!(mini_row_at(10.0, 2), Some(MiniRow::Device(0)));
    assert_eq!(mini_row_at(60.0, 2), Some(MiniRow::Device(1)));
    assert_eq!(mini_row_at(120.0, 2), Some(MiniRow::AddToTray));
    assert_eq!(mini_row_at(180.0, 2), None);

    // Clamps to MAX_MINI_DEVICES (3) even if more are passed.
    assert_eq!(mini_row_at(170.0, 5), Some(MiniRow::AddToTray));
}

#[test]
fn only_the_stage_and_the_browser_sheet_take_drops() {
    use crate::Sheet;
    let takes = |sheet| crate::drop::takes_drops(sheet);
    assert!(takes(Sheet::None) && takes(Sheet::Portal));
    for sheet in [Sheet::Connect, Sheet::Sas, Sheet::Offer, Sheet::Settings, Sheet::Browse] { assert!(!takes(sheet)); }
}
