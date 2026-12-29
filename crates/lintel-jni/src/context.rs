//! What every task of a session holds, and how a connection gets authenticated.

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex};

use lintel_core::connect::{Identity, accept_ik, dial_ik_with_suite, went_silent, with_deadline};
use lintel_core::{CoreError, Engine, SecureLink, Transport};
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, StaticKeypair};
use lintel_proto::TransportChannel;
use lintel_proto::message::caps;
use tokio::io::DuplexStream;

use crate::bind::connect_bound;

use crate::bluetooth::PipeRef;
use crate::events::Notice;
use crate::notices::Notices;
use crate::pairing::{self, Decisions};

/// The process's one counter of incoming handshakes.
pub(crate) static SLOTS: LazyLock<HandshakeSlots> = LazyLock::new(HandshakeSlots::default);

/// This side of every handshake.
pub struct Local {
    pub keys: StaticKeypair,
    pub me: Identity,
}

pub enum Role {
    Paired {
        engine: Engine,
        remote: [u8; 32],
        paired: Mutex<PairedPeers>,
        peer_aes_hw: AtomicBool,
    },
    /// No peer yet: connections run first-time pairing.
    Pairing,
}

/// What a handshake led to.
pub enum Done {
    Link(Box<SecureLink>),
    Paired,
    /// Pairing ended after the code was shown.
    Unpaired,
}

#[derive(Clone)]
pub struct Context {
    pub local: Arc<Local>,
    pub role: Arc<Role>,
    pub notices: Arc<Notices>,
    pub decisions: Arc<Decisions>,
}

impl Context {
    pub fn new(local: Local, role: Role, notices: Arc<Notices>) -> Self {
        Self {
            local: Arc::new(local),
            role: Arc::new(role),
            notices,
            decisions: Arc::default(),
        }
    }

    pub fn report(&self, notice: Notice) {
        self.notices.push(notice);
    }

    /// Authenticates a connection, or pairs over it.
    pub async fn handshake(
        &self,
        request: u32,
        kind: TransportChannel,
        io: Box<dyn Transport>,
        initiator: bool,
    ) -> Result<Done, CoreError> {
        let Role::Paired {
            remote,
            paired,
            peer_aes_hw,
            ..
        } = &*self.role
        else {
            return pairing::sas(self, request, kind, io, initiator).await;
        };
        let Local { keys, me } = &*self.local;
        let link = if initiator {
            let suite = me.suite_for(peer_aes_hw.load(Relaxed));
            dial_ik_with_suite(io, kind, keys, *remote, me, suite).await?
        } else {
            accept_ik(io, kind, keys, paired, &SLOTS, me).await?
        };
        let aes = link.peer.caps & caps::AES_HW != 0;
        peer_aes_hw.store(aes, Relaxed);
        Ok(Done::Link(Box::new(link)))
    }

    /// Hands the link to the engine; `false` if it refused.
    pub async fn bond(&self, request: u32, link: SecureLink, host: Option<IpAddr>) -> bool {
        let Role::Paired { engine, .. } = &*self.role else {
            return false;
        };
        let aes = link.peer.caps & caps::AES_HW != 0;
        match engine.add_link(link).await {
            Ok(link) => {
                self.report(Notice::PeerAesHw(aes));
                self.report(Notice::LinkReady(request, link, host));
                true
            }
            Err(_) => false,
        }
    }

    /// Completes something the user asked for; `false` means it failed, and
    /// the caller then reports it.
    pub async fn settle(
        &self,
        request: u32,
        done: Result<Done, CoreError>,
        host: Option<IpAddr>,
    ) -> bool {
        match done {
            Ok(Done::Link(link)) => self.bond(request, *link, host).await,
            Ok(Done::Paired) => true,
            Ok(Done::Unpaired) | Err(_) => false,
        }
    }

    pub async fn finish(&self, request: u32, done: Result<Done, CoreError>, host: Option<IpAddr>) {
        if !self.settle(request, done, host).await {
            self.report(Notice::RequestFailed(request));
        }
    }

    pub async fn dial(
        self,
        request: u32,
        kind: TransportChannel,
        addr: SocketAddr,
        source: Option<IpAddr>,
        net_handle: u64,
    ) {
        let Ok(stream) = with_deadline(connect_bound(source, net_handle, addr)).await else {
            return self.report(Notice::RequestFailed(request));
        };
        let done = self.handshake(request, kind, Box::new(stream), true).await;
        if let Err(error) = &done {
            self.report(Notice::Refused(request, went_silent(error)));
        }
        self.finish(request, done, Some(addr.ip())).await;
    }

    pub async fn bluetooth(self, request: u32, io: DuplexStream, dialer: bool, pipe: PipeRef) {
        let kind = TransportChannel::BluetoothRfcomm;
        let done = self.handshake(request, kind, Box::new(io), dialer).await;
        let bonded = matches!(done, Ok(Done::Link(_)));
        let ok = self.settle(request, done, None).await;
        if !ok || !bonded {
            // Before reporting, so that the number can be used again at once.
            pipe.evict();
        }
        if !ok {
            self.report(Notice::RequestFailed(request));
        }
    }
}
