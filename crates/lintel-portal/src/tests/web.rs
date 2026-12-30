//! TLS, bind policy, rebinding, CSRF and response headers.

use std::net::IpAddr;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{Gate, Reply, Scratch, harness};
use crate::{Portal, PortalConfig, PortalError, is_local_bind_ip};

fn assert_hardened(reply: &Reply) {
    let csp = reply.header("content-security-policy").unwrap();
    assert!(csp.starts_with("default-src 'none'"));
    assert!(csp.contains("frame-ancestors 'none'") && !csp.contains("http"));
    assert_eq!(reply.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(reply.header("referrer-policy"), Some("no-referrer"));
    assert_eq!(reply.header("cache-control"), Some("no-store"));
    assert!(reply.header("strict-transport-security").is_none());
    assert!(reply.header("access-control-allow-origin").is_none());
}

#[tokio::test]
async fn only_tls13_is_accepted() {
    let h = harness(true);
    assert!(h.connect(&rustls::version::TLS12).await.is_err());
    let mut stream = h.connect(&rustls::version::TLS13).await.unwrap();
    let version = stream.get_ref().1.protocol_version();
    assert_eq!(version, Some(rustls::ProtocolVersion::TLSv1_3));
    stream.shutdown().await.unwrap();
}

#[tokio::test]
async fn plaintext_gets_no_http_answer() {
    let h = harness(true);
    let mut tcp = tokio::net::TcpStream::connect(h.portal.address())
        .await
        .unwrap();
    tcp.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
    let mut bytes = Vec::new();
    let _ = tcp.read_to_end(&mut bytes).await;
    assert!(!bytes.starts_with(b"HTTP/"));
}

#[tokio::test]
async fn assets_are_hardened_and_self_contained() {
    let h = harness(true);
    for path in ["/", "/app.js", "/light.js", "/app.css"] {
        let reply = h.send("GET", path, &[], b"").await;
        assert_eq!(reply.status, 200);
        assert_hardened(&reply);
        assert!(!reply.text().contains("http://") && !reply.text().contains("https://"));
    }
    let missing = h.send("GET", "/api/clipboard", &[], b"").await;
    assert_eq!(missing.status, 404);
    assert_hardened(&missing);
}

#[tokio::test]
async fn foreign_or_duplicate_host_is_rejected() {
    let h = harness(true);
    let host = h.host();
    for head in [
        "GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n".to_owned(),
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n".to_owned(),
        format!("GET / HTTP/1.1\r\nHost: {host}\r\nHost: {host}\r\n\r\n"),
        format!("GET https://evil.example/ HTTP/1.1\r\nHost: {host}\r\n\r\n"),
        "GET / HTTP/1.1\r\nConnection: close\r\n\r\n".to_owned(),
    ] {
        let reply = h.raw(head, b"").await;
        assert_eq!(reply.status, 421);
        assert_hardened(&reply);
    }
}

#[tokio::test]
async fn mutations_need_our_origin_and_header() {
    let h = harness(true);
    let (host, token) = (h.host(), h.token());
    let ours = format!("Origin: https://{host}\r\n");
    for extra in [
        "X-Lintel: 1\r\n".to_owned(),
        "Origin: https://evil.example\r\nX-Lintel: 1\r\n".to_owned(),
        "Origin: null\r\nX-Lintel: 1\r\n".to_owned(),
        format!("Origin: http://{host}\r\nX-Lintel: 1\r\n"),
        ours.clone(),
        format!("{ours}{ours}X-Lintel: 1\r\n"),
    ] {
        let head =
            format!("POST /api/auth HTTP/1.1\r\nHost: {host}\r\nContent-Length: 64\r\n{extra}\r\n");
        assert_eq!(h.raw(head, token.as_bytes()).await.status, 403);
    }
    let foreign = [("Origin", "https://evil.example")];
    assert_eq!(h.send("GET", "/", &foreign, b"").await.status, 403);
    // None of the rejected attempts burned the token.
    h.sign_in().await;
}

#[tokio::test]
async fn queries_and_oversized_headers_are_refused() {
    let h = harness(true);
    let reply = h.send("GET", "/?token=abc", &[], b"").await;
    assert_eq!(reply.status, 400);
    let big = "a".repeat(9000);
    let head = format!(
        "GET / HTTP/1.1\r\nHost: {}\r\nX-Big: {big}\r\n\r\n",
        h.host()
    );
    assert_eq!(h.raw(head, b"").await.status, 431);
}

#[tokio::test]
async fn only_local_addresses_can_be_bound() {
    for ip in [
        "192.168.1.5",
        "10.0.0.1",
        "172.16.0.1",
        "169.254.3.4",
        "fd00::1",
    ] {
        assert!(is_local_bind_ip(ip.parse().unwrap()), "{ip}");
    }
    let scratch = Scratch::new();
    for ip in [
        "0.0.0.0",
        "::",
        "127.0.0.1",
        "::1",
        "8.8.8.8",
        "100.64.0.1",
        "fe80::1",
        "::ffff:192.168.1.5",
        "2001:db8::1",
    ] {
        let ip: IpAddr = ip.parse().unwrap();
        let config = PortalConfig::new(ip, scratch.inbox());
        let gate = Arc::new(Gate {
            allow: true,
            delay: Default::default(),
        });
        let started = Portal::start(config, gate).await;
        assert!(matches!(started, Err(PortalError::AddressNotLocal)), "{ip}");
    }
}

#[tokio::test]
async fn certificate_tracks_the_ip_and_has_a_fingerprint() {
    let h = harness(true);
    let tls = h.portal.tls();
    assert!(!tls.needs_refresh(super::LOOPBACK));
    assert!(tls.needs_refresh("192.168.1.5".parse().unwrap()));
    assert_eq!(tls.fingerprint().split(' ').count(), 16);
}

#[tokio::test]
async fn closing_the_portal_stops_the_listener() {
    let h = harness(true);
    let address = h.portal.address();
    let mut open = h.connect(&rustls::version::TLS13).await.unwrap();
    drop(h.portal);
    let mut bytes = Vec::new();
    let _ = open.read_to_end(&mut bytes).await;
    assert!(tokio::net::TcpStream::connect(address).await.is_err());
}

#[tokio::test]
async fn preauth_connections_are_capped_per_ip_and_close_after_reply() {
    let h = harness(true);
    let reply = h.send("GET", "/", &[], b"").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("connection"), Some("close"));

    let mut held = Vec::new();
    for _ in 0..crate::conn::MAX_PREAUTH_PER_IP {
        held.push(h.connect(&rustls::version::TLS13).await.unwrap());
    }
    assert!(h.connect(&rustls::version::TLS13).await.is_err());
    held.pop();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(h.connect(&rustls::version::TLS13).await.is_ok());
}
