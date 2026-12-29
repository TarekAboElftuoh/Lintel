//! Opt-in clipboard sync: text only, size-capped, and never logged or stored.
//! Nothing is read or written while it is off. Received bytes stay `Zeroizing`
//! until they are on the OS clipboard, and are wiped on drop.

use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::mpsc;
use zeroize::Zeroizing;

pub const CLIP_TEXT: u8 = 1;
/// UTF-8 bytes. The same on Android, where a longer text may not fit through Binder.
pub const MAX_CLIP_BYTES: usize = 128 * 1024;
pub const EXCLUDE_MONITOR_FORMAT: &str = "ExcludeClipboardContentFromMonitorProcessing";
pub const CAN_INCLUDE_HISTORY_FORMAT: &str = "CanIncludeInClipboardHistory";
pub const CAN_UPLOAD_CLOUD_FORMAT: &str = "CanUploadToCloudClipboard";
pub const CLIPBOARD_VIEWER_IGNORE_FORMAT: &str = "Clipboard Viewer Ignore";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExclusionSnapshot {
    pub exclude_monitor: bool,
    pub viewer_ignore: bool,
    pub can_include_history: Option<u32>,
}

/// Returns `true` when clipboard content must NEVER be synced (password managers).
pub fn should_exclude(snap: &ExclusionSnapshot) -> bool {
    snap.exclude_monitor || snap.viewer_ignore || snap.can_include_history == Some(0)
}

/// What may cross in either direction: UTF-8 text within the cap. A NUL would
/// cut the text short on Windows, so the two sides would no longer agree.
pub fn may_sync(kind: u8, bytes: &[u8]) -> bool {
    kind == CLIP_TEXT
        && (1..=MAX_CLIP_BYTES).contains(&bytes.len())
        && !bytes.contains(&0)
        && std::str::from_utf8(bytes).is_ok()
}

/// Remembers which text both sides hold, as a keyed hash and never as text.
/// Whatever arrived is not sent back, and whatever was sent is not applied.
#[derive(Default)]
struct EchoGuard {
    key: RandomState,
    shared: Option<u64>,
}

impl EchoGuard {
    fn knows(&self, peer: &[u8; 32], text: &[u8]) -> bool {
        self.shared == Some(self.key.hash_one((peer, text)))
    }

    fn remember(&mut self, peer: &[u8; 32], text: &[u8]) -> u64 {
        let h = self.key.hash_one((peer, text));
        self.shared = Some(h);
        h
    }
    fn clear_if(&mut self, h: u64) { if self.shared == Some(h) { self.shared = None; } }
}

pub struct ClipboardBridge {
    enabled: Arc<AtomicBool>,
    guard: Arc<Mutex<EchoGuard>>,
    tx: mpsc::UnboundedSender<(u8, Zeroizing<Vec<u8>>)>,
    #[cfg(windows)]
    watcher_hwnd: Option<isize>,
    watcher_thread: Option<std::thread::JoinHandle<()>>,
}

