//! Pure-Rust Sans-IO WebRTC (`str0m` + `rust-crypto`) transport adapter for `lintel-core`.
//!
//! Strictly opt-in: nothing here dials or opens sockets unless the user explicitly invokes
//! Web Peer pairing. Satisfies `lintel_core::transport::Transport` (`AsyncRead + AsyncWrite`).

pub mod driver;
pub mod error;
mod inbound;
pub mod signal;
pub mod stream;
mod stun;

pub use driver::WebRtcPeer;
pub use error::WebRtcError;
pub use signal::{CHANNEL_LABEL, DEFAULT_SIGNAL_ORIGIN, SCTP_CHUNK_LEN, room_ws_url, validate_room_code, web_room_link};
pub use stream::WebRtcStream;
pub use stun::STUN_SERVER;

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
        assert_eq!(web_room_link("123456").unwrap(), "https://ta13.online/Lintel/#r=123456");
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

    async fn pair(a: &[SocketAddr], b: &[SocketAddr]) -> (WebRtcStream, WebRtcStream) {
        let (mut a, mut b) = (WebRtcPeer::bind_all(a).await.unwrap(), WebRtcPeer::bind_all(b).await.unwrap());
        let (offer, pending) = a.create_offer().unwrap();
        let answer = b.accept_offer(offer).unwrap();
        a.accept_answer(pending, answer).unwrap();
        let ((a, a_up), (b, b_up)) = (a.spawn(), b.spawn());
        a_up.await.unwrap().unwrap();
        b_up.await.unwrap().unwrap();
        (a, b)
    }

    /// Everything written before the end arrives, and the end itself is known at once.
    #[tokio::test]
    async fn dropping_one_end_delivers_what_was_written_and_says_goodbye() {
        let lo: SocketAddr = "127.0.0.1:0".parse().unwrap();
        // The second address of each is one that no adapter has.
        let (mut a, mut b) = pair(&[lo, lo], &[lo, "192.0.2.7:0".parse().unwrap()]).await;
        let sent: Vec<u8> = (0..300_000).map(|i| (i % 251) as u8).collect();
        a.write_all(&sent).await.unwrap();
        a.flush().await.unwrap();
        drop(a);
        let started = std::time::Instant::now();
        let mut got = Vec::new();
        b.read_to_end(&mut got).await.unwrap();
        assert!(got == sent, "{} of {}", got.len(), sent.len());
        assert!(started.elapsed() < std::time::Duration::from_secs(3), "{:?}", started.elapsed());
    }

    /// A core that reads nothing for a while must not stop the connection's own work.
    #[tokio::test]
    async fn a_reader_that_rests_loses_nothing() {
        let lo: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let (mut a, mut b) = pair(&[lo], &[lo]).await;
        let sent: Vec<u8> = (0..2_000_000u32).map(|i| (i % 253) as u8).collect();
        let whole = sent.clone();
        let writer = tokio::spawn(async move { a.write_all(&whole).await.unwrap(); a });
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        b.write_all(b"still here").await.unwrap();
        let mut got = vec![0u8; sent.len()];
        b.read_exact(&mut got).await.unwrap();
        assert!(got == sent);
        let mut a = writer.await.unwrap();
        let mut word = [0u8; 10];
        a.read_exact(&mut word).await.unwrap();
        assert_eq!(&word, b"still here");
    }
}
