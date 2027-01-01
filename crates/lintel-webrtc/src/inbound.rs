//! What comes in: datagrams of several sockets, and bytes that wait for the core.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::io;
use std::net::SocketAddr;
use std::task::Poll;

use tokio::io::ReadBuf;
use tokio::net::UdpSocket;

/// The next datagram of any socket: which one, its length and its sender. Starts after `last`,
/// so that a busy one cannot starve the others.
pub(crate) async fn receive(sockets: &[UdpSocket], last: usize, buf: &mut [u8]) -> (usize, io::Result<(usize, SocketAddr)>) {
    poll_fn(|cx| {
        for step in 1..=sockets.len() {
            let at = (last + step) % sockets.len();
            let mut into = ReadBuf::new(buf);
            if let Poll::Ready(got) = sockets[at].poll_recv_from(cx, &mut into) {
                let len = into.filled().len();
                return Poll::Ready((at, got.map(|from| (len, from))));
            }
        }
        Poll::Pending
    })
    .await
}

/// Bytes from the other side that the core has not taken yet.
#[derive(Default)]
pub(crate) struct Waiting {
    parts: VecDeque<Vec<u8>>,
    sent: usize,
    pub size: usize,
}

impl Waiting {
    pub fn push(&mut self, part: Vec<u8>) { self.size += part.len(); self.parts.push_back(part); }
    pub fn front(&self) -> &[u8] { self.parts.front().map_or(&[], |p| &p[self.sent..]) }
    pub fn took(&mut self, n: usize) {
        (self.sent, self.size) = (self.sent + n, self.size - n);
        if self.front().is_empty() { self.parts.pop_front(); self.sent = 0; }
    }
}
