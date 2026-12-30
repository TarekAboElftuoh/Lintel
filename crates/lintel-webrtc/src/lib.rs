//! Pure-Rust Sans-IO WebRTC (`str0m` + `rust-crypto`) transport adapter for `lintel-core`.
//!
//! Strictly opt-in: nothing here dials or opens sockets unless the user explicitly invokes
//! Web Peer pairing. Satisfies `lintel_core::transport::Transport` (`AsyncRead + AsyncWrite`).

pub mod driver;
pub mod error;
pub mod signal;
pub mod stream;

pub use driver::WebRtcPeer;
pub use error::WebRtcError;
pub use signal::{CHANNEL_LABEL, DEFAULT_SIGNAL_ORIGIN, SCTP_CHUNK_LEN, room_ws_url, validate_room_code, web_room_link};
pub use stream::WebRtcStream;

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    use lintel_core::transport::Transport;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    fn assert_transport<T: Transport>() {}

    #[test]
    fn webrtc_stream_implements_lintel_core_transport() {
        assert_transport::<WebRtcStream>();
        assert_eq!(web_room_link("123456").unwrap(), "https://ta13.online/Lintel#r=123456");
        assert!(validate_room_code("12345").is_err());
    }

    #[tokio::test]
    async fn str0m_loopback_datachannel_streams_multi_chunk_payload() {
        let lo = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let mut offerer = WebRtcPeer::bind(lo).await.unwrap();
        let mut answerer = WebRtcPeer::bind(lo).await.unwrap();

        let (offer, pending) = offerer.create_offer().unwrap();
        let answer = answerer.accept_offer(offer).unwrap();
        offerer.accept_answer(pending, answer).unwrap();

        let (mut s_a, ready_a) = offerer.spawn();
        let (mut s_b, ready_b) = answerer.spawn();

        ready_a.await.unwrap().unwrap();
        ready_b.await.unwrap().unwrap();

        // Stream 128 KiB (8 x 16 KiB SCTP chunks) end-to-end over str0m DataChannel.
        let payload: Vec<u8> = (0..128 * 1024).map(|i| (i % 251) as u8).collect();
        let expected = payload.clone();

        let send_task = tokio::spawn(async move {
            s_a.write_all(&payload).await.unwrap();
            s_a.flush().await.unwrap();
            s_a
        });

        let mut received = vec![0u8; expected.len()];
        s_b.read_exact(&mut received).await.unwrap();
        assert_eq!(received, expected);
        let _ = send_task.await.unwrap();
    }
}
