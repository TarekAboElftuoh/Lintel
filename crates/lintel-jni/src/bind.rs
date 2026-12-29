//! Per-socket network binding on Android (`android_setsocknetwork`, API 23+)
//! and local source-address binding, without touching process-wide routing.

use std::net::{IpAddr, SocketAddr};

use lintel_core::CoreError;
use lintel_core::net::is_local;
use tokio::net::{TcpSocket, TcpStream};

#[cfg(target_os = "android")]
#[link(name = "android")]
unsafe extern "C" {
    fn android_setsocknetwork(network: u64, fd: std::ffi::c_int) -> std::ffi::c_int;
}

/// Connects to a local `dest`, binding the socket to Android `net_handle`
/// (when non-zero, equivalent to `Network.bindSocket`) and/or `source` IP.
pub async fn connect_bound(
    source: Option<IpAddr>,
    net_handle: u64,
    dest: SocketAddr,
) -> Result<TcpStream, CoreError> {
    if !is_local(dest.ip()) {
        return Err(CoreError::NotLocal);
    }
    if let Some(src) = source
        && (!is_local(src) || src.is_ipv4() != dest.is_ipv4())
    {
        return Err(CoreError::NotLocal);
    }
    let socket = match dest {
        SocketAddr::V4(_) => TcpSocket::new_v4()?,
        SocketAddr::V6(_) => TcpSocket::new_v6()?,
    };
    #[cfg(target_os = "android")]
    if net_handle != 0 {
        use std::os::fd::AsRawFd;
        // SAFETY: `socket` owns a valid open TCP descriptor; `net_handle` is
        // passed straight from `Network.getNetworkHandle()` (NDK API 23+).
        let rc = unsafe { android_setsocknetwork(net_handle, socket.as_raw_fd()) };
        if rc != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = net_handle;
    if let Some(src) = source {
        socket.bind(SocketAddr::new(src, 0))?;
    }
    let stream = socket.connect(dest).await?;
    stream.set_nodelay(true)?;
    Ok(stream)
}
