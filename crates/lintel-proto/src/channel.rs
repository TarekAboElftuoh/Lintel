//! Transport channel identifiers and their size limits.

use crate::error::WireError;
use crate::frame::HEADER_LEN;

/// Explicit per-record nonce length (`u64` big-endian).
pub const RECORD_NONCE_LEN: usize = 8;
/// AEAD authentication tag length (Poly1305 / GCM).
pub const AEAD_TAG_LEN: usize = 16;
/// Maximum wire record length (`u16` ceiling).
pub const MAX_RECORD_LEN: usize = u16::MAX as usize;
/// Largest plaintext in one record (65,535 minus 8-byte nonce and 16-byte AEAD tag).
pub const MAX_PLAINTEXT: usize = MAX_RECORD_LEN - RECORD_NONCE_LEN - AEAD_TAG_LEN;
/// Smaller record size on RFCOMM, so a slow link stays responsive.
pub const MAX_PLAINTEXT_RFCOMM: usize = 8_192;

/// The link a session channel runs over. The `u8` values are wire contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TransportChannel {
    WifiLan = 1,
    /// USB tethering (primary) or an ADB forward (optional).
    Usb = 2,
    WifiDirect = 3,
    BluetoothRfcomm = 4,
    /// WebRTC DataChannel (`lintel-v2`) for browser/native interop.
    WebRtc = 5,
}

impl TransportChannel {
    pub const ALL: [Self; 5] = [
        Self::WifiLan,
        Self::Usb,
        Self::WifiDirect,
        Self::BluetoothRfcomm,
        Self::WebRtc,
    ];

    pub const fn id(self) -> u8 {
        self as u8
    }

    /// Largest record plaintext on this channel.
    pub const fn max_plaintext(self) -> usize {
        match self {
            Self::BluetoothRfcomm => MAX_PLAINTEXT_RFCOMM,
            _ => MAX_PLAINTEXT,
        }
    }

    /// Largest frame body: a frame never spans records.
    pub const fn max_body(self) -> usize {
        self.max_plaintext() - HEADER_LEN
    }
}

impl TryFrom<u8> for TransportChannel {
    type Error = WireError;

    fn try_from(id: u8) -> Result<Self, WireError> {
        Self::ALL
            .into_iter()
            .find(|c| c.id() == id)
            .ok_or(WireError::BadChannel(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webrtc_channel_round_trips_with_full_plaintext() {
        assert_eq!(TransportChannel::WebRtc.id(), 5);
        assert_eq!(TransportChannel::try_from(5), Ok(TransportChannel::WebRtc));
        assert_eq!(TransportChannel::WebRtc.max_plaintext(), MAX_PLAINTEXT);
        assert_eq!(TransportChannel::WebRtc.max_body(), MAX_PLAINTEXT - HEADER_LEN);
        assert_eq!(TransportChannel::try_from(6), Err(WireError::BadChannel(6)));
    }
}
