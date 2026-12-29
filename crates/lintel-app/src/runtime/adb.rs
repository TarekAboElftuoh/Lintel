//! Optional local ADB smartsocket probe (`127.0.0.1:5037` ONLY).
//!
//! Strictly passive: connects only when an ADB server is already running on
//! loopback, NEVER spawns or downloads `adb.exe`, and layers full Noise `IK`
//! encryption over any forwarded device socket (`TransportChannel::Usb`).

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use lintel_core::connect::dial_ik;
use lintel_core::error::CoreError;
use lintel_core::transport::SecureLink;
use lintel_proto::TransportChannel;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

use crate::runtime::pairing::PairingContext;

pub const ADB_ADDR: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 5037));
const PROBE_TIMEOUT: Duration = Duration::from_millis(400);
const PROBE_INTERVAL: Duration = Duration::from_secs(5);
const MAX_PAYLOAD: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
}

/// Encodes an ADB smartsocket request (`4-char lowercase hex length` + ASCII payload).
pub fn encode_adb_request(cmd: &str) -> io::Result<Vec<u8>> {
    if cmd.is_empty() || cmd.len() > 0xFFFF {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid adb command length"));
    }
    let mut out = Vec::with_capacity(4 + cmd.len());
    out.extend_from_slice(format!("{:04x}", cmd.len()).as_bytes());
    out.extend_from_slice(cmd.as_bytes());
    Ok(out)
}

/// Parses `host:devices` payload lines, returning only online (`device`) serials.
pub fn parse_adb_devices(body: &str) -> Vec<AdbDevice> {
    body.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            let state = parts.next()?;
            if state == "device" && valid_serial(serial) {
                Some(AdbDevice { serial: serial.to_string() })
            } else {
                None
            }
        })
        .collect()
}

fn valid_serial(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_graphic())
}

fn require_loopback(addr: SocketAddr) -> io::Result<()> {
    if addr.ip().is_loopback() {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::PermissionDenied, "ADB must use loopback"))
    }
}

async fn read_hex_payload(stream: &mut TcpStream) -> io::Result<String> {
    let mut hdr = [0u8; 4];
    stream.read_exact(&mut hdr).await?;
    let hex_str = std::str::from_utf8(&hdr)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-utf8 adb length"))?;
    let len = usize::from_str_radix(hex_str, 16)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad adb hex length"))?;
    if len > MAX_PAYLOAD {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "adb payload too large"));
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).await?;
    String::from_utf8(buf).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-utf8 adb body"))
}

async fn read_status(stream: &mut TcpStream) -> io::Result<()> {
    let mut status = [0u8; 4];
    stream.read_exact(&mut status).await?;
    match &status {
        b"OKAY" => Ok(()),
        b"FAIL" => {
            let msg = read_hex_payload(stream).await.unwrap_or_else(|_| "adb failure".into());
            Err(io::Error::other(msg))
        }
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "unexpected adb status")),
    }
}

async fn send_cmd(stream: &mut TcpStream, cmd: &str) -> io::Result<()> {
    let req = encode_adb_request(cmd)?;
    stream.write_all(&req).await?;
    stream.flush().await?;
    read_status(stream).await
}

/// Probes an already-running local ADB server at `addr` (strictly loopback).
/// Returns an empty list if no ADB server is listening.
pub async fn probe_devices_at(addr: SocketAddr) -> io::Result<Vec<AdbDevice>> {
    require_loopback(addr)?;
    let Ok(Ok(mut stream)) = tokio::time::timeout(PROBE_TIMEOUT, TcpStream::connect(addr)).await else {
        return Ok(Vec::new());
    };
    tokio::time::timeout(PROBE_TIMEOUT, async {
        send_cmd(&mut stream, "host:devices").await?;
        let body = read_hex_payload(&mut stream).await?;
        Ok(parse_adb_devices(&body))
    })
    .await
    .unwrap_or_else(|_| Ok(Vec::new()))
}

/// Probes `127.0.0.1:5037` without spawning `adb.exe`.
pub async fn probe_devices() -> io::Result<Vec<AdbDevice>> {
    probe_devices_at(ADB_ADDR).await
}

