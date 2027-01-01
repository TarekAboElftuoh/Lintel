//! The introduction for the Browser button: a WebSocket to the room server, through the
//! system's WinHTTP. It is opened only while the Browser sheet waits for a phone, and tells
//! the server a random id and how this PC can be reached. Never a name, never a file.

use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

const HOST: &str = "signal.ta13.online";
/// The room stays while it is used, and a silent connection is noticed.
const PING_EVERY: Duration = Duration::from_secs(20);
/// As the server's own limit, with room for its envelope.
const MAX_MESSAGE: usize = 64 * 1024;

#[derive(Debug, PartialEq)]
pub(crate) enum RoomEvent {
    /// This PC is in the room; whether somebody else was there first.
    Joined { taken: bool },
    Offer { from: String, epoch: u64, sdp: String },
    Candidate { from: String, epoch: u64, candidate: String },
    /// The connection to the server is over, or never was.
    Gone,
    /// The phone of this offer could not be reached.
    Failed { epoch: u64 },
}

/// Names that the server passes on are left out on purpose: nobody is named before both match.
fn read(text: &str) -> Option<RoomEvent> {
    let msg: Value = serde_json::from_str(text).ok()?;
    let word = |v: &Value| v.as_str().map(str::to_owned);
    let (from, epoch) = (word(&msg["from"]), msg["epoch"].as_u64().unwrap_or(0));
    match msg["type"].as_str()? {
        "room-joined" => Some(RoomEvent::Joined { taken: msg["peers"].as_array().is_some_and(|p| !p.is_empty()) }),
        "sdp" if msg["sdp"]["type"] == "offer" => Some(RoomEvent::Offer { from: from?, epoch, sdp: word(&msg["sdp"]["sdp"])? }),
        "ice" => Some(RoomEvent::Candidate { from: from?, epoch, candidate: word(&msg["candidate"]["candidate"])? }),
        _ => None,
    }
}

pub(crate) fn answer(to: &str, epoch: u64, sdp: &str) -> String {
    json!({ "type": "sdp", "to": to, "epoch": epoch, "sdp": { "type": "answer", "sdp": sdp } }).to_string()
}

/// Host, port and whether it is encrypted. A debug build can use a server on this PC.
fn server() -> (String, u16, bool) {
    #[cfg(debug_assertions)]
    if let Ok(port) = std::env::var("LINTEL_TEST_SIGNAL_PORT") {
        return ("127.0.0.1".into(), port.parse().unwrap_or(0), false);
    }
    (HOST.into(), 443, true)
}

/// Dropping it leaves the room.
pub(crate) struct RoomSocket {
    out: Sender<String>,
}

impl RoomSocket {
    /// Joins on threads of its own. Every event carries `seq`, so that those of a left room are known.
    pub fn open(code: &str, id: &str, seq: u64, events: UnboundedSender<(u64, RoomEvent)>) -> Self {
        let (out, outgoing) = channel::<String>();
        let path = format!("/ws/room/{code}?id={id}&kind=laptop");
        std::thread::spawn(move || {
            let (host, port, secure) = server();
            let Some(socket) = win::connect(&host, port, secure, &path).map(Arc::new) else {
                let _ = events.send((seq, RoomEvent::Gone));
                return;
            };
            let reader = socket.clone();
            std::thread::spawn(move || {
                while let Some(text) = reader.receive(MAX_MESSAGE) {
                    let Some(event) = read(&text) else { continue };
                    if events.send((seq, event)).is_err() { break; }
                }
                let _ = events.send((seq, RoomEvent::Gone));
            });
            loop {
                let sent = match outgoing.recv_timeout(PING_EVERY) {
                    Ok(text) => socket.send(&text),
                    Err(RecvTimeoutError::Timeout) => socket.send(r#"{"type":"ping"}"#),
                    Err(RecvTimeoutError::Disconnected) => false,
                };
                if !sent { break; }
            }
            // The server answers, and that ends the reader.
            socket.leave();
        });
        Self { out }
    }

    #[cfg(test)]
    pub fn from_sender(out: Sender<String>) -> Self { Self { out } }

    pub fn sender(&self) -> Sender<String> { self.out.clone() }
}

#[cfg(windows)]
mod win {
    use windows::Win32::Networking::WinHttp::*;
    use windows::core::{PCWSTR, w};

    use crate::update::net::win::{Handle, status, wide};

    const TIMEOUT_MS: i32 = 10_000;
    /// Three pings without an answer.
    const SILENCE_MS: i32 = 60_000;

    /// Fields close in this order: the socket before what it stands on.
    pub struct Socket { socket: Handle, _server: Handle, _session: Handle }

    // SAFETY: WinHTTP handles may be used from any thread, and a WebSocket takes one send and
    // one receive at the same time. `RoomSocket` has one thread for each.
    unsafe impl Send for Socket {}
    unsafe impl Sync for Socket {}

