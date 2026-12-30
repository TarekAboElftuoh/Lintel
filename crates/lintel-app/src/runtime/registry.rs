//! The few registry calls Lintel needs, all below the current user's key.

use std::io;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
};
use windows::core::PCWSTR;

fn wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn checked(status: WIN32_ERROR) -> io::Result<()> {
    if status.is_ok() || status == ERROR_FILE_NOT_FOUND { Ok(()) }
    else { Err(io::Error::from_raw_os_error(status.0 as i32)) }
}

/// `None` where there is no such text, and where it is absurdly long.
pub(crate) fn get_sz(subkey: &str, name: Option<&str>) -> Option<String> {
    let (key, name) = (wide_nul(subkey), name.map(wide_nul));
    let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    let mut text = [0u16; 2048];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: both strings end in a zero; `bytes` is the size of `text`.
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut bytes))
    };
    if status.is_err() { return None; }
    let end = text.iter().position(|&u| u == 0)?;
    String::from_utf16(&text[..end]).ok()
}

pub(crate) fn set_sz(subkey: &str, name: Option<&str>, value: &str) -> io::Result<()> {
    let sub_w = wide_nul(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: all pointers are to values that outlive the call.
    let st = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), None, PCWSTR::null(),
            REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut hkey, None,
        )
    };
    if st.is_err() { return Err(io::Error::from_raw_os_error(st.0 as i32)); }
    let name_w = name.map(wide_nul);
    let name_ptr = name_w.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr()));
    let bytes: Vec<u8> = wide_nul(value).into_iter().flat_map(u16::to_ne_bytes).collect();
    // SAFETY: as above; the key was opened here and is closed once.
    let res = unsafe { RegSetValueExW(hkey, name_ptr, None, REG_SZ, Some(&bytes)) };
    let _ = unsafe { RegCloseKey(hkey) };
    if res.is_err() { Err(io::Error::from_raw_os_error(res.0 as i32)) } else { Ok(()) }
}

pub(crate) fn delete_value(subkey: &str, name: &str) -> io::Result<()> {
    let (key, name) = (wide_nul(subkey), wide_nul(name));
    // SAFETY: both strings end in a zero.
    checked(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr())) })
}

pub(crate) fn delete_tree(subkey: &str) -> io::Result<()> {
    let sub_w = wide_nul(subkey);
    // SAFETY: the string ends in a zero.
    checked(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr())) })
}
