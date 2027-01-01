//! The Browser button: a phone without Lintel opens the site, types or scans the room code,
//! and the two connect. The server only introduces them; files go from one to the other.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lintel_core::{CoreError, SecureLink};
use lintel_crypto::Secret;
use lintel_proto::TransportChannel;
use lintel_webrtc::{STUN_SERVER, WebRtcPeer, web_room_link};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;

use crate::Sheet;
use crate::port::{Channel, LiveRoom, RoomState};
use crate::runtime::actor::RuntimeActor;
use crate::runtime::net_if::LocalInterface;
use crate::runtime::pairing::{LinkOrigin, PairingContext, accept_connection};
use crate::runtime::room_ws::{RoomEvent, RoomSocket, answer};
use crate::runtime::sas::SasPrompt;

/// As long as the other codes live. One that a phone is using stays.
const CODE_TTL: Duration = Duration::from_secs(600);
const RETRY: Duration = Duration::from_secs(4);
/// A page starts over after many seconds. Anything faster only wants to keep this PC busy.
const AGAIN: Duration = Duration::from_secs(1);
/// Finding our own address from outside must not hold up two devices on one network.
const LOOKUP: Duration = Duration::from_secs(1);

/// One phone that is being let in. Dropping it ends the attempt.
struct Attempt {
    from: String,
    epoch: u64,
    started: Instant,
    candidates: UnboundedSender<String>,
    task: JoinHandle<()>,
}

impl Drop for Attempt { fn drop(&mut self) { self.task.abort(); } }

pub(crate) struct Room {
    code: String,
    seq: u64,
    made: Instant,
    state: RoomState,
    socket: Option<RoomSocket>,
    /// Joined once: whoever is in the room later came through this code.
    ours: bool,
    retry: Option<Instant>,
    attempt: Option<Attempt>,
}

fn random<const N: usize>() -> Option<[u8; N]> { Secret::<N>::random().ok().map(|s| *s.expose()) }

/// Where a phone may reach this PC, the best way first: the cable, then the home network.
fn addresses(ifaces: &[LocalInterface]) -> Vec<SocketAddr> {
    let scoped = |ip: &IpAddr| matches!(ip, IpAddr::V6(v6) if v6.is_unicast_link_local());
    let rank = |channel: Channel| match channel { Channel::Usb => 0, Channel::Wifi => 1, _ => 2 };
    let mut usable: Vec<_> = ifaces.iter().filter(|i| !scoped(&i.ip)).collect();
    usable.sort_by_key(|i| (rank(i.channel), i.ip.is_ipv6()));
    usable.into_iter().map(|i| SocketAddr::new(i.ip, 0)).collect()
}

async fn stun_server() -> Option<SocketAddr> {
    if cfg!(test) { return None; }
    let found = tokio::time::timeout(LOOKUP, tokio::net::lookup_host(STUN_SERVER)).await.ok()?.ok()?;
    found.into_iter().find(SocketAddr::is_ipv4)
}

/// Answers the phone's offer and pairs over the connection, up to both sides' Match.
async fn admit(
    addrs: Vec<SocketAddr>, offer: String, mut found: UnboundedReceiver<String>, reply: impl FnOnce(String),
    ctx: Arc<PairingContext>, sas_tx: UnboundedSender<SasPrompt>,
) -> Result<(SecureLink, u64), CoreError> {
    let lost = |_| CoreError::Closed;
    let mut peer = WebRtcPeer::bind_all(&addrs).await.map_err(lost)?;
    if let Some(server) = stun_server().await { peer.find_public(server).await; }
    reply(peer.answer(&offer).map_err(lost)?);
    let candidates = peer.candidates();
    let (stream, ready) = peer.spawn();
    let forward = async { while let Some(text) = found.recv().await { let _ = candidates.send(text); } };
    tokio::pin!(ready, forward);
    // Addresses may still come while the path is being looked for.
    tokio::select! {
        up = &mut ready => up.map_err(|_| CoreError::Closed)?.map_err(lost)?,
        () = &mut forward => (&mut ready).await.map_err(|_| CoreError::Closed)?.map_err(lost)?,
    }
    match accept_connection(stream, TransportChannel::WebRtc, ctx, sas_tx).await? {
        (link, LinkOrigin::Sas(id)) => Ok((link, id)),
        _ => Err(CoreError::Violation("a browser pairs by code")),
    }
}

impl RuntimeActor {
    pub(crate) fn open_room(&mut self) {
        let code = random::<4>().map(|b| u32::from_be_bytes(b) % 1_000_000);
        self.room = code.map(|code| Room {
            code: format!("{code:06}"), seq: 0, made: Instant::now(), state: RoomState::Joining,
            socket: None, ours: false, retry: None, attempt: None,
        });
        self.join_room();
    }

    fn join_room(&mut self) {
        self.room_seq += 1;
        let Some(room) = &mut self.room else { return };
        let Some(id) = random::<8>() else { return };
        // Above every id of the page, which are hexadecimal: the lower one makes the offer.
        let id = format!("pc-{:016x}", u64::from_be_bytes(id));
        (room.seq, room.retry) = (self.room_seq, None);
        if cfg!(test) { return; }
        room.socket = Some(RoomSocket::open(&room.code, &id, room.seq, self.room_tx.clone()));
    }

    /// Leaves the server. A phone that was not paired yet is let go.
    pub(crate) fn close_room(&mut self) { self.room = None; }

