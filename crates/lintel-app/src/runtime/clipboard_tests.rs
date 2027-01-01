//! Consent, echoes, and what may cross at all.

use super::*;

const A: [u8; 32] = [1; 32];
const B: [u8; 32] = [2; 32];

fn bridge() -> ClipboardBridge {
    ClipboardBridge::new(mpsc::unbounded_channel().0)
}

fn text(s: &str) -> Zeroizing<Vec<u8>> {
    Zeroizing::new(s.as_bytes().to_vec())
}

#[test]
fn nothing_crosses_until_it_is_turned_on() {
    let mut clip = bridge();
    assert!(!clip.may_send(&A, CLIP_TEXT, b"hi"));
    assert!(!clip.apply_remote(&A, CLIP_TEXT, &text("hi")));
    clip.enabled.store(true, Ordering::SeqCst);
    assert!(clip.may_send(&A, CLIP_TEXT, b"hi"));
    assert!(clip.apply_remote(&A, CLIP_TEXT, &text("hi")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clip_is_taken_only_with_consent_and_from_the_chosen_device() {
    use crate::port::{Channel, DeviceId};
    use crate::runtime::tests_routing::actor;
    let (mut a, _rx, dir) = actor("clip", &[A, B]);
    a.ensure_engine(A, Channel::Wifi);
    a.ensure_engine(B, Channel::Wifi);
    a.selected = Some(DeviceId::Paired(A));
    // As if on, but with no stored consent.
    a.clipboard.enabled.store(true, Ordering::SeqCst);
    let clip = || lintel_core::Event::Clip { kind: CLIP_TEXT, bytes: text("secret") };
    assert!(!a.store.prefs().clipboard, "off until it is asked for");
    a.on_core_event(A, clip());
    assert!(a.clipboard.may_send(&A, CLIP_TEXT, b"secret"), "not taken");

    let mut prefs = a.store.prefs().clone();
    prefs.clipboard = true;
    a.store.set_prefs(prefs).unwrap();
    a.on_core_event(B, clip());
    assert!(a.clipboard.may_send(&B, CLIP_TEXT, b"secret"), "not the chosen device");
    a.on_core_event(A, clip());
    assert!(!a.clipboard.may_send(&A, CLIP_TEXT, b"secret"), "taken, and never sent back");

    // Just started: nothing is chosen yet, and one device is connected.
    a.selected = None;
    let up = |link| lintel_core::Event::LinkUp { link, channel: lintel_proto::TransportChannel::WifiLan };
    a.on_core_event(B, up(1));
    a.on_core_event(B, clip());
    assert!(!a.clipboard.may_send(&B, CLIP_TEXT, b"secret"), "the only one counts as chosen");
    // With two there is no telling which: neither is trusted with it.
    a.on_core_event(A, up(2));
    a.on_core_event(A, clip());
    assert!(a.clipboard.may_send(&A, CLIP_TEXT, b"secret"));
    // The text itself is nowhere in what the UI gets.
    a.publish();
    assert!(!format!("{:?}", a.model).contains("secret"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn synced_text_never_echoes() {
    let mut clip = bridge();
    clip.enabled.store(true, Ordering::SeqCst);
    // Received, so the watcher's report of it is not sent back.
    assert!(clip.apply_remote(&A, CLIP_TEXT, &text("from A")));
    assert!(!clip.may_send(&A, CLIP_TEXT, b"from A"));
    // Sent, so its return is not written again.
    clip.sent(&A, b"from here");
    assert!(!clip.apply_remote(&A, CLIP_TEXT, &text("from here")));
    // Another device has not seen it, and older text is news again.
    assert!(clip.may_send(&B, CLIP_TEXT, b"from here"));
    assert!(clip.may_send(&A, CLIP_TEXT, b"from A"));
}

#[test]
fn only_bounded_text_or_png_may_cross() {
    assert!(may_sync(CLIP_TEXT, "نص".as_bytes()));
    assert!(may_sync(CLIP_TEXT, &vec![b'a'; MAX_CLIP_BYTES]));
    assert!(!may_sync(CLIP_TEXT, &vec![b'a'; MAX_CLIP_BYTES + 1]));
    assert!(!may_sync(CLIP_TEXT, b"") && !may_sync(CLIP_TEXT, b"a\0b"));
    assert!(!may_sync(CLIP_TEXT, &[0xff, 0xfe]));
    assert!(may_sync(CLIP_PNG, b"\x89PNG\r\n\x1a\n"));
    assert!(!may_sync(CLIP_PNG, b"GIF89a"));
    assert!(!may_sync(99, b"\x89PNG\r\n\x1a\n"));
}

#[test]
fn exclusion_filters_password_manager_formats() {
    assert!(!should_exclude(&ExclusionSnapshot::default()));
    assert!(!should_exclude(&ExclusionSnapshot { can_include_history: Some(1), ..Default::default() }));
    assert!(should_exclude(&ExclusionSnapshot { exclude_monitor: true, ..Default::default() }));
    assert!(should_exclude(&ExclusionSnapshot { viewer_ignore: true, ..Default::default() }));
    assert!(should_exclude(&ExclusionSnapshot { can_include_history: Some(0), ..Default::default() }));
}

/// Changes the clipboard of whoever runs it, so only by hand: `--ignored picture`.
/// Then look at it, or paste it.
#[cfg(windows)]
#[test]
#[ignore = "replaces what is on the clipboard"]
fn a_picture_lands_on_the_real_clipboard() {
    let (width, height) = (1240u32, 2772u32);
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgb);
    let data: Vec<u8> = (0..height).flat_map(|y| (0..width).flat_map(move |x| [(x / 5) as u8, (y / 11) as u8, 90])).collect();
    encoder.write_header().unwrap().write_image_data(&data).unwrap();
    let start = Instant::now();
    let dib = crate::runtime::clip_picture::to_dib(&png).unwrap();
    assert!(win::write_picture(&png, &dib));
    println!("{} KB png, on the clipboard after {:?}", png.len() / 1000, start.elapsed());
}

/// Copy something first, such as a Win+Shift+S: `--ignored real_copy --nocapture`.
#[cfg(windows)]
#[test]
#[ignore = "reads what is on the clipboard"]
fn a_real_copy_is_read() {
    let (kind, bytes) = win::read_payload().unwrap();
    println!("kind {kind}, {} bytes", bytes.len());
    assert!(may_sync(kind, &bytes), "nothing here that may cross");
}
