//! Opt-in signaling contract for `https://ta13.online/Lintel` (never called in offline mode).

use crate::error::WebRtcError;

/// Default public signaling origin for opt-in Web Peer pairing.
pub const DEFAULT_SIGNAL_ORIGIN: &str = "wss://signal.ta13.online";
/// WebRTC DataChannel label shared 1:1 with `web/src/rtc/peer.ts`.
pub const CHANNEL_LABEL: &str = "lintel-v2";
/// SCTP chunk ceiling matching `web/src/rtc/peer.ts` (`16 KiB`) for cross-browser safety.
pub const SCTP_CHUNK_LEN: usize = 16 * 1024;

/// Validates a 6-digit room code (`000000`..=`999999`).
pub fn validate_room_code(code: &str) -> Result<&str, WebRtcError> {
    if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) {
        Ok(code)
    } else {
        Err(WebRtcError::InvalidRoomCode)
    }
}

/// Builds the opt-in room signaling WebSocket URL for a 6-digit pairing code.
pub fn room_ws_url(origin: &str, code: &str, peer_id: &str) -> Result<String, WebRtcError> {
    let clean = validate_room_code(code)?;
    let base = origin.trim_end_matches('/');
    Ok(format!("{base}/ws/room/{clean}?id={peer_id}&kind=laptop"))
}

/// Builds the shareable web URL that opens `ta13.online/Lintel` directly into a 6-digit room.
pub fn web_room_link(code: &str) -> Result<String, WebRtcError> {
    let clean = validate_room_code(code)?;
    Ok(format!("https://ta13.online/Lintel/#r={clean}"))
}
