//! Uploads stay inside the inbox; downloads are only what was offered.

use std::time::Duration;

use tokio::io::AsyncWriteExt;

use super::{Harness, harness, harness_with};

async fn approved() -> (Harness, String) {
    let h = harness(true);
    let (cookie, state) = h.settled().await;
    assert_eq!(state, "approved");
    (h, cookie)
}

#[tokio::test]
async fn chunked_upload_lands_intact_and_never_overwrites() {
    let (h, c) = approved().await;
    assert_eq!(h.upload(&c, "a%20b.txt", 0, 6, b"abc").await.status, 202);
    assert_eq!(h.upload(&c, "a%20b.txt", 3, 6, b"def").await.status, 201);
    assert_eq!(h.scratch.listing(), ["a b.txt"]);
    let path = h.scratch.inbox().join("a b.txt");
    assert_eq!(std::fs::read(&path).unwrap(), b"abcdef");
    assert_eq!(h.upload(&c, "a%20b.txt", 0, 1, b"z").await.status, 201);
    assert_eq!(std::fs::read(&path).unwrap(), b"abcdef");
    assert_eq!(std::fs::read(h.scratch.inbox().join("a b (2).txt")).unwrap(), b"z");
    assert_eq!(h.portal.received(), 2);
    assert_eq!(h.upload(&c, "empty", 0, 0, b"").await.status, 201);
}

#[tokio::test]
async fn traversal_and_unsafe_names_are_rejected() {
    let (h, c) = approved().await;
    for name in [
        "..%2Fevil",
        "..%5Cevil",
        "%2Fetc%2Fpasswd",
        "C%3A%5Cevil",
        "sub%2Ffile",
        "..",
        "NUL",
        "a.txt%3Astream",
        "x%E2%80%AEgpj.exe",
        "%FF",
        "%zz",
        "trail.",
    ] {
        assert_eq!(h.upload(&c, name, 0, 1, b"x").await.status, 400, "{name}");
    }
    assert!(h.scratch.listing().is_empty());
    assert!(!h.scratch.0.join("evil").exists());
}

#[tokio::test]
async fn sequence_size_and_quota_are_enforced() {
    let h = harness_with(true, Duration::ZERO, |config, _| {
        config.max_upload_bytes = 10;
        config.max_upload_files = 2;
    });
    let (c, _) = h.settled().await;
    assert_eq!(h.upload(&c, "big", 0, 11, b"x").await.status, 413);
    assert_eq!(h.upload(&c, "a", 3, 6, b"def").await.status, 409);
    assert_eq!(h.upload(&c, "a", 0, 2, b"abc").await.status, 413);
    assert!(h.scratch.listing().is_empty());
    assert_eq!(h.upload(&c, "a", 0, 4, b"abcd").await.status, 201);
    assert_eq!(h.upload(&c, "b", 0, 4, b"abcd").await.status, 201);
    assert_eq!(h.upload(&c, "c", 0, 1, b"a").await.status, 413);
    assert_eq!(h.scratch.listing(), ["a", "b"]);
}

#[tokio::test]
async fn oversized_chunk_is_refused_before_reading() {
    let (h, c) = approved().await;
    let host = h.host();
    let head = format!(
        "PUT /api/upload HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nX-Lintel: 1\r\n\
         Cookie: {c}\r\nX-Lintel-Name: a\r\nX-Lintel-Offset: 0\r\nX-Lintel-Total: 9000000\r\n\
         Content-Length: 9000000\r\n\r\n"
    );
    assert_eq!(h.raw(head, b"").await.status, 413);
    assert!(h.scratch.listing().is_empty());
}

#[tokio::test]
async fn dropped_connection_leaves_no_file() {
    let (h, c) = approved().await;
    let host = h.host();
    let head = format!(
        "PUT /api/upload HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nX-Lintel: 1\r\n\
         Cookie: {c}\r\nX-Lintel-Name: a\r\nX-Lintel-Offset: 0\r\nX-Lintel-Total: 100\r\n\
         Content-Length: 100\r\n\r\nhalf"
    );
    let mut stream = h.connect(&rustls::version::TLS13).await.unwrap();
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();
    for _ in 0..200 {
        if !h.scratch.listing().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!h.scratch.listing().is_empty());
    drop(stream);
    for _ in 0..200 {
        if h.scratch.listing().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("partial file kept: {:?}", h.scratch.listing());
}

#[tokio::test]
async fn only_offered_files_download_as_attachments() {
    let data = vec![7u8; 300_000];
    let h = harness_with(true, Duration::ZERO, |config, scratch| {
        let offered = scratch.0.join("app é.html");
        std::fs::write(&offered, &data).unwrap();
        std::fs::write(scratch.0.join("secret"), b"no").unwrap();
        config.offered = vec![offered];
    });
    let (c, _) = h.settled().await;
    let cookies = [("Cookie", c.as_str())];
    let list = h.send("GET", "/api/files", &cookies, b"").await.text();
    let mut fields = list.trim().split(' ');
    let id = fields.next().unwrap();
    assert_eq!(fields.next(), Some("300000"));
    assert_eq!(fields.next(), Some("app%20%C3%A9.html"));
    let reply = h
        .send("GET", &format!("/api/files/{id}"), &cookies, b"")
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, data);
    assert_eq!(
        reply.header("content-type"),
        Some("application/octet-stream")
    );
    assert_eq!(reply.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(
        reply.header("content-disposition"),
        Some("attachment; filename*=UTF-8''app%20%C3%A9.html")
    );
    for path in ["/api/files/secret", "/api/files/..%2Fsecret", "/secret"] {
        assert_eq!(h.send("GET", path, &cookies, b"").await.status, 404);
    }
}

#[tokio::test]
async fn uploaded_files_are_never_served() {
    let (h, c) = approved().await;
    assert_eq!(h.upload(&c, "up.html", 0, 1, b"x").await.status, 201);
    let cookies = [("Cookie", c.as_str())];
    assert!(
        h.send("GET", "/api/files", &cookies, b"")
            .await
            .body
            .is_empty()
    );
    assert_eq!(h.send("GET", "/up.html", &cookies, b"").await.status, 404);
}