/// Opens a raw TCP tunnel through the local ADB server to `remote_port` on `serial`.
pub async fn open_device_tunnel(
    adb_addr: SocketAddr,
    serial: &str,
    remote_port: u16,
) -> io::Result<TcpStream> {
    require_loopback(adb_addr)?;
    if !valid_serial(serial) || remote_port == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid adb target"));
    }
    let mut stream = tokio::time::timeout(PROBE_TIMEOUT, TcpStream::connect(adb_addr))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "adb connect timeout"))??;
    tokio::time::timeout(PROBE_TIMEOUT, async {
        send_cmd(&mut stream, &format!("host:transport:{serial}")).await?;
        send_cmd(&mut stream, &format!("tcp:{remote_port}")).await?;
        Ok::<(), io::Error>(())
    })
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "adb tunnel timeout"))??;
    Ok(stream)
}

/// Layers full Noise `IK` encryption over an ADB-forwarded USB socket.
pub async fn dial_adb_ik(
    serial: &str,
    remote_port: u16,
    ctx: &PairingContext,
    peer_static: [u8; 32],
) -> Result<SecureLink, CoreError> {
    let stream = open_device_tunnel(ADB_ADDR, serial, remote_port).await?;
    dial_ik(Box::new(stream), TransportChannel::Usb, &ctx.keys, peer_static, &ctx.identity()).await
}

/// Periodically probes `127.0.0.1:5037` and emits changes to the runtime actor.
pub async fn run_adb_probe(tx: mpsc::UnboundedSender<Vec<AdbDevice>>) {
    let mut last: Vec<AdbDevice> = Vec::new();
    let mut tick = tokio::time::interval(PROBE_INTERVAL);
    loop {
        tick.tick().await;
        let current = probe_devices().await.unwrap_or_default();
        if current != last {
            last = current.clone();
            if tx.send(current).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn encodes_and_parses_adb_framing() {
        assert_eq!(encode_adb_request("host:devices").unwrap(), b"000chost:devices");
        assert!(encode_adb_request("").is_err());
        let parsed = parse_adb_devices("RF8M12345\tdevice\nOFF1\toffline\nUNAUTH\tunauthorized\n");
        assert_eq!(parsed, vec![AdbDevice { serial: "RF8M12345".into() }]);
    }

    #[tokio::test]
    async fn rejects_non_loopback_adb_address() {
        let lan: SocketAddr = "192.168.1.10:5037".parse().unwrap();
        assert!(probe_devices_at(lan).await.is_err());
        assert!(open_device_tunnel(lan, "RF8M12345", 48_724).await.is_err());
    }

    #[tokio::test]
    async fn mock_loopback_adb_probe_and_tunnel() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            // 1) host:devices
            let (mut s1, _) = listener.accept().await.unwrap();
            let mut req = [0u8; 16];
            s1.read_exact(&mut req).await.unwrap();
            assert_eq!(&req, b"000chost:devices");
            let body = "RF8M12345\tdevice\nBAD1\toffline\n";
            let resp = format!("OKAY{:04x}{body}", body.len());
            s1.write_all(resp.as_bytes()).await.unwrap();

            // 2) host:transport + tcp tunnel
            let (mut s2, _) = listener.accept().await.unwrap();
            let mut r1 = [0u8; 28];
            s2.read_exact(&mut r1).await.unwrap();
            assert_eq!(&r1, b"0018host:transport:RF8M12345");
            s2.write_all(b"OKAY").await.unwrap();
            let mut r2 = [0u8; 13];
            s2.read_exact(&mut r2).await.unwrap();
            assert_eq!(&r2, b"0009tcp:48724");
            s2.write_all(b"OKAY").await.unwrap();
            let mut ping = [0u8; 4];
            s2.read_exact(&mut ping).await.unwrap();
            s2.write_all(&ping).await.unwrap();
        });

        let devices = probe_devices_at(addr).await.unwrap();
        assert_eq!(devices, vec![AdbDevice { serial: "RF8M12345".into() }]);

        let mut tunnel = open_device_tunnel(addr, "RF8M12345", 48_724).await.unwrap();
        tunnel.write_all(b"NOIS").await.unwrap();
        let mut echo = [0u8; 4];
        tunnel.read_exact(&mut echo).await.unwrap();
        assert_eq!(&echo, b"NOIS");
        srv.await.unwrap();
    }
}
