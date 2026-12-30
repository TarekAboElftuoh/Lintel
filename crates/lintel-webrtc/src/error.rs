//! Errors for the Sans-IO `str0m` WebRTC transport bridge.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum WebRtcError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("WebRTC state machine error: {0}")]
    Rtc(#[from] str0m::RtcError),
    #[error("ICE candidate error: {0}")]
    Ice(String),
    #[error("invalid 6-digit room code")]
    InvalidRoomCode,
    #[error("DataChannel closed before open")]
    Closed,
}
