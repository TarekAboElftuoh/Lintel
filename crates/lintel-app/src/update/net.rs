//! Updates from the internet, through the system's WinHTTP. Beside this file only
//! `runtime/room_ws.rs` can reach it, after a press on Browser. It runs only when the user presses "Check now" or
//! "Download": nothing starts it by a timer, at launch or for a peer.
//!
//! HTTPS only, a fixed list of hosts that is checked on every redirect, no
//! cookies, no credentials, no identifier. The answer is trusted for nothing:
//! the manifest signature decides.

const RELEASES: &str = "https://github.com/TarekAboElftuoh/Lintel/releases";
/// GitHub itself and the two places it keeps release files.
const HOSTS: [&str; 3] = ["github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com"];
const MAX_HOPS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetFault {
    /// No connection, or an answer that makes no sense.
    Offline,
    /// There is no such file: nothing was published yet.
    Missing,
    /// The receiver of the bytes said stop.
    Stopped,
}

pub fn latest(name: &str) -> String {
    format!("{RELEASES}/latest/download/{name}")
}

/// From the release whose manifest was checked, not from what is latest now.
pub fn asset(version: &str, name: &str) -> String {
    format!("{RELEASES}/download/v{version}/{name}")
}

/// Host and path of an address that may be asked.
fn allowed(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let printable = path.bytes().all(|b| b.is_ascii_graphic());
    (printable && HOSTS.contains(&host)).then_some((host, path))
}

/// At most `most` bytes, as one piece.
pub fn small(url: &str, most: usize) -> Result<Vec<u8>, NetFault> {
    let mut out = Vec::new();
    get(url, &mut |part| {
        out.extend_from_slice(part);
        out.len() <= most
    })?;
    Ok(out)
}

/// Hands the body to `sink` piece by piece until it returns false.
pub fn get(url: &str, sink: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), NetFault> {
    let mut url = url.to_string();
    for _ in 0..MAX_HOPS {
        let (host, path) = allowed(&url).ok_or(NetFault::Offline)?;
        match win::request(host, path, sink)? {
            Some(next) => url = next,
            None => return Ok(()),
        }
    }
    Err(NetFault::Offline)
}

#[cfg(windows)]
pub(crate) mod win {
    use std::ffi::c_void;

    use windows::Win32::Networking::WinHttp::*;
    use windows::core::{PCWSTR, w};

    use super::NetFault;

    const TIMEOUT_MS: i32 = 10_000;

    pub(crate) struct Handle(pub(crate) *mut c_void);

    impl Handle {
        pub(crate) fn new(raw: *mut c_void) -> Result<Self, NetFault> {
            if raw.is_null() { Err(NetFault::Offline) } else { Ok(Self(raw)) }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a live handle from WinHTTP, closed once.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    pub(crate) fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// One GET. `Some` is where the server points to instead.
    pub fn request(host: &str, path: &str, sink: &mut dyn FnMut(&[u8]) -> bool) -> Result<Option<String>, NetFault> {
        let offline = |_| NetFault::Offline;
        let (host, path) = (wide(host), wide(path));
        // SAFETY: every string ends in NUL and every buffer outlives its call;
        // the handles are closed in reverse order by `Handle`.
        unsafe {
            let agent = w!("Lintel");
            let session = Handle::new(WinHttpOpen(agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
            WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS).map_err(offline)?;
            let server = Handle::new(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), 443, 0))?;
            let flags = WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE;
            let request = Handle::new(WinHttpOpenRequest(
                server.0, w!("GET"), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags,
            ))?;
            let off = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION;
            WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off.to_ne_bytes())).map_err(offline)?;
            WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(offline)?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(offline)?;
            match status(&request)? {
                200 => {}
                301 | 302 | 303 | 307 | 308 => return location(&request).map(Some),
                404 => return Err(NetFault::Missing),
                _ => return Err(NetFault::Offline),
            }
            let mut buffer = vec![0u8; 1 << 16];
            loop {
                let mut count = 0;
                WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut count).map_err(offline)?;
                match buffer.get(..count as usize) {
                    Some([]) | None => return Ok(None),
                    Some(part) => if !sink(part) { return Err(NetFault::Stopped) },
                }
            }
        }
    }

    pub(crate) fn status(request: &Handle) -> Result<u32, NetFault> {
        let (mut code, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        // SAFETY: with the number flag the answer is one u32, as `size` says.
        unsafe { WinHttpQueryHeaders(request.0, what, PCWSTR::null(), Some((&raw mut code).cast()), &mut size, std::ptr::null_mut()) }
            .map_err(|_| NetFault::Offline)?;
        Ok(code)
    }

    fn location(request: &Handle) -> Result<String, NetFault> {
        let mut text = vec![0u16; 8192];
        let mut size = (text.len() * 2) as u32;
        // SAFETY: `size` is the buffer's length in bytes; a longer address fails.
        unsafe { WinHttpQueryHeaders(request.0, WINHTTP_QUERY_LOCATION, PCWSTR::null(), Some(text.as_mut_ptr().cast()), &mut size, std::ptr::null_mut()) }
            .map_err(|_| NetFault::Offline)?;
        let text = text.get(..size as usize / 2).ok_or(NetFault::Offline)?;
        String::from_utf16(text).map_err(|_| NetFault::Offline)
    }
}

#[cfg(not(windows))]
mod win {
    pub fn request(_: &str, _: &str, _: &mut dyn FnMut(&[u8]) -> bool) -> Result<Option<String>, super::NetFault> {
        Err(super::NetFault::Offline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_on_the_listed_hosts_is_asked() {
        assert!(allowed(&latest("manifest.json")).is_some());
        assert!(allowed(&asset("2.0.0", "Lintel-v2.0.0-windows-x64.exe")).is_some());
        assert!(allowed("https://release-assets.githubusercontent.com/a?sp=r&sig=x%2B").is_some());
        for bad in [
            "http://github.com/a", "https://github.com", "https://github.com.evil.example/a", "https://evil.example/a",
            "https://github.com@evil.example/a", "https://github.com:444/a", "https://GITHUB.com/a", "//github.com/a",
            "/relative", "https://github.com/a b", "https://github.com/a\r\nX: y", "https://gist.github.com/a", "",
        ] {
            assert_eq!(allowed(bad), None, "{bad}");
        }
    }

    #[test]
    #[ignore = "asks GitHub; run it by hand"]
    fn a_published_file_arrives_over_the_listed_hosts() {
        let sums = small(&latest("SHA256SUMS.txt"), 4096).unwrap();
        assert!(String::from_utf8(sums).unwrap().contains("Lintel-"));
        assert_eq!(small(&latest("SHA256SUMS.txt"), 10), Err(NetFault::Stopped));
        assert_eq!(small(&latest("no-such-file"), 10), Err(NetFault::Missing));
    }

    /// The promise behind "offline": updates and the Browser button, and nothing beside them.
    #[test]
    fn no_other_file_can_reach_the_internet() {
        fn walk(dir: &std::path::Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() { walk(&path, found); continue }
                if path.extension().is_none_or(|e| e != "rs") { continue }
                let text = std::fs::read_to_string(&path).unwrap();
                if ["WinHttp", "WinInet", "URLDownloadToFile", "https://github"].iter().any(|word| text.contains(word)) {
                    found.push(path.file_name().unwrap().to_string_lossy().into_owned());
                }
            }
        }
        let mut found = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".."), &mut found);
        found.sort();
        assert_eq!(found, ["net.rs", "room_ws.rs"]);
    }
}