    pub fn connect(host: &str, port: u16, secure: bool, path: &str) -> Option<Socket> {
        let (host, path) = (wide(host), wide(path));
        // SAFETY: every string ends in NUL and outlives its call; handles are closed by `Handle`.
        unsafe {
            let session = Handle::new(WinHttpOpen(
                w!("Lintel"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0,
            )).ok()?;
            WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, SILENCE_MS).ok()?;
            let server = Handle::new(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), port, 0)).ok()?;
            let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) } | WINHTTP_FLAG_ESCAPE_DISABLE;
            let request = Handle::new(WinHttpOpenRequest(
                server.0, w!("GET"), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags,
            )).ok()?;
            let off = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION;
            WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off.to_ne_bytes())).ok()?;
            WinHttpSetOption(Some(request.0), WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, None).ok()?;
            WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
            if status(&request).ok()? != 101 { return None; }
            let socket = Handle::new(WinHttpWebSocketCompleteUpgrade(request.0, None)).ok()?;
            Some(Socket { socket, _server: server, _session: session })
        }
    }

    impl Socket {
        pub fn send(&self, text: &str) -> bool {
            // SAFETY: a live handle; the bytes outlive the call.
            unsafe { WinHttpWebSocketSend(self.socket.0, WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE, Some(text.as_bytes())) == 0 }
        }

        /// The next whole message of at most `most` bytes. `None` is the end.
        pub fn receive(&self, most: usize) -> Option<String> {
            let (mut whole, mut part) = (Vec::new(), [0u8; 4096]);
            loop {
                let (mut count, mut kind) = (0u32, WINHTTP_WEB_SOCKET_BUFFER_TYPE::default());
                // SAFETY: a live handle, and `part` is as long as it is said to be.
                let rc = unsafe {
                    WinHttpWebSocketReceive(self.socket.0, part.as_mut_ptr().cast(), part.len() as u32, &mut count, &mut kind)
                };
                if rc != 0 { return None; }
                whole.extend_from_slice(part.get(..count as usize)?);
                if whole.len() > most { return None; }
                match kind {
                    WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE => return String::from_utf8(whole).ok(),
                    WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE => {}
                    _ => return None,
                }
            }
        }

        pub fn leave(&self) {
            // SAFETY: a live handle; there is no reason text.
            unsafe { WinHttpWebSocketShutdown(self.socket.0, 1000, None, 0) };
        }
    }
}

#[cfg(not(windows))]
mod win {
    pub struct Socket;
    pub fn connect(_: &str, _: u16, _: bool, _: &str) -> Option<Socket> { None }
    impl Socket {
        pub fn send(&self, _: &str) -> bool { false }
        pub fn receive(&self, _: usize) -> Option<String> { None }
        pub fn leave(&self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_server_passes_on_is_read_without_any_name() {
        let offer = r#"{"type":"sdp","from":"ab","fromName":"Evil","fromKind":"phone","epoch":3,"sdp":{"type":"offer","sdp":"v=0"}}"#;
        assert_eq!(read(offer), Some(RoomEvent::Offer { from: "ab".into(), epoch: 3, sdp: "v=0".into() }));
        let ice = r#"{"type":"ice","from":"ab","epoch":3,"candidate":{"candidate":"candidate:1 1 udp 1 1.2.3.4 5 typ host","sdpMid":"0"}}"#;
        assert!(matches!(read(ice), Some(RoomEvent::Candidate { epoch: 3, .. })));
        assert_eq!(read(r#"{"type":"room-joined","selfId":"x","peers":[],"initiator":false}"#), Some(RoomEvent::Joined { taken: false }));
        assert_eq!(read(r#"{"type":"room-joined","peers":[{"id":"y"}]}"#), Some(RoomEvent::Joined { taken: true }));
        for other in [
            "", "[]", "null", "{}", r#"{"type":5}"#, r#"{"type":"pong"}"#, r#"{"type":"sdp","from":"a","sdp":{"type":"answer","sdp":"v=0"}}"#,
            r#"{"type":"sdp","sdp":{"type":"offer","sdp":"v=0"}}"#, r#"{"type":"ice","from":"a","candidate":null}"#,
        ] {
            assert_eq!(read(other), None, "{other}");
        }
    }

    /// `wrangler dev --port 8787`, then `LINTEL_TEST_SIGNAL_PORT=8787 cargo test -- --ignored two_join`.
    #[test]
    #[ignore = "needs the room server on this PC"]
    fn two_join_talk_and_leave() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let first = RoomSocket::open("424242", "pc-one", 1, tx.clone());
        assert_eq!(rx.blocking_recv(), Some((1, RoomEvent::Joined { taken: false })));
        let second = RoomSocket::open("424242", "pc-two", 2, tx);
        assert_eq!(rx.blocking_recv(), Some((2, RoomEvent::Joined { taken: true })));
        let sdp = "x".repeat(9000);
        first.sender().send(json!({ "type": "sdp", "to": "pc-two", "epoch": 7, "sdp": { "type": "offer", "sdp": sdp } }).to_string()).unwrap();
        assert_eq!(rx.blocking_recv(), Some((2, RoomEvent::Offer { from: "pc-one".into(), epoch: 7, sdp })));
        drop(first);
        assert_eq!(rx.blocking_recv(), Some((1, RoomEvent::Gone)));
        drop(second);
        assert_eq!(rx.blocking_recv(), Some((2, RoomEvent::Gone)));
    }
}
