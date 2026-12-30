//! The USB cable through `adb`. The PC's adb server reaches an abstract Unix
//! socket of this app; nothing else may. The kernel says who connected, so
//! other apps are dropped before they can say a word, and no failure of theirs
//! counts. What `adbd` brings still has to pass the full Noise handshake.

use crate::context::Context;

/// Longest name of an abstract socket, well under the kernel's 107 bytes.
const MAX: usize = 100;

/// A package name with a suffix: letters, digits, dots and underscores.
pub fn valid_name(name: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_');
    !name.is_empty() && name.len() <= MAX && name.bytes().all(plain)
}

/// Only `adbd` runs as one of these: root, or the shell user.
#[cfg_attr(not(any(target_os = "android", target_os = "linux")), allow(dead_code))]
fn is_adbd(uid: u32) -> bool {
    matches!(uid, 0 | 2000)
}

#[cfg(any(target_os = "android", target_os = "linux"))]
mod socket {
    #[cfg(target_os = "android")]
    use std::os::android::net::SocketAddrExt;
    #[cfg(target_os = "linux")]
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixListener as StdListener};
    use std::time::Duration;

    use lintel_crypto::limits::MAX_HANDSHAKES;
    use lintel_proto::TransportChannel;
    use socket2::SockRef;
    use tokio::net::UnixListener;
    use tokio::task::JoinSet;

    use super::is_adbd;
    use crate::context::{Context, Done};

    /// The session before this one lets go of the name a moment after it ends.
    const FIRST_WAIT: Duration = Duration::from_millis(200);
    const LAST_WAIT: Duration = Duration::from_secs(10);

    /// What `adbd` finds waiting goes over the cable in one piece, and then it
    /// waits for an answer. The kernel's usual 224 KiB keeps the cable idle a
    /// quarter of the time (measured: 28 of 37 MB/s).
    const SEND_BUFFER: usize = 1 << 20;

    fn bind(name: &str) -> std::io::Result<UnixListener> {
        let listener = StdListener::bind_addr(&SocketAddr::from_abstract_name(name)?)?;
        listener.set_nonblocking(true)?;
        UnixListener::from_std(listener)
    }

    pub async fn serve(this: Context, request: u32, name: String) {
        let mut wait = FIRST_WAIT;
        let listener = loop {
            match bind(&name) {
                Ok(listener) => break listener,
                Err(_) => tokio::time::sleep(wait).await,
            }
            wait = (wait * 2).min(LAST_WAIT);
        };
        let mut handshakes = JoinSet::new();
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else {
                        tokio::time::sleep(FIRST_WAIT).await;
                        continue;
                    };
                    let trusted = stream.peer_cred().is_ok_and(|who| is_adbd(who.uid()));
                    if !trusted || handshakes.len() >= MAX_HANDSHAKES {
                        continue;
                    }
                    let _ = SockRef::from(&stream).set_send_buffer_size(SEND_BUFFER);
                    let this = this.clone();
                    handshakes.spawn(async move {
                        let io = Box::new(stream);
                        let done = this.handshake(request, TransportChannel::Usb, io, false).await;
                        // The PC also connects only to see whether this app is open.
                        if let Ok(Done::Link(link)) = done {
                            this.bond(request, *link, None).await;
                        }
                    });
                }
                Some(_) = handshakes.join_next() => {}
            }
        }
    }
}

impl Context {
    #[cfg(any(target_os = "android", target_os = "linux"))]
    pub async fn listen_usb(self, request: u32, name: String) {
        socket::serve(self, request, name).await;
    }

    #[cfg(not(any(target_os = "android", target_os = "linux")))]
    pub async fn listen_usb(self, request: u32, _name: String) {
        self.report(crate::events::Notice::RequestFailed(request));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_adbd_and_plain_names() {
        assert!(is_adbd(0) && is_adbd(2000));
        assert!(!is_adbd(10_345) && !is_adbd(1000));
        assert!(valid_name("online.ta13.lintel.usb"));
        for bad in ["", "a b", "a/b", "a\0b", "ا", &"x".repeat(101)] {
            assert!(!valid_name(bad), "{bad}");
        }
    }
}
