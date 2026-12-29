//! Opt-in Windows OS clipboard bridge with zeroization and exclusion filtering.
//! Received bytes stay `Zeroizing<Vec<u8>>` until written to the OS clipboard
//! and wiped on drop; watcher runs ONLY when `receive-clipboard` is enabled.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use tokio::sync::mpsc;
use zeroize::Zeroizing;

pub const CLIP_TEXT: u8 = 1;
pub const CLIP_PNG: u8 = 2;
pub const MAX_CLIP_BYTES: usize = 1 << 20;
pub const EXCLUDE_MONITOR_FORMAT: &str = "ExcludeClipboardContentFromMonitorProcessing";
pub const CAN_INCLUDE_HISTORY_FORMAT: &str = "CanIncludeInClipboardHistory";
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

pub struct ClipboardBridge {
    enabled: Arc<AtomicBool>,
    last_written_seq: Arc<AtomicU32>,
    tx: mpsc::UnboundedSender<(u8, Zeroizing<Vec<u8>>)>,
    #[cfg(windows)]
    watcher_hwnd: Option<isize>,
    watcher_thread: Option<std::thread::JoinHandle<()>>,
}

impl ClipboardBridge {
    pub fn new(tx: mpsc::UnboundedSender<(u8, Zeroizing<Vec<u8>>)>) -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(false)),
            last_written_seq: Arc::new(AtomicU32::new(0)),
            tx,
            #[cfg(windows)]
            watcher_hwnd: None,
            watcher_thread: None,
        }
    }

    pub fn set_enabled(&mut self, enable: bool) {
        let was = self.enabled.swap(enable, Ordering::SeqCst);
        if enable && !was { self.start_watcher(); } else if !enable && was { self.stop_watcher(); }
    }

    pub fn apply_remote(&self, kind: u8, bytes: Zeroizing<Vec<u8>>) {
        if !self.enabled.load(Ordering::SeqCst) || bytes.is_empty() || bytes.len() > MAX_CLIP_BYTES {
            drop(bytes);
            return;
        }
        #[cfg(windows)]
        if let Some(seq) = win::write_clipboard(kind, bytes) { self.last_written_seq.store(seq, Ordering::SeqCst); }
        #[cfg(not(windows))]
        let _ = (kind, bytes);
    }

    fn start_watcher(&mut self) {
        #[cfg(windows)]
        {
            let (hwnd_tx, hwnd_rx) = std::sync::mpsc::sync_channel::<isize>(1);
            let (en, seq, tx) = (self.enabled.clone(), self.last_written_seq.clone(), self.tx.clone());
            self.watcher_thread = std::thread::Builder::new().name("lintel-clipboard".into())
                .spawn(move || win::run_watcher(en, seq, tx, hwnd_tx)).ok();
            self.watcher_hwnd = hwnd_rx.recv().ok().filter(|&h| h != 0);
        }
    }

    fn stop_watcher(&mut self) {
        #[cfg(windows)]
        if let Some(raw) = self.watcher_hwnd.take() { win::stop_watcher_hwnd(raw); }
        if let Some(handle) = self.watcher_thread.take() { let _ = handle.join(); }
    }
}

