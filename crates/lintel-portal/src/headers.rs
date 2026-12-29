//! Anti-rebinding and anti-CSRF checks, and the headers on every response.

use hyper::header::{self, HeaderMap, HeaderName, HeaderValue};
use hyper::http::uri::Scheme;
use hyper::{Method, Uri};

pub(crate) const COOKIE_NAME: &str = "__Host-lintel";
/// A custom header no cross-origin form can send.
pub(crate) const CSRF_HEADER: &str = "x-lintel";

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
    img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; \
    base-uri 'none'; form-action 'none'";

/// The only value of a header that appears exactly once.
pub(crate) fn single(headers: &HeaderMap, name: impl AsRef<str>) -> Option<&str> {
    let mut values = headers.get_all(name.as_ref()).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok()
}

/// `Host`, and any absolute-form target, must name exactly the bound address.
pub(crate) fn host_ok(headers: &HeaderMap, uri: &Uri, host: &str) -> bool {
    single(headers, header::HOST) == Some(host)
        && uri.authority().is_none_or(|a| a.as_str() == host)
        && uri.scheme().is_none_or(|s| *s == Scheme::HTTPS)
}

/// Changing methods need our `Origin` and the custom header. A read may omit
/// `Origin` but may not carry a foreign one.
pub(crate) fn origin_ok(method: &Method, headers: &HeaderMap, origin: &str) -> bool {
    let ours = single(headers, header::ORIGIN) == Some(origin);
    if matches!(*method, Method::GET | Method::HEAD) {
        ours || !headers.contains_key(header::ORIGIN)
    } else {
        ours && single(headers, CSRF_HEADER) == Some("1")
    }
}

/// The session cookie, if it is sent exactly once.
pub(crate) fn session_cookie(headers: &HeaderMap) -> Option<&str> {
    let mut found = None;
    for value in headers.get_all(header::COOKIE) {
        for pair in value.to_str().ok()?.split(';') {
            if let Some((name, value)) = pair.trim().split_once('=')
                && name == COOKIE_NAME
                && found.replace(value).is_some()
            {
                return None;
            }
        }
    }
    found
}

/// Applied to every response, errors included. No HSTS: it would remove the
/// browser's click-through for our self-signed certificate.
pub(crate) fn harden(headers: &mut HeaderMap) {
    for (name, value) in [
        ("content-security-policy", CSP),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("cross-origin-resource-policy", "same-origin"),
        ("cross-origin-opener-policy", "same-origin"),
        ("cache-control", "no-store"),
    ] {
        headers.insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
}

/// RFC 3986 unreserved bytes stay; everything else becomes `%XX`.
pub(crate) fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Strict decoding: a bad escape or non-UTF-8 result is refused.
pub(crate) fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut out = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            out.push(u8::try_from(high << 4 | low).ok()?);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}
