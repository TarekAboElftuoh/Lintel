//! The Win32 side: a message-only window that hears about copies, and one write.

use std::ptr;
use std::time::Duration;

use super::*;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    HWND_MESSAGE, KillTimer, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage,
    WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WM_TIMER, WNDCLASSW,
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

/// 40 million pixels of four bytes.
const MAX_DIB: usize = 160 * 1024 * 1024;

struct Guard;
impl Drop for Guard { fn drop(&mut self) { let _ = unsafe { CloseClipboard() }; } }

/// The app that copied may still hold the clipboard for a moment, and so may the
/// history, a remote desktop or another sync: up to a second, never on the UI thread.
fn open() -> Option<Guard> {
    for _ in 0..100 {
        if unsafe { OpenClipboard(None) }.is_ok() { return Some(Guard); }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

fn decode_utf16_zeroizing(units: &[u16]) -> Option<Zeroizing<Vec<u8>>> {
    let cap = units.len().saturating_mul(3).min(MAX_CLIP_BYTES + 4);
    let mut out = Zeroizing::new(Vec::with_capacity(cap));
    let mut buf = [0u8; 4];
    for res in char::decode_utf16(units.iter().copied()) {
        let s = res.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut buf);
        if out.len() + s.len() > MAX_CLIP_BYTES { return None; }
        out.extend_from_slice(s.as_bytes());
    }
    Some(out)
}

/// What was copied. Kind 0 and no bytes stand for something that never leaves:
/// it still takes the place of older text that waits for the phone.
pub fn read_payload() -> Option<(u8, Zeroizing<Vec<u8>>)> {
    let _guard = open()?;
    Some(read_open().unwrap_or_default())
}

fn read_open() -> Option<(u8, Zeroizing<Vec<u8>>)> {
    let (f_ex, f_ig, f_hi) = (reg_fmt(EXCLUDE_MONITOR_FORMAT), reg_fmt(CLIPBOARD_VIEWER_IGNORE_FORMAT), reg_fmt(CAN_INCLUDE_HISTORY_FORMAT));
    let snap = ExclusionSnapshot {
        exclude_monitor: f_ex != 0 && unsafe { IsClipboardFormatAvailable(f_ex) }.is_ok(),
        viewer_ignore: f_ig != 0 && unsafe { IsClipboardFormatAvailable(f_ig) }.is_ok(),
        can_include_history: read_dword(f_hi),
    };
    if should_exclude(&snap) { return None; }
    let cf = u32::from(CF_UNICODETEXT.0);
    if unsafe { IsClipboardFormatAvailable(cf) }.is_ok() {
        let hglobal = HGLOBAL(unsafe { GetClipboardData(cf) }.ok()?.0);
        let p = unsafe { GlobalLock(hglobal) };
        if p.is_null() { return None; }
        // Far too long already in UTF-16: do not even copy it.
        if unsafe { GlobalSize(hglobal) } > (MAX_CLIP_BYTES + 1) * 2 {
            let _ = unsafe { GlobalUnlock(hglobal) };
            return None;
        }
        let slice = unsafe { std::slice::from_raw_parts(p.cast::<u16>(), GlobalSize(hglobal) / 2) };
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let utf8 = decode_utf16_zeroizing(&slice[..end]);
        let _ = unsafe { GlobalUnlock(hglobal) };
        let utf8 = utf8?;
        return may_sync(CLIP_TEXT, &utf8).then_some((CLIP_TEXT, utf8));
    }
    read_picture_open()
}

/// Lends `read` what the open clipboard holds as `fmt`.
fn with_data<T>(fmt: u32, max: usize, read: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
    if fmt == 0 || unsafe { IsClipboardFormatAvailable(fmt) }.is_err() { return None; }
    let hglobal = HGLOBAL(unsafe { GetClipboardData(fmt) }.ok()?.0);
    let len = unsafe { GlobalSize(hglobal) };
    if len == 0 || len > max { return None; }
    let p = unsafe { GlobalLock(hglobal) };
    if p.is_null() { return None; }
    let out = read(unsafe { std::slice::from_raw_parts(p.cast::<u8>(), len) });
    let _ = unsafe { GlobalUnlock(hglobal) };
    out
}

/// Reads an image from the already-open clipboard: raw `PNG` first. Whenever that
/// one is missing, unreadable or too large, Windows' own bitmap stands in for it.
fn read_picture_open() -> Option<(u8, Zeroizing<Vec<u8>>)> {
    with_data(reg_fmt("PNG"), lintel_core::clip::MAX_PICTURE, |raw| Some(Zeroizing::new(raw.to_vec())))
        .filter(|png| may_sync(CLIP_PNG, png))
        .or_else(|| with_data(u32::from(CF_DIB.0), MAX_DIB, clip_picture::from_dib))
        .filter(|png| may_sync(CLIP_PNG, png))
        .map(|png| (CLIP_PNG, png))
}

/// Hands a copy of `raw` to the open clipboard.
fn put(fmt: u32, raw: &[u8]) -> bool {
    if fmt == 0 { return false; }
    let Ok(hglobal) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, raw.len()) }) else { return false };
    let p = unsafe { GlobalLock(hglobal) };
    if !p.is_null() {
        unsafe { ptr::copy_nonoverlapping(raw.as_ptr(), p.cast::<u8>(), raw.len()) };
        let _ = unsafe { GlobalUnlock(hglobal) };
        // The clipboard owns the memory once this succeeds.
        if unsafe { SetClipboardData(fmt, Some(HANDLE(hglobal.0))) }.is_ok() { return true; }
    }
    let _ = unsafe { GlobalFree(Some(hglobal)) };
    false
}

