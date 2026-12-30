//! Lintel offline web portal: the reduced-capability door for browsers.
//!
//! TLS 1.3 only, one approved local IP, a single-use URL-fragment token, and a
//! PC-side approval before anything can be uploaded or downloaded. It reaches
//! the upload inbox and the files explicitly offered, and nothing else.
#![forbid(unsafe_code)]

mod auth;
mod bind;
mod conn;
mod download;
mod headers;
mod http;
mod landing;
mod routes;
mod tls;
mod upload;

pub use auth::ApprovalGate;
pub use bind::is_local_bind_ip;
pub use http::{Portal, PortalConfig};
pub use tls::PortalTls;

#[derive(Debug, thiserror::Error)]
pub enum PortalError {
    #[error("address is not an eligible local network address")]
    AddressNotLocal,
    #[error("offered item is not a regular file with a Unicode name")]
    BadOffer,
    #[error("system random generator failed")]
    Random,
    #[error("certificate generation failed")]
    Certificate(#[from] rcgen::Error),
    #[error("TLS setup failed")]
    Tls(#[from] rustls::Error),
    #[error("network or file error")]
    Io(#[from] std::io::Error),
}

#[cfg(test)]
mod tests;
