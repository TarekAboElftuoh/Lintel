//! Opt-in clipboard sync: text and pictures, size-capped, and never logged or stored.
//! Nothing is read or written while it is off. Received bytes stay `Zeroizing`
//! until they are on the OS clipboard, and are wiped on drop.

use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use zeroize::Zeroizing;

#[cfg(windows)]
use crate::runtime::clip_picture;

pub const CLIP_TEXT: u8 = 1;
pub const CLIP_PNG: u8 = lintel_core::clip::PNG;
const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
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

/// What may cross in either direction: bounded UTF-8 text (no NUL) or a bounded PNG.
pub fn may_sync(kind: u8, bytes: &[u8]) -> bool {
    match kind {
        CLIP_TEXT => {
            (1..=MAX_CLIP_BYTES).contains(&bytes.len())
                && !bytes.contains(&0)
                && std::str::from_utf8(bytes).is_ok()
        }
        CLIP_PNG => {
            (PNG_MAGIC.len()..=lintel_core::clip::MAX_PICTURE).contains(&bytes.len())
                && bytes.starts_with(PNG_MAGIC)
        }
        _ => false,
    }
}

/// An echo comes back at once. The same text later on is a new copy: the other
/// clipboard may hold something else by then.
const ECHO: Duration = Duration::from_secs(5);

/// Remembers which text just crossed, as a keyed hash and never as text.
/// Whatever arrived is not sent back, and whatever was sent is not applied.
#[derive(Default)]
struct EchoGuard {
    key: RandomState,
    shared: Option<(u64, Instant)>,
}

impl EchoGuard {
    fn knows(&self, peer: &[u8; 32], text: &[u8]) -> bool {
        self.shared.is_some_and(|(h, at)| h == self.key.hash_one((peer, text)) && at.elapsed() < ECHO)
    }

    fn remember(&mut self, peer: &[u8; 32], text: &[u8]) -> u64 {
        let h = self.key.hash_one((peer, text));
        self.shared = Some((h, Instant::now()));
        h
    }
    fn clear_if(&mut self, h: u64) { if self.shared.is_some_and(|(shared, _)| shared == h) { self.shared = None; } }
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

    /// Whatever the chosen device sent.
    pub fn take(&mut self, peer: &[u8; 32], kind: u8, bytes: &Zeroizing<Vec<u8>>) -> bool {
        if kind == CLIP_PNG { self.apply_picture(peer, bytes) } else { self.apply_remote(peer, kind, bytes) }
    }

    /// A picture from the phone, ready for Ctrl+V. Remembered in the echo guard
    /// so writing it to the Windows clipboard never bounces back.
    pub fn apply_picture(&self, peer: &[u8; 32], png: &Zeroizing<Vec<u8>>) -> bool {
        if !self.may_send(peer, CLIP_PNG, png) { return false; }
        let Ok(h) = self.guard.lock().map(|mut g| g.remember(peer, png)) else { return false };
        #[cfg(windows)]
        if !cfg!(test) && let Ok(rt) = tokio::runtime::Handle::try_current() {
            let (png, guard) = (png.clone(), Arc::clone(&self.guard));
            rt.spawn_blocking(move || {
                let ok = clip_picture::to_dib(&png).is_some_and(|dib| win::write_picture(&png, &dib));
                if !ok && let Ok(mut g) = guard.lock() { g.clear_if(h); }
            });
        }
        true
    }

    fn start_watcher(&mut self) {
        // A test must never listen to the clipboard of whoever runs it.
        #[cfg(windows)]
        if !cfg!(test) {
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
#[path = "clipboard_tests.rs"]
mod tests;
