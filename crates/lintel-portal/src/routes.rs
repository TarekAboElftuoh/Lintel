//! The whole capability surface of the portal.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};

use crate::auth::{Approval, ApprovalGate, Auth, Refused};
use crate::download::{Offer, PortalBody};
use crate::headers::{self, COOKIE_NAME, percent_encode, single};
use crate::upload::{CHUNK_DEADLINE, Inbox, MAX_CHUNK, READ_TIMEOUT, UploadError};

const INDEX: &str = include_str!("../assets/index.html");
const SCRIPT: &str = include_str!("../assets/app.js");
const STYLE: &str = include_str!("../assets/app.css");

pub(crate) struct Context {
    pub(crate) host: String,
    pub(crate) origin: String,
    pub(crate) auth: Auth,
    pub(crate) gate: Arc<dyn ApprovalGate>,
    pub(crate) approval_timeout: Duration,
    pub(crate) inbox: Inbox,
    pub(crate) offers: Vec<Offer>,
}

type Reply = Response<PortalBody>;

fn reply(status: StatusCode, kind: &'static str, body: PortalBody) -> Reply {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    response
}

fn text(status: StatusCode, body: impl Into<bytes::Bytes>) -> Reply {
    reply(status, "text/plain; charset=utf-8", PortalBody::full(body))
}

fn refused(refusal: Refused) -> Reply {
    match refusal {
        Refused::Unauthorized => text(StatusCode::UNAUTHORIZED, "unauthorized"),
        Refused::Backoff(wait) => {
            let mut response = text(StatusCode::TOO_MANY_REQUESTS, "wait");
            let seconds = HeaderValue::from(wait.as_secs().max(1));
            response.headers_mut().insert(header::RETRY_AFTER, seconds);
            response
        }
    }
}

pub(crate) async fn handle(
    context: Arc<Context>,
    peer: SocketAddr,
    request: Request<Incoming>,
) -> Reply {
    let keep_alive_route =
        request.uri().path().starts_with("/api/") && request.uri().path() != "/api/auth";
    let mut response = route(Arc::clone(&context), peer, request).await;
    headers::harden(response.headers_mut());
    let approved_peer = context.auth.approved_ip(Instant::now()) == Some(peer.ip());
    if !keep_alive_route || !approved_peer || !response.status().is_success() {
        let close = HeaderValue::from_static("close");
        response.headers_mut().insert(header::CONNECTION, close);
    }
    response
}

async fn route(context: Arc<Context>, peer: SocketAddr, request: Request<Incoming>) -> Reply {
    if !headers::host_ok(request.headers(), request.uri(), &context.host) {
        return text(StatusCode::MISDIRECTED_REQUEST, "wrong host");
    }
    if !headers::origin_ok(request.method(), request.headers(), &context.origin) {
        return text(StatusCode::FORBIDDEN, "wrong origin");
    }
    // Secrets never travel in a URL, so no route takes a query.
    if request.uri().query().is_some() {
        return text(StatusCode::BAD_REQUEST, "no query allowed");
    }
    let path = request.uri().path().to_owned();
    let asset = |kind, body| reply(StatusCode::OK, kind, PortalBody::full(body));
    match (request.method(), path.as_str()) {
        (&Method::GET, "/") => asset("text/html; charset=utf-8", INDEX),
        (&Method::GET, "/app.js") => asset("text/javascript; charset=utf-8", SCRIPT),
        (&Method::GET, "/app.css") => asset("text/css; charset=utf-8", STYLE),
        (&Method::POST, "/api/auth") => authenticate(context, peer, request).await,
        (&Method::GET, "/api/status") => {
            let cookie = headers::session_cookie(request.headers());
            match context.auth.check(peer, cookie, Instant::now(), false) {
                Ok(Approval::Pending) => text(StatusCode::OK, "pending"),
                Ok(Approval::Approved) => text(StatusCode::OK, "approved"),
                Ok(Approval::Denied) => text(StatusCode::OK, "denied"),
                Err(refusal) => refused(refusal),
            }
        }
        (&Method::GET, "/api/files") => match approved(&context, peer, &request) {
            Ok(()) => list(&context.offers),
            Err(response) => response,
        },
        (&Method::GET, _) if path.starts_with("/api/files/") => {
            match approved(&context, peer, &request) {
                Ok(()) => download(context, &path["/api/files/".len()..]).await,
                Err(response) => response,
            }
        }
        (&Method::PUT, "/api/upload") => match approved(&context, peer, &request) {
            Ok(()) => upload(&context, request).await,
            Err(response) => response,
        },
        _ => text(StatusCode::NOT_FOUND, "not found"),
    }
}

