//! Which address and port the page gets.

use std::net::{IpAddr, SocketAddr};

use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::TcpListener;

/// RFC 1918, IPv4 link-local or IPv6 unique-local. IPv6 link-local is refused:
/// a browser URL cannot carry its zone.
pub fn is_local_bind_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_unique_local(),
    }
}

/// Always the same where it is free: people type it, and may have typed it before.
const PORT: u16 = 8443;

pub(crate) fn listen(ip: IpAddr) -> std::io::Result<TcpListener> {
    // Two test runs side by side must not meet.
    let usual = if ip.is_loopback() { 0 } else { PORT };
    listen_at(SocketAddr::new(ip, usual)).or_else(|_| listen_at(SocketAddr::new(ip, 0)))
}

/// Binds exclusively. `SO_REUSEADDR` is never set.
fn listen_at(address: SocketAddr) -> std::io::Result<TcpListener> {
    let socket = Socket::new(
        Domain::for_address(address),
        Type::STREAM,
        Some(Protocol::TCP),
    )?;
    #[cfg(windows)]
    socket.set_exclusive_address(true)?;
    socket.bind(&address.into())?;
    socket.listen(16)?;
    socket.set_nonblocking(true)?;
    TcpListener::from_std(socket.into())
}
