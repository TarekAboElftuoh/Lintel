//! Sans-IO `str0m::Rtc` UDP driver: one socket per address, 16 KiB messages, and a loop that
//! never waits for the core or for the other side.

use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc, RtcConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};

use crate::error::WebRtcError;
use crate::inbound::{Waiting, receive};
use crate::signal::{CHANNEL_LABEL, SCTP_CHUNK_LEN};
use crate::stream::WebRtcStream;
use crate::stun::public_address;

/// A path that answers nothing is asked every three seconds, this many times: a phone that
/// shows another app freezes its browser, and finds the path still there.
const PATH_TRIES: usize = 100;
/// The other side has this long to open the channel.
const OPEN_WITHIN: Duration = Duration::from_secs(30);
/// Last words: what was written still leaves, then the goodbye.
const CLOSE_WITHIN: Duration = Duration::from_secs(2);
/// The core takes less than its credit (8 MiB) at a time. Whoever sends more than this
/// without being asked is cut off.
const MAX_WAITING: usize = 32 * 1024 * 1024;
const MAX_CANDIDATES: usize = 64;

/// A prepared peer, waiting for the SDP exchange before its loop runs.
pub struct WebRtcPeer {
    rtc: Rtc,
    sockets: Vec<UdpSocket>,
    candidates: (mpsc::UnboundedSender<String>, mpsc::UnboundedReceiver<String>),
}

impl WebRtcPeer {
    /// Binds one local UDP socket and offers its address.
    pub async fn bind(addr: SocketAddr) -> Result<Self, WebRtcError> {
        Self::bind_all(&[addr]).await
    }

