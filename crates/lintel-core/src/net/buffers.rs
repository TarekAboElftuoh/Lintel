//! Kernel buffers for lanes that are faster than the usual ones allow for.

use std::sync::OnceLock;

use socket2::{Domain, SockRef, Socket, Type};

/// What a fast lane has under way at 100 MB/s and 20 ms, or a stall of a
/// receiver's disk that the sender should not notice.
const WANTED: usize = 2 << 20;

/// Which of the two buffers this system really grants at that size.
struct Grants {
    send: bool,
    receive: bool,
}

/// A fixed size ends the system's own tuning of that socket. Where the system
/// caps it lower, as phones may, that would be a loss: asked once, on a socket
/// that is thrown away.
fn grants() -> &'static Grants {
    static GRANTS: OnceLock<Grants> = OnceLock::new();
    GRANTS.get_or_init(|| {
        let Ok(probe) = Socket::new(Domain::IPV4, Type::STREAM, None) else {
            return Grants { send: false, receive: false };
        };
        // Linux reports twice what it grants: the other half is bookkeeping.
        let least = if cfg!(windows) { WANTED } else { 2 * WANTED };
        let _ = probe.set_send_buffer_size(WANTED);
        let _ = probe.set_recv_buffer_size(WANTED);
        Grants {
            send: probe.send_buffer_size().is_ok_and(|n| n >= least),
            receive: probe.recv_buffer_size().is_ok_and(|n| n >= least),
        }
    })
}

/// Call before `connect` or `listen`: the TCP window scale is settled there.
pub fn widen<'s, S>(socket: &'s S)
where
    SockRef<'s>: From<&'s S>,
{
    let (socket, grants) = (SockRef::from(socket), grants());
    if grants.send {
        let _ = socket.set_send_buffer_size(WANTED);
    }
    if grants.receive {
        let _ = socket.set_recv_buffer_size(WANTED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_never_ends_up_with_less_than_it_had() {
        let new = || Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        let (plain, wide) = (new(), new());
        widen(&wide);
        assert!(wide.send_buffer_size().unwrap() >= plain.send_buffer_size().unwrap());
        assert!(wide.recv_buffer_size().unwrap() >= plain.recv_buffer_size().unwrap());
    }
}
