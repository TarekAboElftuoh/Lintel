//! From the code on the PC's screen to a session that its user has allowed.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use hyper::header::{self, HeaderValue};
use hyper::{Request, StatusCode};

use super::{Context, Reply, refused, text};
use crate::auth::Approval;
use crate::headers::{self, COOKIE_NAME};
use crate::upload::READ_TIMEOUT;

/// Nothing below `/api/files` or `/api/upload` runs without the PC's yes.
#[allow(clippy::result_large_err)]
pub(super) fn approved(context: &Context, peer: SocketAddr, request: &Request<Incoming>) -> Result<(), Reply> {
    let cookie = headers::session_cookie(request.headers());
    match context.auth.check(peer, cookie, Instant::now(), true) {
        Ok(Approval::Approved) => Ok(()),
        Ok(_) => Err(text(StatusCode::FORBIDDEN, "not approved")),
        Err(refusal) => Err(refused(refusal)),
    }
}

pub(super) async fn authenticate(
    context: Arc<Context>,
    peer: SocketAddr,
    request: Request<Incoming>,
) -> Reply {
    let body = Limited::new(request.into_body(), 64).collect();
    let Ok(Ok(body)) = tokio::time::timeout(READ_TIMEOUT, body).await else {
        return text(StatusCode::BAD_REQUEST, "bad body");
    };
    let token = zeroize::Zeroizing::new(body.to_bytes().to_vec());
    let cookie = match context.auth.exchange(peer, &token, Instant::now()) {
        Ok(cookie) => cookie,
        Err(refusal) => return refused(refusal),
    };
    let parts = [
        COOKIE_NAME,
        "=",
        cookie.as_str(),
        "; Secure; HttpOnly; SameSite=Strict; Path=/",
    ];
    let length = parts.iter().map(|p| p.len()).sum();
    let mut value = zeroize::Zeroizing::new(String::with_capacity(length));
    parts.iter().for_each(|p| value.push_str(p));
    let Ok(mut value) = HeaderValue::from_str(&value) else {
        return text(StatusCode::INTERNAL_SERVER_ERROR, "error");
    };
    value.set_sensitive(true);
    ask_owner(context, peer);
    let mut response = text(StatusCode::OK, "pending");
    response.headers_mut().insert(header::SET_COOKIE, value);
    response
}

/// Asks in the background; silence, failure or a late answer all deny.
fn ask_owner(context: Arc<Context>, peer: SocketAddr) {
    let gate = Arc::clone(&context.gate);
    let question = tokio::task::spawn_blocking(move || gate.allow_browser(peer.ip()));
    tokio::spawn(async move {
        let answer = tokio::time::timeout(context.approval_timeout, question).await;
        let allowed = matches!(answer, Ok(Ok(true)));
        context.auth.decide(allowed, Instant::now());
    });
}