/// Kept out of Windows' clipboard history and cloud clipboard: the text came
/// over an offline link and must not leave through either.
pub fn write_text(utf8: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(utf8) else { return false };
    let mut raw = Zeroizing::new(Vec::with_capacity((text.len() + 1) * 2));
    for unit in text.encode_utf16().chain(std::iter::once(0)) { raw.extend_from_slice(&unit.to_ne_bytes()); }
    let Some(_guard) = open() else { return false };
    if unsafe { EmptyClipboard() }.is_err() { return false; }
    for name in [CAN_INCLUDE_HISTORY_FORMAT, CAN_UPLOAD_CLOUD_FORMAT] { put(reg_fmt(name), &0u32.to_ne_bytes()); }
    put(u32::from(CF_UNICODETEXT.0), &raw)
}

/// As a bitmap for every program, and as the PNG itself for those that know it.
/// Kept out of the history like text.
pub fn write_picture(png: &[u8], dib: &[u8]) -> bool {
    let Some(_guard) = open() else { return false };
    if unsafe { EmptyClipboard() }.is_err() { return false; }
    for name in [CAN_INCLUDE_HISTORY_FORMAT, CAN_UPLOAD_CLOUD_FORMAT] { put(reg_fmt(name), &0u32.to_ne_bytes()); }
    // The first format is the one that programs prefer.
    put(reg_fmt("PNG"), png);
    put(u32::from(CF_DIB.0), dib)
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

const QUIET_TIMER: usize = 1;
const QUIET_MS: u32 = 150;

pub fn run_watcher(
    enabled: Arc<AtomicBool>,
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
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        // Opening the clipboard at once makes the copying app's own next step fail.
        // Every update starts the wait again, so only the last one is read.
        if msg.message == WM_CLIPBOARDUPDATE {
            unsafe { SetTimer(Some(hwnd), QUIET_TIMER, QUIET_MS, None) };
        } else if msg.message == WM_TIMER && msg.wParam.0 == QUIET_TIMER {
            let _ = unsafe { KillTimer(Some(hwnd), QUIET_TIMER) };
            if enabled.load(Ordering::SeqCst) && let Some(item) = read_payload() { let _ = tx.send(item); }
        }
        let _ = unsafe { TranslateMessage(&msg) };
        unsafe { DispatchMessageW(&msg) };
    }
}
