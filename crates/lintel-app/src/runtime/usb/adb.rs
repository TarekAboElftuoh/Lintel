//! The little of the ADB server protocol that the USB lane needs
//! (`127.0.0.1:5037` only). It talks to a server that already runs and NEVER
//! starts or downloads `adb.exe`.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;

pub const ADB_ADDR: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 5037));
const CONNECT_TIMEOUT: Duration = Duration::from_millis(400);
/// A phone that sleeps takes a moment to answer.
const TUNNEL_TIMEOUT: Duration = Duration::from_secs(2);
/// How often a server that is not there is looked for.
const NO_SERVER: Duration = Duration::from_secs(5);
const MAX_PAYLOAD: usize = 16 * 1024;

fn invalid(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// A request: four hex digits of length, then the text.
fn encode(cmd: &str) -> io::Result<Vec<u8>> {
    if cmd.is_empty() || cmd.len() > 0xFFFF {
        return Err(invalid("adb command length"));
    }
    Ok(format!("{:04x}{cmd}", cmd.len()).into_bytes())
}

/// Serials of the devices that are ready, from a `host:devices` list. Phones on
/// `adb connect` (`ip:port`, mDNS) come over the network, not over the cable.
pub fn parse_devices(body: &str) -> Vec<String> {
    let ready = |line: &str| {
        let (serial, state) = line.split_once('\t')?;
        (state == "device" && valid_serial(serial) && on_cable(serial)).then(|| serial.to_string())
    };
    body.lines().filter_map(ready).collect()
}

fn valid_serial(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_graphic())
}

fn on_cable(serial: &str) -> bool {
    !serial.contains(':') && !serial.contains("._tcp") && !serial.starts_with("emulator-")
}

async fn read_payload(stream: &mut TcpStream) -> io::Result<String> {
    let mut hex = [0u8; 4];
    stream.read_exact(&mut hex).await?;
    let hex = std::str::from_utf8(&hex).map_err(|_| invalid("adb length"))?;
    let len = usize::from_str_radix(hex, 16).map_err(|_| invalid("adb length"))?;
    if len > MAX_PAYLOAD {
        return Err(invalid("adb payload too large"));
    }
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await?;
    String::from_utf8(body).map_err(|_| invalid("adb text"))
}

async fn ask(stream: &mut TcpStream, cmd: &str) -> io::Result<()> {
    stream.write_all(&encode(cmd)?).await?;
    let mut status = [0u8; 4];
    stream.read_exact(&mut status).await?;
    match &status {
        b"OKAY" => Ok(()),
        b"FAIL" => Err(io::Error::other(read_payload(stream).await.unwrap_or_default())),
        _ => Err(invalid("adb status")),
    }
}

async fn connect(addr: SocketAddr) -> io::Result<TcpStream> {
    if !addr.ip().is_loopback() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "ADB must be on loopback"));
    }
    let stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr)).await??;
    // Records are written whole: waiting for more would only add delay.
    stream.set_nodelay(true)?;
    Ok(stream)
}

/// A byte stream to `service` on the phone: `localabstract:NAME` or `tcp:PORT`.
pub async fn tunnel(addr: SocketAddr, serial: &str, service: &str) -> io::Result<TcpStream> {
    if !valid_serial(serial) || !service.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(invalid("adb target"));
    }
    let mut stream = connect(addr).await?;
    tokio::time::timeout(TUNNEL_TIMEOUT, async {
        ask(&mut stream, &format!("host:transport:{serial}")).await?;
        ask(&mut stream, service).await
    })
    .await??;
    Ok(stream)
}

/// Keeps `phones` up to date. The server sends the list again on every change,
/// so a cable that is plugged in is known at once and nothing is polled.
pub async fn follow(addr: SocketAddr, phones: watch::Sender<Vec<String>>) {
    let set = |now: Vec<String>| {
        phones.send_if_modified(|old| {
            let changed = *old != now;
            *old = now;
            changed
        })
    };
    while !phones.is_closed() {
        if let Ok(mut stream) = connect(addr).await
            && ask(&mut stream, "host:track-devices").await.is_ok()
        {
            while let Ok(list) = read_payload(&mut stream).await {
                set(parse_devices(&list));
            }
        }
        set(Vec::new());
        tokio::time::sleep(NO_SERVER).await;
    }
}