    /// Binds a socket per address. The first ones are preferred; one that cannot be bound is left out.
    pub async fn bind_all(addrs: &[SocketAddr]) -> Result<Self, WebRtcError> {
        let mut config = RtcConfig::new();
        config.set_max_stun_retransmits(PATH_TRIES);
        let mut rtc = config.build(Instant::now());
        let (mut sockets, mut failed) = (Vec::new(), None);
        for addr in addrs {
            match UdpSocket::bind(addr).await {
                Ok(socket) => {
                    let host = Candidate::host(socket.local_addr()?, "udp");
                    rtc.add_local_candidate(host.map_err(|e| WebRtcError::Ice(e.to_string()))?);
                    sockets.push(socket);
                }
                Err(e) => failed = Some(e),
            }
        }
        if sockets.is_empty() {
            return Err(failed.map_or(WebRtcError::Closed, WebRtcError::Io));
        }
        Ok(Self { rtc, sockets, candidates: mpsc::unbounded_channel() })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> { self.sockets[0].local_addr() }

    /// Also offers the addresses that `server` sees, for a phone in another network.
    /// Call it before the SDP is made. Takes a second at most.
    pub async fn find_public(&mut self, server: SocketAddr) {
        let mut asked = tokio::task::JoinSet::new();
        for (at, socket) in std::mem::take(&mut self.sockets).into_iter().enumerate() {
            asked.spawn(async move {
                let same_family = socket.local_addr().is_ok_and(|a| a.is_ipv4() == server.is_ipv4());
                let seen = if same_family { public_address(&socket, server).await } else { None };
                (at, socket, seen)
            });
        }
        let mut back: Vec<_> = asked.join_all().await;
        back.sort_by_key(|(at, ..)| *at);
        for (_, socket, seen) in back {
            if let (Some(seen), Ok(base)) = (seen, socket.local_addr())
                && seen != base
                && let Ok(found) = Candidate::server_reflexive(seen, base, "udp")
            {
                self.rtc.add_local_candidate(found);
            }
            self.sockets.push(socket);
        }
    }

    /// Takes the other side's addresses (`candidate:...`) as they come, also after [`Self::spawn`].
    pub fn candidates(&self) -> mpsc::UnboundedSender<String> { self.candidates.0.clone() }

    /// Creates the `"lintel-v2"` DataChannel and returns an SDP offer for signaling.
    pub fn create_offer(&mut self) -> Result<(str0m::change::SdpOffer, str0m::change::SdpPendingOffer), WebRtcError> {
        let mut api = self.rtc.sdp_api();
        api.add_channel(CHANNEL_LABEL.to_owned());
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

    /// [`Self::accept_offer`] with both sides as text.
    pub fn answer(&mut self, offer: &str) -> Result<String, WebRtcError> {
        let offer = str0m::change::SdpOffer::from_sdp_string(offer).map_err(|e| WebRtcError::Ice(e.to_string()))?;
        Ok(self.accept_offer(offer)?.to_sdp_string())
    }

    /// Spawns the event loop and returns a `WebRtcStream`, which is usable once `"lintel-v2"`
    /// opens. Dropping the stream says goodbye to the other side.
    pub fn spawn(self) -> (WebRtcStream, oneshot::Receiver<Result<(), WebRtcError>>) {
        let (stream, driver_end) = WebRtcStream::pair();
        let (ready_tx, ready_rx) = oneshot::channel();
        tokio::spawn(run_loop(self, driver_end, ready_tx));
        (stream, ready_rx)
    }
}

async fn run_loop(mut peer: WebRtcPeer, io: DuplexStream, ready: oneshot::Sender<Result<(), WebRtcError>>) {
    let (mut app_rx, mut app_tx) = tokio::io::split(io);
    let mut ready = Some(ready);
    let mut open_id: Option<ChannelId> = None;
    let mut out: VecDeque<Vec<u8>> = VecDeque::new();
    let mut waiting = Waiting::default();
    let (mut udp_buf, mut app_buf) = (vec![0u8; 65536], vec![0u8; SCTP_CHUNK_LEN]);
    let addrs: Vec<Option<SocketAddr>> = peer.sockets.iter().map(|s| s.local_addr().ok()).collect();
    let (mut last, mut told) = (0, 0);
    let opens_by = Instant::now() + OPEN_WITHIN;
    // Set once the core is done with the stream.
    let mut ends_by: Option<Instant> = None;
    let mut goodbye = false;

    'run: loop {
        let now = Instant::now();
        if !peer.rtc.is_alive() || ends_by.is_some_and(|at| now >= at) || (open_id.is_none() && now >= opens_by) {
            break;
        }
        // Queued messages leave while SCTP has room.
        if let Some(cid) = open_id.filter(|_| !goodbye) {
            while let Some(front) = out.front() {
                match peer.rtc.channel(cid).map(|mut ch| ch.write(true, front)) {
                    Some(Ok(true)) => { out.pop_front(); }
                    Some(Ok(false)) | None => break,
                    Some(Err(_)) => break 'run,
                }
            }
        }
        // Once all of it has been confirmed, say goodbye: the page knows at once.
        if ends_by.is_some() && !goodbye && out.is_empty() {
            let left = open_id.and_then(|cid| peer.rtc.channel(cid)).map_or(0, |mut ch| ch.buffered_amount());
            if left == 0 { goodbye = true; let _ = peer.rtc.close(); }
        }

        // Drain everything until `Output::Timeout` (single-mutation invariant).
        let deadline = loop {
            match peer.rtc.poll_output() {
                Ok(Output::Timeout(at)) => break at,
                Ok(Output::Transmit(t)) => {
                    let from = addrs.iter().position(|a| *a == Some(t.source)).unwrap_or(0);
                    let _ = peer.sockets[from].send_to(&t.contents, t.destination).await;
                }
                Ok(Output::Event(Event::ChannelOpen(cid, label))) if label == CHANNEL_LABEL => {
                    open_id = Some(cid);
                    if let Some(tx) = ready.take() { let _ = tx.send(Ok(())); }
                }
                Ok(Output::Event(Event::ChannelData(data))) if Some(data.id) == open_id => waiting.push(data.data),
                Ok(Output::Event(Event::ChannelClose(cid))) if Some(cid) == open_id => break 'run,
                // The other side said goodbye. Our own ends once its last words are out.
                Ok(Output::Event(Event::Closed)) if !goodbye => break 'run,
                Ok(Output::Event(_)) => {}
                Err(_) => break 'run,
            }
        };
        // After a goodbye from the other side there is no next deadline to wait for.
        if !peer.rtc.is_alive() { break; }
        if waiting.size > MAX_WAITING { return; }

        let mut wait = deadline.saturating_duration_since(Instant::now());
        if !out.is_empty() || ends_by.is_some() { wait = wait.min(Duration::from_millis(2)); }
        if open_id.is_none() { wait = wait.min(Duration::from_secs(1)); }
        tokio::select! {
            (at, got) = receive(&peer.sockets, last, &mut udp_buf) => {
                last = at;
                if let Ok((n, from)) = got
                    && let Some(to) = addrs[at]
                    && let Ok(rx) = Receive::new(Protocol::Udp, from, to, &udp_buf[..n])
                {
                    let _ = peer.rtc.handle_input(Input::Receive(Instant::now(), rx));
                }
            }
            res = app_rx.read(&mut app_buf), if open_id.is_some() && ends_by.is_none() && out.len() < 32 => {
                match res {
                    Ok(0) | Err(_) => ends_by = Some(Instant::now() + CLOSE_WITHIN),
                    Ok(n) => out.push_back(app_buf[..n].to_vec()),
                }
            }
            res = app_tx.write(waiting.front()), if !waiting.front().is_empty() && ends_by.is_none() => {
                match res {
                    Ok(n) if n > 0 => waiting.took(n),
                    _ => ends_by = Some(Instant::now() + CLOSE_WITHIN),
                }
            }
            Some(text) = peer.candidates.1.recv(), if told < MAX_CANDIDATES => {
                told += 1;
                // A browser hides its own address behind a `.local` name: that one is no address.
                if let Ok(found) = Candidate::from_sdp_string(&text) { peer.rtc.add_remote_candidate(found); }
            }
            _ = tokio::time::sleep(wait) => {
                let _ = peer.rtc.handle_input(Input::Timeout(Instant::now()));
            }
        }
    }
    if let Some(tx) = ready.take() { let _ = tx.send(Err(WebRtcError::Closed)); }
    // What came before the end still belongs to the core.
    while ends_by.is_none() && !waiting.front().is_empty() {
        match tokio::time::timeout(CLOSE_WITHIN, app_tx.write(waiting.front())).await {
            Ok(Ok(n)) if n > 0 => waiting.took(n),
            _ => return,
        }
    }
}
