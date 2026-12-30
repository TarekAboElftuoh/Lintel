//! Local-only sockets (protocol §10).
//!
//! Lexical address rules only: on-link and VPN-interface checks need the
//! platform's interface table and belong to the caller.

use std::net::{IpAddr, SocketAddr};

use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::{TcpListener, TcpSocket, TcpStream};

use crate::error::CoreError;

mod buffers;

pub use buffers::widen;

/// RFC1918, link-local, ULA (minus Tailscale) or loopback, after unmapping
/// `::ffff:0:0/96`.
pub fn is_local(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            v6.is_loopback()
                || (s[0] & 0xffc0) == 0xfe80
                || ((s[0] & 0xfe00) == 0xfc00 && s[..3] != [0xfd7a, 0x115c, 0xa1e0])
        }
    }
}

/// Local non-loopback unicast address (RFC1918, link-local, or non-Tailscale
/// ULA) after unmapping `::ffff:0:0/96`. Used for `PATHS` validation.
pub fn is_local_unicast(ip: IpAddr) -> bool {
    let canon = ip.to_canonical();
    !canon.is_loopback()
        && !canon.is_unspecified()
        && !canon.is_multicast()
        && match canon {
            IpAddr::V4(v4) => !v4.is_broadcast() && is_local(canon),
            IpAddr::V6(_) => is_local(canon),
        }
}

/// Listens on one local address, never `0.0.0.0` or `[::]`. On Windows the
/// port is exclusive, so no other process can take over its traffic.
pub fn listen(addr: SocketAddr) -> Result<TcpListener, CoreError> {
    if !is_local(addr.ip()) {
        return Err(CoreError::NotLocal);
    }
    let socket = Socket::new(Domain::for_address(addr), Type::STREAM, Some(Protocol::TCP))?;
    #[cfg(windows)]
    socket.set_exclusive_address(true)?;
    // Before listening: accepted sockets inherit it, and so does the TCP window.
    widen(&socket);
    socket.bind(&addr.into())?;
    socket.listen(16)?;
    socket.set_nonblocking(true)?;
    Ok(TcpListener::from_std(socket.into())?)
}

/// Next connection from a local address; others are dropped unanswered.
pub async fn accept(listener: &TcpListener) -> Result<(TcpStream, SocketAddr), CoreError> {
    loop {
        let (stream, peer) = listener.accept().await?;
        if is_local(peer.ip()) {
            stream.set_nodelay(true)?;
            return Ok((stream, peer));
        }
    }
}

/// A socket of the right family for `dest`, with room for a fast lane.
pub fn tcp_socket(dest: SocketAddr) -> Result<TcpSocket, CoreError> {
    let socket = match dest {
        SocketAddr::V4(_) => TcpSocket::new_v4()?,
        SocketAddr::V6(_) => TcpSocket::new_v6()?,
    };
    widen(&socket);
    Ok(socket)
}

pub async fn connect(addr: SocketAddr) -> Result<TcpStream, CoreError> {
    if !is_local(addr.ip()) {
        return Err(CoreError::NotLocal);
    }
    let socket = tcp_socket(addr)?;
    let stream = socket.connect(addr).await?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

/// Binds a lane's own local source address before connecting (protocol §10).
pub async fn connect_from(source: IpAddr, dest: SocketAddr) -> Result<TcpStream, CoreError> {
    if !is_local(source) || !is_local(dest.ip()) || source.is_ipv4() != dest.is_ipv4() {
        return Err(CoreError::NotLocal);
    }
    let socket = tcp_socket(dest)?;
    socket.bind(SocketAddr::new(source, 0))?;
    let stream = socket.connect(dest).await?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_only_rule() {
        for ok in [
            "127.0.0.1",
            "192.168.1.5",
            "169.254.2.2",
            "::ffff:10.0.0.1",
            "fe80::1",
        ] {
            assert!(is_local(ok.parse().unwrap()), "{ok}");
        }
        for bad in [
            "0.0.0.0",
            "::",
            "8.8.8.8",
            "100.64.0.1",
            "::ffff:8.8.8.8",
            "255.255.255.255",
            "224.0.0.1",
            "fd7a:115c:a1e0::1",
        ] {
            assert!(!is_local(bad.parse().unwrap()), "{bad}");
        }
    }
}
