//! What every task of a session holds, and how a connection gets authenticated.

use std::net::SocketAddr;
use std::sync::{Arc, LazyLock, Mutex};

use lintel_core::connect::{Identity, accept_ik, dial_ik, with_deadline};
use lintel_core::{CoreError, Engine, SecureLink, Transport, net};
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, StaticKeypair};
use lintel_proto::TransportChannel;
use tokio::io::DuplexStream;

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
        let Role::Paired { remote, paired, .. } = &*self.role else {
            return pairing::sas(self, request, kind, io, initiator).await;
        };
        let Local { keys, me } = &*self.local;
        let link = if initiator {
            dial_ik(io, kind, keys, *remote, me).await
        } else {
            accept_ik(io, kind, keys, paired, &SLOTS, me).await
        };
        Ok(Done::Link(Box::new(link?)))
    }

    /// Hands the link to the engine; `false` if it refused.
    pub async fn bond(&self, request: u32, link: SecureLink) -> bool {
        let Role::Paired { engine, .. } = &*self.role else {
            return false;
        };
        match engine.add_link(link).await {
            Ok(link) => {
                self.report(Notice::LinkReady(request, link));
                true
            }
            Err(_) => false,
        }
    }

    /// Completes something the user asked for; `false` means it failed, and
    /// the caller then reports it.
    pub async fn settle(&self, request: u32, done: Result<Done, CoreError>) -> bool {
        match done {
            Ok(Done::Link(link)) => self.bond(request, *link).await,
            Ok(Done::Paired) => true,
            Ok(Done::Unpaired) | Err(_) => false,
        }
    }

    pub async fn finish(&self, request: u32, done: Result<Done, CoreError>) {
        if !self.settle(request, done).await {
            self.report(Notice::RequestFailed(request));
        }
    }

    pub async fn dial(self, request: u32, kind: TransportChannel, addr: SocketAddr) {
        let done = async {
            let stream = with_deadline(net::connect(addr)).await?;
            self.handshake(request, kind, Box::new(stream), true).await
        }
        .await;
        self.finish(request, done).await;
    }

    pub async fn bluetooth(self, request: u32, io: DuplexStream, dialer: bool, pipe: PipeRef) {
        let kind = TransportChannel::BluetoothRfcomm;
        let done = self.handshake(request, kind, Box::new(io), dialer).await;
        let bonded = matches!(done, Ok(Done::Link(_)));
        let ok = self.settle(request, done).await;
        if !ok || !bonded {
            // Before reporting, so that the number can be used again at once.
            pipe.evict();
        }
        if !ok {
            self.report(Notice::RequestFailed(request));
        }
    }
}