/// Nothing below `/api/files` or `/api/upload` runs without the PC's yes.
#[allow(clippy::result_large_err)]
fn approved(context: &Context, peer: SocketAddr, request: &Request<Incoming>) -> Result<(), Reply> {
    let cookie = headers::session_cookie(request.headers());
    match context.auth.check(peer, cookie, Instant::now(), true) {
        Ok(Approval::Approved) => Ok(()),
        Ok(_) => Err(text(StatusCode::FORBIDDEN, "not approved")),
        Err(refusal) => Err(refused(refusal)),
    }
}

async fn authenticate(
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

/// One `id size percent-encoded-name` line per offered file.
fn list(offers: &[Offer]) -> Reply {
    let lines: String = offers
        .iter()
        .map(|o| format!("{} {} {}\n", o.id, o.size, percent_encode(&o.name)))
        .collect();
    text(StatusCode::OK, lines)
}

async fn download(context: Arc<Context>, id: &str) -> Reply {
    let Some(offer) = context.offers.iter().find(|o| o.id == id) else {
        return text(StatusCode::NOT_FOUND, "not found");
    };
    let session = Arc::clone(&context);
    let progress = move |now| session.auth.keep_alive(now);
    let Some((body, length)) = PortalBody::file(offer, progress).await else {
        return text(StatusCode::NOT_FOUND, "not available");
    };
    let disposition = format!(
        "attachment; filename*=UTF-8''{}",
        percent_encode(&offer.name)
    );
    let Ok(disposition) = HeaderValue::from_str(&disposition) else {
        return text(StatusCode::INTERNAL_SERVER_ERROR, "error");
    };
    let mut response = reply(StatusCode::OK, "application/octet-stream", body);
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    response
}

async fn upload(context: &Context, request: Request<Incoming>) -> Reply {
    let headers = request.headers();
    let number = |name| single(headers, name).and_then(|v| v.parse::<u64>().ok());
    let (Some(name), Some(offset), Some(total)) = (
        single(headers, "x-lintel-name").map(str::to_owned),
        number("x-lintel-offset"),
        number("x-lintel-total"),
    ) else {
        return text(StatusCode::BAD_REQUEST, "missing upload headers");
    };
    if number("content-length").is_some_and(|n| n > MAX_CHUNK) {
        return text(StatusCode::PAYLOAD_TOO_LARGE, "chunk too large");
    }
    let Some(remaining) = context.auth.remaining_hard_cap(Instant::now()) else {
        return text(StatusCode::UNAUTHORIZED, "unauthorized");
    };
    let deadline = CHUNK_DEADLINE.min(remaining);
    let body = request.into_body();
    let chunk = context
        .inbox
        .chunk(&name, offset, total, body, || {
            context.auth.keep_alive(Instant::now())
        });
    // Dropping the future discards the partial file.
    let Ok(result) = tokio::time::timeout(deadline, chunk).await else {
        return text(StatusCode::REQUEST_TIMEOUT, "upload too slow");
    };
    match result {
        Ok(true) => text(StatusCode::CREATED, "stored"),
        Ok(false) => text(StatusCode::ACCEPTED, "more"),
        Err(error) => {
            let status = match error {
                UploadError::BadName => StatusCode::BAD_REQUEST,
                UploadError::Expired => StatusCode::UNAUTHORIZED,
                UploadError::Exists | UploadError::Busy | UploadError::Sequence => {
                    StatusCode::CONFLICT
                }
                UploadError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
                UploadError::Failed => StatusCode::INTERNAL_SERVER_ERROR,
            };
            text(status, "upload refused")
        }
    }
}
