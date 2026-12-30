//! Fail-closed listener on one local IP, and the bounded accept loop.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};
use tokio_rustls::TlsAcceptor;
use zeroize::Zeroizing;

use crate::bind::{is_local_bind_ip, listen};
use crate::auth::{ApprovalGate, Auth, HARD_CAP, IDLE_TIMEOUT, hex, random_code, random_secret};
use crate::conn::{IDLE_KEEP_ALIVE, SlotPool, TimedIo, WRITE_STALL_TIMEOUT};
use crate::download::Offers;
use crate::landing::verify_inbox_dir;
use crate::routes::{Context, handle};
use crate::upload::Inbox;
use crate::{PortalError, PortalTls};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
/// Also hyper's smallest allowed buffer.
const MAX_HEADER_BYTES: usize = 8 * 1024;

pub struct PortalConfig {
    /// The approved interface address. The caller must not pass a VPN adapter's.
    pub bind_ip: IpAddr,
    /// Existing directory that receives uploads.
    pub inbox: PathBuf,
    /// The only files a browser can download.
    pub offered: Vec<PathBuf>,
    pub max_upload_bytes: u64,
    pub max_upload_files: u32,
    pub approval_timeout: Duration,
}

impl PortalConfig {
    pub fn new(bind_ip: IpAddr, inbox: PathBuf) -> Self {
        Self {
            bind_ip,
            inbox,
            offered: Vec::new(),
            max_upload_bytes: 8 * 1024 * 1024 * 1024,
            max_upload_files: 256,
            approval_timeout: Duration::from_secs(60),
        }
    }
}

/// A running portal. Dropping it closes every connection and wipes secrets.
pub struct Portal {
    address: SocketAddr,
    url: Zeroizing<String>,
    code: Zeroizing<String>,
    tls: PortalTls,
    context: Arc<Context>,
    accept: JoinHandle<()>,
}

impl Portal {
    pub async fn start(
        config: PortalConfig,
        gate: Arc<dyn ApprovalGate>,
    ) -> Result<Self, PortalError> {
        if !is_local_bind_ip(config.bind_ip) {
            return Err(PortalError::AddressNotLocal);
        }
        Self::start_on(config, gate)
    }

    /// Skips the address policy. Private: only tests reach it, over loopback.
    pub(crate) fn start_on(
        config: PortalConfig,
        gate: Arc<dyn ApprovalGate>,
    ) -> Result<Self, PortalError> {
        verify_inbox_dir(&config.inbox)?;
        let tls = PortalTls::mint(config.bind_ip)?;
        let offers = Offers::new(config.offered)?;
        let listener = listen(config.bind_ip)?;
        let address = listener.local_addr()?;
        let (token, digits) = (random_secret()?, random_code()?);
        let code = Zeroizing::new(digits.expose().iter().map(|d| char::from(*d)).collect());
        let host = address.to_string();
        let origin = format!("https://{host}");
        // Exact capacity: a growing string would leave unwiped copies.
        let mut url = Zeroizing::new(String::with_capacity(origin.len() + 2 + 64));
        for part in [origin.as_str(), "/#", hex(token.expose()).as_str()] {
            url.push_str(part);
        }
        let context = Arc::new(Context {
            host,
            origin,
            auth: Auth::with_code(token, Some(digits), Instant::now()),
            gate,
            approval_timeout: config.approval_timeout.min(IDLE_TIMEOUT),
            inbox: Inbox::new(
                config.inbox,
                config.max_upload_bytes,
                config.max_upload_files,
            ),
            offers,
        });
        let acceptor = TlsAcceptor::from(tls.server_config());
        let accept = tokio::spawn(accept_loop(listener, acceptor, Arc::clone(&context)));
        Ok(Self {
            address,
            url,
            code,
            tls,
            context,
            accept,
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Holds the secret token: show it on the PC screen or as QR, never log it.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Six digits that do the same as the token, for typing.
    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn tls(&self) -> &PortalTls {
        &self.tls
    }

    /// The browser that the user has let in.
    pub fn connected(&self) -> Option<IpAddr> {
        self.context.auth.approved_ip(Instant::now())
    }

    /// False once the code ran out unused, or the last browser is gone for good.
    pub fn is_open(&self) -> bool {
        self.context.auth.is_open(Instant::now())
    }

    /// Files that arrived since the start.
    pub fn received(&self) -> u32 {
        self.context.inbox.landed.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Offers these files from now on, also to a browser that is already there.
    pub fn offer(&self, files: Vec<PathBuf>) {
        self.context.offers.replace(files);
    }
}

impl Drop for Portal {
    fn drop(&mut self) {
        // Aborting the loop drops its `JoinSet`, which aborts every connection.
        self.accept.abort();
        self.context.auth.close();
    }
}

async fn accept_loop(listener: TcpListener, acceptor: TlsAcceptor, context: Arc<Context>) {
    let slots = SlotPool::new();
    let mut connections = JoinSet::new();
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        while connections.try_join_next().is_some() {}
        let approved_ip = context.auth.approved_ip(Instant::now()) == Some(peer.ip());
        let Some(slot) = slots.try_acquire(peer, approved_ip) else {
            drop(stream);
            continue;
        };
        let serving = serve(stream, peer, approved_ip, acceptor.clone(), Arc::clone(&context));
        connections.spawn(async move {
            let _slot = slot;
            let _ = tokio::time::timeout(HARD_CAP, serving).await;
        });
    }
}

async fn serve(
    stream: TcpStream,
    peer: SocketAddr,
    approved_ip: bool,
    acceptor: TlsAcceptor,
    context: Arc<Context>,
) {
    let handshake = tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream));
    let Ok(Ok(stream)) = handshake.await else {
        return;
    };
    let read_timeout = if approved_ip {
        IDLE_KEEP_ALIVE
    } else {
        HEADER_TIMEOUT
    };
    let timed = TimedIo::new(stream, read_timeout, WRITE_STALL_TIMEOUT);
    let service = service_fn(move |request| {
        let context = Arc::clone(&context);
        async move { Ok::<_, std::convert::Infallible>(handle(context, peer, request).await) }
    });
    // A connection error only ends this browser's connection; nothing to log.
    let _ = http1::Builder::new()
        .timer(TokioTimer::new())
        .keep_alive(approved_ip)
        .header_read_timeout(HEADER_TIMEOUT)
        .max_buf_size(MAX_HEADER_BYTES)
        .serve_connection(TokioIo::new(timed), service)
        .await;
}
