//! Opt-in Web Peer (`https://ta13.online/Lintel`) bridge over `lintel-webrtc` (`str0m`).
//!
//! Never started automatically or in background mode: native Lintel stays 100% offline
//! unless the user explicitly initiates a Web Peer room.

use std::net::{IpAddr, SocketAddr};

use lintel_core::transport::Transport;
use lintel_proto::TransportChannel;
use lintel_webrtc::{
    DEFAULT_SIGNAL_ORIGIN, WebRtcError, WebRtcPeer, room_ws_url, validate_room_code, web_room_link,
};
use tokio::sync::oneshot;

/// Prepared opt-in Web Peer session ready for SDP signaling and `lintel-core` Noise handshake.
pub struct WebPeerSession {
    pub room_code: String,
    pub share_url: String,
    pub signal_url: String,
    pub peer: WebRtcPeer,
}

impl WebPeerSession {
    /// Binds a local LAN/loopback UDP socket and prepares a 6-digit `ta13.online/Lintel` room.
    pub async fn prepare(local_ip: IpAddr, room_code: &str, peer_id: &str) -> Result<Self, WebRtcError> {
        let clean = validate_room_code(room_code)?.to_owned();
        let share_url = web_room_link(&clean)?;
        let signal_url = room_ws_url(DEFAULT_SIGNAL_ORIGIN, &clean, peer_id)?;
        let peer = WebRtcPeer::bind(SocketAddr::new(local_ip, 0)).await?;
        Ok(Self {
            room_code: clean,
            share_url,
            signal_url,
            peer,
        })
    }

    /// Spawns the `str0m` UDP driver and yields a `lintel_core::transport::Transport`
    /// paired with `TransportChannel::WebRtc`.
    pub fn into_transport(
        self,
    ) -> (
        TransportChannel,
        Box<dyn Transport>,
        oneshot::Receiver<Result<(), WebRtcError>>,
    ) {
        let (stream, ready) = self.peer.spawn();
        (TransportChannel::WebRtc, Box::new(stream), ready)
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    #[tokio::test]
    async fn web_peer_session_prepares_ta13_room_and_transfers_boxed_transport() {
        let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let mut a = WebPeerSession::prepare(lo, "654321", "pc-a").await.unwrap();
        let mut b = WebPeerSession::prepare(lo, "654321", "web-b").await.unwrap();

        assert_eq!(a.share_url, "https://ta13.online/Lintel#r=654321");
        assert!(a.signal_url.starts_with("wss://signal.ta13.online/ws/room/654321"));

        let (offer, pending) = a.peer.create_offer().unwrap();
        let answer = b.peer.accept_offer(offer).unwrap();
        a.peer.accept_answer(pending, answer).unwrap();

        let (kind_a, mut io_a, ready_a) = a.into_transport();
        let (kind_b, mut io_b, ready_b) = b.into_transport();
        assert_eq!(kind_a, TransportChannel::WebRtc);
        assert_eq!(kind_b, TransportChannel::WebRtc);

        ready_a.await.unwrap().unwrap();
        ready_b.await.unwrap().unwrap();

        let msg = b"Lintel-v2-WebRtc-BoxedTransport";
        io_a.write_all(msg).await.unwrap();
        io_a.flush().await.unwrap();
        let mut buf = vec![0u8; msg.len()];
        io_b.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, msg);
    }
}
