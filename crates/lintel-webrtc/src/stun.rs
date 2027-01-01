//! The one question to a STUN server: how does this socket look from outside?
//! Only needed when the two sides are in different networks.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use lintel_crypto::Secret;
use tokio::net::UdpSocket;

/// Asked only after the user pressed Browser. It learns an address, nothing else.
pub const STUN_SERVER: &str = "stun.cloudflare.com:3478";

const MAGIC: u32 = 0x2112_A442;
const TRY: Duration = Duration::from_millis(300);
const TRIES: usize = 3;

type Id = [u8; 12];

fn request(id: &Id) -> [u8; 20] {
    let mut out = [0u8; 20];
    out[1] = 1; // Binding request, no attributes.
    out[4..8].copy_from_slice(&MAGIC.to_be_bytes());
    out[8..].copy_from_slice(id);
    out
}

/// The mapped address of a success answer to `id`.
fn answer(bytes: &[u8], id: &Id) -> Option<SocketAddr> {
    let (head, mut rest) = bytes.split_at_checked(20)?;
    if head[..2] != [1, 1] || head[4..8] != MAGIC.to_be_bytes() || head[8..] != id[..] {
        return None;
    }
    let mut pad = [0u8; 16];
    pad[..4].copy_from_slice(&MAGIC.to_be_bytes());
    pad[4..].copy_from_slice(id);
    while let Some((&[a, b, c, d], body)) = rest.split_first_chunk::<4>() {
        let (kind, len) = (u16::from_be_bytes([a, b]), usize::from(u16::from_be_bytes([c, d])));
        let value = body.get(..len)?;
        if kind == 0x0020 && len >= 8 {
            let port = u16::from_be_bytes([value[2], value[3]]) ^ (MAGIC >> 16) as u16;
            let plain = |i: usize| value[4 + i] ^ pad[i];
            let ip = match (value[1], len) {
                (1, 8) => IpAddr::V4(Ipv4Addr::from(std::array::from_fn::<u8, 4, _>(plain))),
                (2, 20) => IpAddr::V6(Ipv6Addr::from(std::array::from_fn::<u8, 16, _>(plain))),
                _ => return None,
            };
            return Some(SocketAddr::new(ip, port));
        }
        rest = body.get(len.next_multiple_of(4)..)?;
    }
    None
}

/// How `server` sees `socket`. `None` without an answer: the same network still works.
pub(crate) async fn public_address(socket: &UdpSocket, server: SocketAddr) -> Option<SocketAddr> {
    let random = Secret::<16>::random().ok()?;
    let id: Id = random.expose()[..12].try_into().ok()?;
    let mut buf = [0u8; 1500];
    for _ in 0..TRIES {
        // No route to it, as on a phone's tether without internet.
        socket.send_to(&request(&id), server).await.ok()?;
        let heard = tokio::time::timeout(TRY, async {
            loop {
                if let Ok((n, from)) = socket.recv_from(&mut buf).await
                    && from == server
                    && let Some(seen) = answer(&buf[..n], &id)
                {
                    return seen;
                }
            }
        });
        if let Ok(seen) = heard.await { return Some(seen); }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 5769, 2.2 and 2.3, cut down to the address.
    #[test]
    fn answers_of_both_families_are_read_and_others_are_not() {
        let id: Id = [0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae];
        let reply = |attr: &[u8]| {
            let mut out = vec![1, 1, 0, attr.len() as u8, 0x21, 0x12, 0xa4, 0x42];
            out.extend_from_slice(&id);
            out.extend_from_slice(attr);
            out
        };
        // An attribute of eleven bytes stands before it, padded to twelve.
        let v4 = reply(&[
            0x80, 0x22, 0, 11, b't', b'e', b's', b't', b' ', b'v', b'e', b'c', b't', b'o', b'r', b' ',
            0, 0x20, 0, 8, 0, 1, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43,
        ]);
        assert_eq!(answer(&v4, &id), Some("192.0.2.1:32853".parse().unwrap()));
        let v6 = reply(&[
            0, 0x20, 0, 20, 0, 2, 0xa1, 0x47, 0x01, 0x13, 0xa9, 0xfa, 0xa5, 0xd3, 0xf1, 0x79, 0xbc, 0x25, 0xf4, 0xb5,
            0xbe, 0xd2, 0xb9, 0xd9,
        ]);
        assert_eq!(answer(&v6, &id), Some("[2001:db8:1234:5678:11:2233:4455:6677]:32853".parse().unwrap()));
        assert_eq!(answer(&v4, &[0; 12]), None, "another question");
        for cut in 0..v4.len() { assert_eq!(answer(&v4[..cut], &id), None, "{cut}"); }
        assert_eq!(answer(&request(&id), &id), None);
    }

    #[tokio::test]
    async fn a_lost_question_is_asked_again_and_silence_ends() {
        let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let at = server.local_addr().unwrap();
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            let _lost = server.recv_from(&mut buf).await.unwrap();
            let (_, from) = server.recv_from(&mut buf).await.unwrap();
            let mut out = vec![1, 1, 0, 12, 0x21, 0x12, 0xa4, 0x42];
            out.extend_from_slice(&buf[8..20]);
            out.extend_from_slice(&[0, 0x20, 0, 8, 0, 1, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43]);
            server.send_to(&out, from).await.unwrap();
        });
        assert_eq!(public_address(&socket, at).await, Some("192.0.2.1:32853".parse().unwrap()));
        assert_eq!(public_address(&socket, at).await, None);
    }
}
