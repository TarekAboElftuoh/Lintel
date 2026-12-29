//! Row D: `CF_HDROP` and `CF_UNICODETEXT` extraction, path validation, and
//! worker-thread folder walking (blueprint 2.3).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    Files(Vec<PathBuf>),
    Text(String),
}

impl Payload {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Files(paths) => paths.is_empty(),
            Self::Text(text) => text.trim().is_empty(),
        }
    }
}

/// Validates and deduplicates dropped or picked paths, rejecting empty or
/// whitespace-only entries. Returns `None` if nothing valid remains.
pub fn collect_paths(raw: impl IntoIterator<Item = PathBuf>) -> Option<Vec<PathBuf>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in raw {
        let s = path.as_os_str().to_string_lossy();
        if s.trim().is_empty() || s.contains('\0') {
            continue;
        }
        if seen.insert(path.clone()) {
            out.push(path);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Strips trailing NULs and rejects empty or whitespace-only text drops.
pub fn clean_text(raw: String) -> Option<String> {
    let cleaned = raw.trim_end_matches('\0').to_string();
    (!cleaned.trim().is_empty()).then_some(cleaned)
}

/// Expands directories into their contained regular files (skipping symlinks to
/// avoid cycles). Non-directory or empty-directory entries are kept as-is.
pub fn expand_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for path in paths {
        if !path.is_dir() {
            out.push(path);
            continue;
        }
        let before = out.len();
        walk_dir(&path, &mut out);
        if out.len() == before {
            out.push(path);
        }
    }
    out
}

fn walk_dir(root: &Path, out: &mut Vec<PathBuf>) {
    const MAX_FILES: usize = 50_000;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
        children.sort();
        for child in children {
            if out.len() >= MAX_FILES {
                return;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(child);
            } else {
                out.push(child);
            }
        }
    }
}

/// Bytes of every regular file under `root`, links left out.
pub fn tree_size(root: &Path) -> u64 {
    let (mut total, mut stack) = (0u64, vec![root.to_path_buf()]);
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            // Taken from the listing itself, so no file is opened.
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

#[cfg(windows)]
pub mod win {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::{
        CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, ReleaseStgMedium,
    };
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    use windows::core::Ref;

    use super::{Payload, clean_text, collect_paths};

    fn hglobal_fmt(cf: u16) -> FORMATETC {
        FORMATETC {
            cfFormat: cf,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        }
    }

    /// Blueprint 2.3: accept only `CF_HDROP` or `CF_UNICODETEXT`, and only when
    /// the drag source allows `DROPEFFECT_COPY`.
    pub fn accepts(data: Ref<'_, IDataObject>, allowed: DROPEFFECT) -> bool {
        if (allowed & DROPEFFECT_COPY).0 == 0 {
            return false;
        }
        let Some(obj) = data.as_ref() else {
            return false;
        };
        let hdrop = hglobal_fmt(CF_HDROP.0);
        let text = hglobal_fmt(CF_UNICODETEXT.0);
        // SAFETY: `obj` is a valid COM `IDataObject` reference provided by OLE
        // during `DragEnter`; `FORMATETC` structs have valid stack addresses.
        unsafe { obj.QueryGetData(&hdrop).is_ok() || obj.QueryGetData(&text).is_ok() }
    }

    /// Copies paths or Unicode text out of `IDataObject` immediately so `Drop`
    /// never blocks the drag source.
    pub fn extract(data: Ref<'_, IDataObject>) -> Option<Payload> {
        let obj = data.as_ref()?;
        if let Some(files) = extract_hdrop(obj) {
            return Some(Payload::Files(files));
        }
        extract_text(obj).map(Payload::Text)
    }

    fn extract_hdrop(obj: &IDataObject) -> Option<Vec<PathBuf>> {
        let fmt = hglobal_fmt(CF_HDROP.0);
        // SAFETY: `obj` is a valid COM `IDataObject`; on success `medium` owns
        // a `TYMED_HGLOBAL` handle that we release before returning.
        unsafe {
            let mut medium = obj.GetData(&fmt).ok()?;
            let hdrop = HDROP(medium.u.hGlobal.0);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut raw = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; (len + 1) as usize];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                buf.truncate(len as usize);
                raw.push(PathBuf::from(OsString::from_wide(&buf)));
            }
            ReleaseStgMedium(&mut medium);
            collect_paths(raw)
        }
    }

    fn extract_text(obj: &IDataObject) -> Option<String> {
        let fmt = hglobal_fmt(CF_UNICODETEXT.0);
        // SAFETY: `obj` is a valid COM `IDataObject`; `GlobalLock` / `GlobalUnlock`
        // and `ReleaseStgMedium` are paired before returning.
        unsafe {
            let mut medium = obj.GetData(&fmt).ok()?;
            let hglobal = medium.u.hGlobal;
            let bytes = GlobalSize(hglobal);
            let ptr = GlobalLock(hglobal) as *const u16;
            let text = if !ptr.is_null() && bytes >= 2 {
                let units = std::slice::from_raw_parts(ptr, bytes / 2);
                let len = units.iter().position(|&c| c == 0).unwrap_or(units.len());
                Some(String::from_utf16_lossy(&units[..len]))
            } else {
                None
            };
            let _ = GlobalUnlock(hglobal);
            ReleaseStgMedium(&mut medium);
            text.and_then(clean_text)
        }
    }
}