impl Drop for ClipboardBridge {
    fn drop(&mut self) { self.enabled.store(false, Ordering::SeqCst); self.stop_watcher(); }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ptr;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::DataExchange::{
        AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
        GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
    };
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        HWND_MESSAGE, MSG, PostMessageW, PostQuitMessage, RegisterClassW, TranslateMessage,
        WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WNDCLASSW,
    };
    use windows::core::{PCWSTR, w};

    fn reg_fmt(name: &str) -> u32 {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) }
    }

    fn read_dword(fmt: u32) -> Option<u32> {
        if fmt == 0 || unsafe { IsClipboardFormatAvailable(fmt) }.is_err() { return None; }
        let hglobal = HGLOBAL(unsafe { GetClipboardData(fmt) }.ok()?.0);
        let p = unsafe { GlobalLock(hglobal) };
        if p.is_null() { return None; }
        let val = (unsafe { GlobalSize(hglobal) } >= 4).then(|| unsafe { ptr::read_unaligned(p.cast()) });
        let _ = unsafe { GlobalUnlock(hglobal) };
        val
    }

    fn read_payload() -> Option<(u8, Zeroizing<Vec<u8>>)> {
        unsafe { OpenClipboard(None) }.ok()?;
        struct Guard;
        impl Drop for Guard { fn drop(&mut self) { let _ = unsafe { CloseClipboard() }; } }
        let _guard = Guard;
        let (f_ex, f_ig, f_hi) = (reg_fmt(EXCLUDE_MONITOR_FORMAT), reg_fmt(CLIPBOARD_VIEWER_IGNORE_FORMAT), reg_fmt(CAN_INCLUDE_HISTORY_FORMAT));
        let snap = ExclusionSnapshot {
            exclude_monitor: f_ex != 0 && unsafe { IsClipboardFormatAvailable(f_ex) }.is_ok(),
            viewer_ignore: f_ig != 0 && unsafe { IsClipboardFormatAvailable(f_ig) }.is_ok(),
            can_include_history: read_dword(f_hi),
        };
        if should_exclude(&snap) { return None; }
        let cf = u32::from(CF_UNICODETEXT.0);
        if unsafe { IsClipboardFormatAvailable(cf) }.is_err() { return None; }
        let hglobal = HGLOBAL(unsafe { GetClipboardData(cf) }.ok()?.0);
        let p = unsafe { GlobalLock(hglobal) };
        if p.is_null() { return None; }
        let slice = unsafe { std::slice::from_raw_parts(p.cast::<u16>(), GlobalSize(hglobal) / 2) };
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let utf8 = Zeroizing::new(String::from_utf16_lossy(&slice[..end]).into_bytes());
        let _ = unsafe { GlobalUnlock(hglobal) };
        (!utf8.is_empty() && utf8.len() <= MAX_CLIP_BYTES).then_some((CLIP_TEXT, utf8))
    }

    pub fn write_clipboard(kind: u8, bytes: Zeroizing<Vec<u8>>) -> Option<u32> {
        let (fmt, raw): (u32, Zeroizing<Vec<u8>>) = match kind {
            CLIP_TEXT => {
                let wide: Zeroizing<Vec<u16>> = Zeroizing::new(
                    std::str::from_utf8(&bytes).ok()?.encode_utf16().chain(std::iter::once(0)).collect(),
                );
                let mut out = Zeroizing::new(Vec::with_capacity(wide.len() * 2));
                for u in wide.iter() { out.extend_from_slice(&u.to_ne_bytes()); }
                (u32::from(CF_UNICODETEXT.0), out)
            }
            CLIP_PNG => (reg_fmt("PNG"), bytes),
            _ => return None,
        };
        if fmt == 0 || unsafe { OpenClipboard(None) }.is_err() { return None; }
        let seq = (|| {
            unsafe { EmptyClipboard() }.ok()?;
            let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE, raw.len()) }.ok()?;
            let p = unsafe { GlobalLock(hglobal) };
            if p.is_null() { let _ = unsafe { GlobalFree(Some(hglobal)) }; return None; }
            unsafe { ptr::copy_nonoverlapping(raw.as_ptr(), p.cast::<u8>(), raw.len()) };
            let _ = unsafe { GlobalUnlock(hglobal) };
            if unsafe { SetClipboardData(fmt, Some(HANDLE(hglobal.0))) }.is_err() {
                let _ = unsafe { GlobalFree(Some(hglobal)) };
                return None;
            }
            Some(unsafe { GetClipboardSequenceNumber() })
        })();
        let _ = unsafe { CloseClipboard() };
        seq
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_CLOSE => {
                let _ = unsafe { RemoveClipboardFormatListener(hwnd) };
                let _ = unsafe { DestroyWindow(hwnd) };
                LRESULT(0)
            }
            WM_DESTROY => { unsafe { PostQuitMessage(0) }; LRESULT(0) }
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    pub fn stop_watcher_hwnd(raw: isize) {
        let _ = unsafe { PostMessageW(Some(HWND(raw as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }

    pub fn run_watcher(
        enabled: Arc<AtomicBool>, last_seq: Arc<AtomicU32>,
        tx: mpsc::UnboundedSender<(u8, Zeroizing<Vec<u8>>)>,
        hwnd_tx: std::sync::mpsc::SyncSender<isize>,
    ) {
        let cls = w!("LintelClipboardWatcher");
        let wc = WNDCLASSW { lpfnWndProc: Some(wnd_proc), lpszClassName: cls, ..Default::default() };
        unsafe { RegisterClassW(&wc) };
        let Ok(hwnd) = (unsafe {
            CreateWindowExW(Default::default(), cls, PCWSTR::null(), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None)
        }) else { let _ = hwnd_tx.send(0); return; };
        if unsafe { AddClipboardFormatListener(hwnd) }.is_err() {
            let _ = unsafe { DestroyWindow(hwnd) };
            let _ = hwnd_tx.send(0);
            return;
        }
        let _ = hwnd_tx.send(hwnd.0 as isize);
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            if msg.message == WM_CLIPBOARDUPDATE && enabled.load(Ordering::SeqCst)
                && unsafe { GetClipboardSequenceNumber() } != last_seq.load(Ordering::SeqCst)
                && let Some(item) = read_payload()
            { let _ = tx.send(item); }
            let _ = unsafe { TranslateMessage(&msg) };
            unsafe { DispatchMessageW(&msg) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusion_filters_password_manager_formats() {
        assert!(!should_exclude(&ExclusionSnapshot::default()));
        assert!(!should_exclude(&ExclusionSnapshot { can_include_history: Some(1), ..Default::default() }));
        assert!(should_exclude(&ExclusionSnapshot { exclude_monitor: true, ..Default::default() }));
        assert!(should_exclude(&ExclusionSnapshot { viewer_ignore: true, ..Default::default() }));
        assert!(should_exclude(&ExclusionSnapshot { can_include_history: Some(0), ..Default::default() }));
    }
}