impl ClipboardBridge {
    pub fn new(tx: mpsc::UnboundedSender<(u8, Zeroizing<Vec<u8>>)>) -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(false)), guard: Arc::new(Mutex::new(EchoGuard::default())),
            tx, #[cfg(windows)] watcher_hwnd: None, watcher_thread: None,
        }
    }

    pub fn set_enabled(&mut self, enable: bool) {
        let was = self.enabled.swap(enable, Ordering::SeqCst);
        if enable && !was { self.start_watcher(); }
        else if !enable && was {
            self.stop_watcher();
            if let Ok(mut g) = self.guard.lock() { g.shared = None; }
        }
    }

    /// Whether text copied here may go to `peer` now: allowed, and news to it.
    pub fn may_send(&self, peer: &[u8; 32], kind: u8, bytes: &[u8]) -> bool {
        let knows = self.guard.lock().is_ok_and(|g| g.knows(peer, bytes));
        self.enabled.load(Ordering::SeqCst) && may_sync(kind, bytes) && !knows
    }

    pub fn sent(&mut self, peer: &[u8; 32], bytes: &[u8]) {
        if let Ok(mut g) = self.guard.lock() { g.remember(peer, bytes); }
    }

    /// Puts text from `peer` on the clipboard. Returns whether it was taken.
    pub fn apply_remote(&mut self, peer: &[u8; 32], kind: u8, bytes: &Zeroizing<Vec<u8>>) -> bool {
        if !self.may_send(peer, kind, bytes) { return false; }
        let Ok(h) = self.guard.lock().map(|mut g| g.remember(peer, bytes)) else { return false };
        #[cfg(windows)]
        if !cfg!(test) {
            let (buf, guard) = (Zeroizing::new(bytes.to_vec()), Arc::clone(&self.guard));
            let write = move || if !win::write_text(&buf) && let Ok(mut g) = guard.lock() { g.clear_if(h); };
            if let Ok(rt) = tokio::runtime::Handle::try_current() { rt.spawn_blocking(write); } else { write(); }
        }
        true
    }

    fn start_watcher(&mut self) {
        #[cfg(windows)]
        {
            let (hwnd_tx, hwnd_rx) = std::sync::mpsc::sync_channel::<isize>(1);
            let (en, tx) = (self.enabled.clone(), self.tx.clone());
            self.watcher_thread = std::thread::Builder::new().name("lintel-clipboard".into())
                .spawn(move || win::run_watcher(en, tx, hwnd_tx)).ok();
            self.watcher_hwnd = hwnd_rx.recv().ok().filter(|&h| h != 0);
        }
    }

    fn stop_watcher(&mut self) {
        #[cfg(windows)]
        if let Some(raw) = self.watcher_hwnd.take() { win::stop_watcher_hwnd(raw); }
        if let Some(handle) = self.watcher_thread.take() {
            if let Ok(rt) = tokio::runtime::Handle::try_current() { rt.spawn_blocking(move || { let _ = handle.join(); }); }
            else { let _ = handle.join(); }
        }
    }
}

impl Drop for ClipboardBridge {
    fn drop(&mut self) { self.enabled.store(false, Ordering::SeqCst); self.stop_watcher(); }
}

#[cfg(windows)]
#[path = "clipboard_win.rs"]
mod win;

#[cfg(test)]
mod tests {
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
        a.ensure_engine(A, "a".into(), Channel::Wifi);
        a.ensure_engine(B, "b".into(), Channel::Wifi);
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
    fn only_bounded_plain_text_may_cross() {
        assert!(may_sync(CLIP_TEXT, "نص".as_bytes()));
        assert!(may_sync(CLIP_TEXT, &vec![b'a'; MAX_CLIP_BYTES]));
        assert!(!may_sync(CLIP_TEXT, &vec![b'a'; MAX_CLIP_BYTES + 1]));
        assert!(!may_sync(CLIP_TEXT, b"") && !may_sync(CLIP_TEXT, b"a\0b"));
        assert!(!may_sync(CLIP_TEXT, &[0xff, 0xfe]));
        assert!(!may_sync(2, b"\x89PNG\r\n\x1a\n"), "pictures stay where they are");
    }

    #[test]
    fn exclusion_filters_password_manager_formats() {
        assert!(!should_exclude(&ExclusionSnapshot::default()));
        assert!(!should_exclude(&ExclusionSnapshot { can_include_history: Some(1), ..Default::default() }));
        assert!(should_exclude(&ExclusionSnapshot { exclude_monitor: true, ..Default::default() }));
        assert!(should_exclude(&ExclusionSnapshot { viewer_ignore: true, ..Default::default() }));
        assert!(should_exclude(&ExclusionSnapshot { can_include_history: Some(0), ..Default::default() }));
    }
}
