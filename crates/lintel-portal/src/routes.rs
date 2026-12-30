//! The whole capability surface of the portal.

mod sign_in;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hyper::body::Incoming;
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};

use crate::auth::{Approval, ApprovalGate, Auth, Refused};
use crate::download::{Offer, Offers, PortalBody};
use crate::headers::{self, percent_encode, single};
use crate::upload::{CHUNK_DEADLINE, Inbox, MAX_CHUNK, UploadError};
use sign_in::{approved, authenticate};

/// Changes whenever the PC offers other files; the page then asks for the list.
const OFFERS_HEADER: &str = "x-lintel-offers";
const INDEX: &str = include_str!("../assets/index.html");
const SCRIPT: &str = include_str!("../assets/app.js");
const LIGHT: &str = include_str!("../assets/light.js");
const STYLE: &str = include_str!("../assets/app.css");

pub(crate) struct Context {
    pub(crate) host: String,
    pub(crate) origin: String,
    pub(crate) auth: Auth,
    pub(crate) gate: Arc<dyn ApprovalGate>,
    pub(crate) approval_timeout: Duration,
    pub(crate) inbox: Inbox,
    pub(crate) offers: Offers,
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
        (&Method::GET, "/light.js") => asset("text/javascript; charset=utf-8", LIGHT),
        (&Method::GET, "/app.css") => asset("text/css; charset=utf-8", STYLE),
        (&Method::POST, "/api/auth") => authenticate(context, peer, request).await,
        (&Method::GET, "/api/status") => {
            let cookie = headers::session_cookie(request.headers());
            match context.auth.check(peer, cookie, Instant::now(), false) {
                Ok(Approval::Pending) => text(StatusCode::OK, "pending"),
                Ok(Approval::Approved) => {
                    let mut response = text(StatusCode::OK, "approved");
                    let turn = HeaderValue::from(context.offers.turn());
                    response.headers_mut().insert(OFFERS_HEADER, turn);
                    response
                }
                Ok(Approval::Denied) => text(StatusCode::OK, "denied"),
                Err(refusal) => refused(refusal),
            }
        }
        (&Method::GET, "/api/files") => match approved(&context, peer, &request) {
            Ok(()) => list(&context.offers.now()),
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

/// One `id size percent-encoded-name` line per offered file.
fn list(offers: &[Offer]) -> Reply {
    let lines: String = offers
        .iter()
        .map(|o| format!("{} {} {}\n", o.id, o.size, percent_encode(&o.name)))
        .collect();
    text(StatusCode::OK, lines)
}

async fn download(context: Arc<Context>, id: &str) -> Reply {
    let offers = context.offers.now();
    let Some(offer) = offers.iter().find(|o| o.id == id) else {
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
                UploadError::Busy | UploadError::Sequence => StatusCode::CONFLICT,
                UploadError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
                UploadError::Failed => StatusCode::INTERNAL_SERVER_ERROR,
            };
            text(status, "upload refused")
        }
    }
}