    /// A phone is on its way in, or its code is being compared.
    pub(crate) fn guest_on_its_way(&self) -> bool {
        self.room.as_ref().and_then(|r| r.attempt.as_ref()).is_some_and(|a| !a.task.is_finished())
    }

    pub(crate) fn on_room(&mut self, seq: u64, event: RoomEvent) {
        let busy = self.guest_on_its_way();
        let comparing = self.sas_pending();
        let Some(room) = self.room.as_mut().filter(|r| r.seq == seq) else { return };
        match event {
            // Somebody else has this number: another one.
            RoomEvent::Joined { taken: true } if !room.ours => self.open_room(),
            RoomEvent::Joined { .. } => {
                room.ours = true;
                if !busy { room.state = RoomState::Waiting; }
            }
            RoomEvent::Gone => {
                (room.socket, room.retry) = (None, Some(Instant::now() + RETRY));
                if !busy { room.state = RoomState::Offline; }
            }
            RoomEvent::Candidate { from, epoch, candidate } => {
                if let Some(a) = room.attempt.as_ref().filter(|a| a.from == from && a.epoch == epoch) {
                    let _ = a.candidates.send(candidate);
                }
            }
            RoomEvent::Offer { from, epoch, sdp } => {
                // The number on screen stays; only the phone it belongs to may start over.
                let same = room.attempt.as_ref().is_some_and(|a| a.from == from && a.epoch < epoch);
                let hasty = room.attempt.as_ref().is_some_and(|a| a.started.elapsed() < AGAIN);
                if hasty || busy && !same || comparing && !busy { return; }
                self.admit_phone(from, epoch, sdp);
            }
            RoomEvent::Failed { epoch } => {
                if room.attempt.as_ref().is_none_or(|a| a.epoch != epoch) { return; }
                (room.attempt, room.state) = (None, RoomState::Failed);
                // With a number on screen, its sheet says how it ended.
                if !comparing { self.close_pairing_mode(); }
            }
        }
        self.publish();
    }

    fn admit_phone(&mut self, from: String, epoch: u64, sdp: String) {
        self.open_pairing_mode();
        let addrs = addresses(&self.ifaces);
        let (ctx, sas_tx, link_tx, room_tx) = (self.ctx.clone(), self.sas_tx.clone(), self.link_tx.clone(), self.room_tx.clone());
        let Some(room) = &mut self.room else { return };
        let Some(out) = room.socket.as_ref().map(RoomSocket::sender) else { return };
        let (candidates, found) = unbounded_channel();
        let (to, seq) = (from.clone(), room.seq);
        // The old one lets go of its turn, and of the number it showed.
        if room.attempt.take().is_some() && self.sas.as_ref().is_some_and(|s| s.guest) { self.sas = None; }
        let task = tokio::spawn(async move {
            let reply = |sdp: String| { let _ = out.send(answer(&to, epoch, &sdp)); };
            match admit(addrs, sdp, found, reply, ctx, sas_tx).await {
                Ok((link, id)) => { let _ = link_tx.send((link, LinkOrigin::Guest(id), None)); }
                Err(_) => { let _ = room_tx.send((seq, RoomEvent::Failed { epoch })); }
            }
        });
        room.attempt = Some(Attempt { from, epoch, started: Instant::now(), candidates, task });
        room.state = RoomState::Connecting;
    }

    /// Once a second: joins again after a break, and changes an old code.
    pub(crate) fn tend_room(&mut self) {
        let free = !self.guest_on_its_way() && self.active_sheet == Sheet::Portal;
        let Some(room) = &self.room else { return };
        if free && room.made.elapsed() >= CODE_TTL { self.open_room(); return; }
        if room.retry.is_some_and(|at| Instant::now() >= at) { self.join_room(); }
    }

    pub(crate) fn live_room(&self) -> Option<LiveRoom> {
        let room = self.room.as_ref()?;
        Some(LiveRoom { code: room.code.clone(), url: web_room_link(&room.code).ok()?, state: room.state })
    }
}

#[cfg(test)]
impl RuntimeActor {
    /// Takes the place of the server: what would go to it lands in `out`.
    pub(crate) fn room_for_test(&mut self, out: std::sync::mpsc::Sender<String>) {
        self.room_seq += 1;
        let room = self.room.as_mut().unwrap();
        (room.seq, room.socket, room.retry) = (self.room_seq, Some(RoomSocket::from_sender(out)), None);
    }

    pub(crate) fn age_attempt(&mut self) {
        if let Some(a) = self.room.as_mut().and_then(|r| r.attempt.as_mut()) { a.started -= AGAIN; }
    }

    pub(crate) fn attempt_of(&self) -> Option<(String, u64)> {
        self.room.as_ref()?.attempt.as_ref().map(|a| (a.from.clone(), a.epoch))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cable_is_offered_first_and_scoped_addresses_never() {
        let iface = |ip: &str, channel| LocalInterface { ip: ip.parse().unwrap(), prefix: 24, channel, name: String::new() };
        let all = [
            iface("192.168.49.1", Channel::Direct), iface("fe80::1", Channel::Usb), iface("fd00::5", Channel::Wifi),
            iface("192.168.1.2", Channel::Wifi), iface("192.168.42.7", Channel::Usb),
        ];
        let ips: Vec<String> = addresses(&all).iter().map(|a| a.ip().to_string()).collect();
        assert_eq!(ips, ["192.168.42.7", "192.168.1.2", "fd00::5", "192.168.49.1"]);
    }
}
