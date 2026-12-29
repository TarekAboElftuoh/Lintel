//! Non-Windows builds have no RFCOMM: nothing listens and nothing dials.

use std::time::Duration;

use socket2::Socket;

use super::io;

pub(crate) struct Server(Socket);
impl std::ops::Deref for Server {
    type Target = Socket;
    fn deref(&self) -> &Socket {
        &self.0
    }
}
pub(crate) fn server() -> io::Result<Server> {
    Err(io::ErrorKind::Unsupported.into())
}
pub(crate) fn connect(_: u64) -> io::Result<Socket> {
    Err(io::ErrorKind::Unsupported.into())
}
pub(crate) fn paired_devices() -> Vec<u64> {
    Vec::new()
}
pub(crate) fn wait_readable(_: &Socket, _: Duration) -> io::Result<bool> {
    Ok(true)
}
