//! Loopback harness: a real TLS client against a real listener. Loopback is
//! only reachable through the private `start_on`.

mod auth;
mod files;
mod security;
mod typed;
mod web;

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore, SupportedProtocolVersion};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::{TlsConnector, client::TlsStream};

use crate::{ApprovalGate, Portal, PortalConfig};

pub(crate) const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// Answers after `delay`.
struct Gate {
    allow: bool,
    delay: Duration,
}

impl ApprovalGate for Gate {
    fn allow_browser(&self, _: IpAddr) -> bool {
        std::thread::sleep(self.delay);
        self.allow
    }
}

/// A scratch directory, removed on drop.
pub(crate) struct Scratch(pub(crate) PathBuf);

impl Scratch {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("lintel-portal-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("inbox")).unwrap();
        Self(dir)
    }

    pub(crate) fn inbox(&self) -> PathBuf {
        self.0.join("inbox")
    }

    pub(crate) fn listing(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.inbox())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) head: String,
    pub(crate) body: Vec<u8>,
}

impl Reply {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub(crate) struct Harness {
    pub(crate) portal: Portal,
    pub(crate) scratch: Scratch,
}

pub(crate) fn harness(allow: bool) -> Harness {
    harness_with(allow, Duration::ZERO, |_, _| {})
}

pub(crate) fn harness_with(
    allow: bool,
    delay: Duration,
    change: impl FnOnce(&mut PortalConfig, &Scratch),
) -> Harness {
    let scratch = Scratch::new();
    let mut config = PortalConfig::new(LOOPBACK, scratch.inbox());
    change(&mut config, &scratch);
    let portal = Portal::start_on(config, Arc::new(Gate { allow, delay })).unwrap();
    Harness { portal, scratch }
}

impl Harness {
    pub(crate) fn host(&self) -> String {
        self.portal.address().to_string()
    }

    pub(crate) fn token(&self) -> String {
        self.portal.url().split_once('#').unwrap().1.to_owned()
    }

    pub(crate) async fn connect(
        &self,
        version: &'static SupportedProtocolVersion,
    ) -> std::io::Result<TlsStream<TcpStream>> {
        let mut roots = RootCertStore::empty();
        roots.add(self.portal.tls().certificate().clone()).unwrap();
        // The audit mandates `ring`; rustls 0.23 deprecates it for lacking
        // post-quantum key exchange.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[version])
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let tcp = TcpStream::connect(self.portal.address()).await?;
        let name = ServerName::from(LOOPBACK);
        TlsConnector::from(Arc::new(config))
            .connect(name, tcp)
            .await
    }

    /// Sends `head` plus `body` verbatim and reads until the server closes.
    pub(crate) async fn raw(&self, head: String, body: &[u8]) -> Reply {
        let mut stream = self.connect(&rustls::version::TLS13).await.unwrap();
        stream.write_all(head.as_bytes()).await.unwrap();
        let _ = stream.write_all(body).await;
        let mut bytes = Vec::new();
        let _ = stream.read_to_end(&mut bytes).await;
        let end = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8(bytes[..end].to_vec()).unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        Reply {
            status,
            body: bytes[end + 4..].to_vec(),
            head,
        }
    }

    /// A well-formed same-origin request.
    pub(crate) async fn send(
        &self,
        method: &str,
        path: &str,
        extra: &[(&str, &str)],
        body: &[u8],
    ) -> Reply {
        let host = self.host();
        let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
        if method != "GET" {
            head += &format!("Origin: https://{host}\r\nX-Lintel: 1\r\n");
            head += &format!("Content-Length: {}\r\n", body.len());
        }
        for (name, value) in extra {
            head += &format!("{name}: {value}\r\n");
        }
        self.raw(head + "\r\n", body).await
    }

    /// Exchanges the token and returns the `Cookie` header value.
    pub(crate) async fn sign_in(&self) -> String {
        let token = self.token();
        let reply = self.send("POST", "/api/auth", &[], token.as_bytes()).await;
        assert_eq!(reply.status, 200);
        let cookie = reply.header("set-cookie").unwrap();
        cookie.split(';').next().unwrap().to_owned()
    }

    /// Signs in and waits for the gate's answer.
    pub(crate) async fn settled(&self) -> (String, String) {
        let cookie = self.sign_in().await;
        for _ in 0..200 {
            let cookies = [("Cookie", cookie.as_str())];
            let state = self.send("GET", "/api/status", &cookies, b"").await.text();
            if state != "pending" {
                return (cookie, state);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("gate never answered");
    }

    pub(crate) async fn upload(
        &self,
        cookie: &str,
        name: &str,
        offset: u64,
        total: u64,
        data: &[u8],
    ) -> Reply {
        let (offset, total) = (offset.to_string(), total.to_string());
        let headers = [
            ("Cookie", cookie),
            ("X-Lintel-Name", name),
            ("X-Lintel-Offset", offset.as_str()),
            ("X-Lintel-Total", total.as_str()),
        ];
        self.send("PUT", "/api/upload", &headers, data).await
    }
}
