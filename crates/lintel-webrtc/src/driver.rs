//! Sans-IO `str0m::Rtc` UDP driver with 16 KiB SCTP chunking and `Channel::write()` backpressure.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc, RtcConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::UdpSocket;
use tokio::sync::oneshot;

use crate::error::WebRtcError;
use crate::signal::{CHANNEL_LABEL, SCTP_CHUNK_LEN};
use crate::stream::WebRtcStream;

/// Active `str0m` peer waiting for SDP exchange before running its UDP event loop.
pub struct WebRtcPeer {
    rtc: Rtc,
    socket: UdpSocket,
    local_addr: SocketAddr,
    channel_id: Option<ChannelId>,
}

impl WebRtcPeer {
    /// Binds a local UDP socket and registers its host ICE candidate (0 KB internet on LAN).
    pub async fn bind(bind_addr: SocketAddr) -> Result<Self, WebRtcError> {
        let socket = UdpSocket::bind(bind_addr).await?;
        let local_addr = socket.local_addr()?;
        let mut rtc = RtcConfig::new().build(Instant::now());
        let cand = Candidate::host(local_addr, "udp").map_err(|e| WebRtcError::Ice(e.to_string()))?;
        rtc.add_local_candidate(cand);
        Ok(Self {
            rtc,
            socket,
            local_addr,
            channel_id: None,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Creates the `"lintel-v2"` DataChannel and returns an SDP offer for signaling.
    pub fn create_offer(&mut self) -> Result<(str0m::change::SdpOffer, str0m::change::SdpPendingOffer), WebRtcError> {
        let mut api = self.rtc.sdp_api();
        let cid = api.add_channel(CHANNEL_LABEL.to_owned());
        self.channel_id = Some(cid);
        api.apply().ok_or(WebRtcError::Closed)
    }

    /// Accepts the remote SDP answer corresponding to `create_offer`.
    pub fn accept_answer(
        &mut self,
        pending: str0m::change::SdpPendingOffer,
        answer: str0m::change::SdpAnswer,
    ) -> Result<(), WebRtcError> {
        self.rtc.sdp_api().accept_answer(pending, answer)?;
        Ok(())
    }

    /// Accepts a remote SDP offer and returns an SDP answer for signaling.
    pub fn accept_offer(&mut self, offer: str0m::change::SdpOffer) -> Result<str0m::change::SdpAnswer, WebRtcError> {
        Ok(self.rtc.sdp_api().accept_offer(offer)?)
    }

    /// Spawns the Sans-IO event loop and returns a `WebRtcStream` once `"lintel-v2"` opens.
    pub fn spawn(self) -> (WebRtcStream, oneshot::Receiver<Result<(), WebRtcError>>) {
        let (stream, driver_end) = WebRtcStream::pair();
        let (ready_tx, ready_rx) = oneshot::channel();
        tokio::spawn(run_loop(self, driver_end, ready_tx));
        (stream, ready_rx)
    }
}

async fn run_loop(
    mut peer: WebRtcPeer,
    driver_io: DuplexStream,
    ready_tx: oneshot::Sender<Result<(), WebRtcError>>,
) {
    let (mut app_rx, mut app_tx) = tokio::io::split(driver_io);
    let mut ready = Some(ready_tx);
    let mut open_id: Option<ChannelId> = None;
    let mut pending_out: VecDeque<Vec<u8>> = VecDeque::new();
    let mut udp_buf = vec![0u8; 65536];
    let mut app_buf = vec![0u8; SCTP_CHUNK_LEN];

    loop {
        if !peer.rtc.is_alive() {
            if let Some(tx) = ready.take() {
                let _ = tx.send(Err(WebRtcError::Closed));
            }
            break;
        }

        // Flush queued outgoing chunks while SCTP has space (exact Channel::write backpressure).
        if let Some(cid) = open_id {
            while let Some(front) = pending_out.front() {
                let Some(mut ch) = peer.rtc.channel(cid) else { break };
                match ch.write(true, front) {
                    Ok(true) => {
                        pending_out.pop_front();
                    }
                    Ok(false) => break, // SCTP buffer full: wait for next UDP/timer tick.
                    Err(_) => {
                        let _ = app_tx.shutdown().await;
                        return;
                    }
                }
            }
        }

        // Drain all str0m outputs until Output::Timeout (single-mutation invariant).
        let deadline = loop {
            match peer.rtc.poll_output() {
                Ok(Output::Timeout(at)) => break at,
                Ok(Output::Transmit(t)) => {
                    let _ = peer.socket.send_to(&t.contents, t.destination).await;
                }
                Ok(Output::Event(ev)) => match ev {
                    Event::ChannelOpen(cid, label) if label == CHANNEL_LABEL => {
                        open_id = Some(cid);
                        if let Some(tx) = ready.take() {
                            let _ = tx.send(Ok(()));
                        }
                    }
                    Event::ChannelData(data) if Some(data.id) == open_id => {
                        if app_tx.write_all(&data.data).await.is_err() {
                            return;
                        }
                    }
                    Event::ChannelClose(cid) if Some(cid) == open_id => {
                        let _ = app_tx.shutdown().await;
                        return;
                    }
                    _ => {}
                },
                Err(_) => return,
            }
        };

        let wait = deadline.saturating_duration_since(Instant::now());
        let wait = if !pending_out.is_empty() {
            wait.min(Duration::from_millis(2))
        } else {
            wait
        };

        let can_read_app = open_id.is_some() && pending_out.len() < 32;
        tokio::select! {
            res = peer.socket.recv_from(&mut udp_buf) => {
                if let Ok((n, src)) = res {
                    if let Ok(rx) = Receive::new(Protocol::Udp, src, peer.local_addr, &udp_buf[..n]) {
                        let _ = peer.rtc.handle_input(Input::Receive(Instant::now(), rx));
                    }
                }
            }
            res = app_rx.read(&mut app_buf), if can_read_app => {
                match res {
                    Ok(0) | Err(_) => return,
                    Ok(n) => pending_out.push_back(app_buf[..n].to_vec()),
                }
            }
            _ = tokio::time::sleep(wait) => {
                let _ = peer.rtc.handle_input(Input::Timeout(Instant::now()));
            }
        }
    }
}
