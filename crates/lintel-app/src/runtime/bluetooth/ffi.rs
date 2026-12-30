//! WinSock `AF_BTH` / RFCOMM boundary: address layout, SDP record, bonded
//! devices and readiness. Every `unsafe` of the Bluetooth transport is here.

use std::io;

use socket2::SockAddr;
#[cfg(windows)]
pub(crate) use windows_impl::{Server, connect, paired_devices, server, wait_readable};
#[cfg(all(windows, test))]
pub(crate) use windows_impl::connect_to;

pub(crate) const AF_BTH: u16 = 32;
/// Asks Windows for any free RFCOMM server channel.
pub(crate) const BT_PORT_ANY: u32 = u32::MAX;
/// Protocol §1: `7c1a2f64-9b3e-4d8a-a5c1-4c494e54454c`.
pub(crate) const SERVICE_UUID: u128 = 0x7c1a_2f64_9b3e_4d8a_a5c1_4c49_4e54_454c;
pub(crate) const SERVICE_NAME: &str = "Lintel";
/// `SOCKADDR_BTH` is packed: family, address, service class GUID, port.
pub(crate) const SOCKADDR_BTH_LEN: usize = 30;

/// The in-memory bytes of a `SOCKADDR_BTH`. The GUID's first three fields are
/// little-endian, its last eight bytes are in UUID order.
pub(crate) fn sockaddr_bytes(address: u64, service: u128, port: u32) -> [u8; SOCKADDR_BTH_LEN] {
    let uuid = service.to_be_bytes();
    let mut out = [0u8; SOCKADDR_BTH_LEN];
    out[..2].copy_from_slice(&AF_BTH.to_le_bytes());
    out[2..10].copy_from_slice(&address.to_le_bytes());
    out[10..14].copy_from_slice(&[uuid[3], uuid[2], uuid[1], uuid[0]]);
    out[14..18].copy_from_slice(&[uuid[5], uuid[4], uuid[7], uuid[6]]);
    out[18..26].copy_from_slice(&uuid[8..]);
    out[26..].copy_from_slice(&port.to_le_bytes());
    out
}

/// Device address and RFCOMM channel of a `SOCKADDR_BTH`.
pub(crate) fn parse_sockaddr(bytes: &[u8]) -> Option<(u64, u32)> {
    let bytes: &[u8; SOCKADDR_BTH_LEN] = bytes.get(..SOCKADDR_BTH_LEN)?.try_into().ok()?;
    if u16::from_le_bytes([bytes[0], bytes[1]]) != AF_BTH {
        return None;
    }
    let address = u64::from_le_bytes(bytes[2..10].try_into().ok()?);
    let port = u32::from_le_bytes(bytes[26..].try_into().ok()?);
    Some((address, port))
}

fn bytes_of(addr: &SockAddr) -> Option<&[u8]> {
    let len = usize::try_from(addr.len()).ok()?;
    // SAFETY: `SockAddr` owns at least `len` initialised bytes at `as_ptr`.
    Some(unsafe { std::slice::from_raw_parts(addr.as_ptr().cast::<u8>(), len) })
}

/// The device address of an accepted or bound Bluetooth socket address.
pub(crate) fn address_of(addr: &SockAddr) -> Option<(u64, u32)> {
    parse_sockaddr(bytes_of(addr)?)
}

#[cfg(windows)]
mod windows_impl {
    use std::os::windows::io::AsRawSocket;
    use std::time::Duration;

    use socket2::{Domain, Protocol, Socket, Type};
    use windows::Win32::Devices::Bluetooth::{
        BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BTHPROTO_RFCOMM,
        BluetoothFindDeviceClose, BluetoothFindFirstDevice, BluetoothFindNextDevice, NS_BTH,
    };
    use windows::Win32::Networking::WinSock::{
        CSADDR_INFO, POLLRDNORM, RNRSERVICE_DELETE, RNRSERVICE_REGISTER, SOCK_STREAM, SOCKADDR,
        SOCKET, SOCKET_ADDRESS, WSAESETSERVICEOP, WSAPOLLFD, WSAPoll, WSAQUERYSETW,
        WSASetServiceW,
    };
    use windows::core::{GUID, PWSTR};

    use super::*;

    fn sockaddr(address: u64, service: u128, port: u32) -> io::Result<SockAddr> {
        let bytes = sockaddr_bytes(address, service, port);
        // SAFETY: the storage is larger than 30 bytes, is written only within
        // that size, and `len` is set to exactly what was written.
        let ((), addr) = unsafe {
            SockAddr::try_init(|storage, len| {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), storage.cast::<u8>(), bytes.len());
                *len = bytes.len() as _;
                Ok(())
            })
        }?;
        Ok(addr)
    }

    /// Fails on a PC without Bluetooth support.
    fn socket() -> io::Result<Socket> {
        let protocol = Protocol::from(BTHPROTO_RFCOMM as i32);
        Socket::new(Domain::from(i32::from(AF_BTH)), Type::STREAM, Some(protocol))
    }

    /// A listening RFCOMM socket and its SDP record. The record belongs to the
    /// process, not the socket, so dropping this deletes it.
    pub(crate) struct Server {
        socket: Socket,
        local: [u8; SOCKADDR_BTH_LEN],
    }

    impl std::ops::Deref for Server {
        type Target = Socket;
        fn deref(&self) -> &Socket {
            &self.socket
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            let _ = set_service(self.local, RNRSERVICE_DELETE);
        }
    }

    pub(crate) fn server() -> io::Result<Server> {
        let socket = socket()?;
        socket.bind(&sockaddr(0, 0, BT_PORT_ANY)?)?;
        socket.listen(4)?;
        let bound = socket.local_addr()?;
        let local = bytes_of(&bound).and_then(|b| b.try_into().ok());
        let local = local.ok_or(io::ErrorKind::InvalidData)?;
        set_service(local, RNRSERVICE_REGISTER)?;
        Ok(Server { socket, local })
    }

    pub(super) fn set_service(
        mut local: [u8; SOCKADDR_BTH_LEN],
        operation: WSAESETSERVICEOP,
    ) -> io::Result<()> {
        let mut remote = local;
        let mut name: Vec<u16> = SERVICE_NAME.encode_utf16().chain([0]).collect();
        let mut class = GUID::from_u128(SERVICE_UUID);
        let mut address = CSADDR_INFO {
            LocalAddr: SOCKET_ADDRESS {
                lpSockaddr: local.as_mut_ptr().cast::<SOCKADDR>(),
                iSockaddrLength: SOCKADDR_BTH_LEN as i32,
            },
            RemoteAddr: SOCKET_ADDRESS {
                lpSockaddr: remote.as_mut_ptr().cast::<SOCKADDR>(),
                iSockaddrLength: SOCKADDR_BTH_LEN as i32,
            },
            iSocketType: SOCK_STREAM.0,
            iProtocol: BTHPROTO_RFCOMM as i32,
        };
        let query = WSAQUERYSETW {
            dwSize: size_of::<WSAQUERYSETW>() as u32,
            lpszServiceInstanceName: PWSTR(name.as_mut_ptr()),
            lpServiceClassId: &mut class,
            dwNameSpace: NS_BTH,
            dwNumberOfCsAddrs: 1,
            lpcsaBuffer: &mut address,
            ..Default::default()
        };
        // SAFETY: every pointer in `query` refers to a local, NUL-terminated
        // where it is a string, that outlives this synchronous call.
        let rc = unsafe { WSASetServiceW(&query, operation, 0) };
        if rc == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    /// Blocking. Port 0 with a service class makes Windows look the channel up
    /// in the peer's SDP records.
    pub(crate) fn connect(address: u64) -> io::Result<Socket> {
        connect_to(address, SERVICE_UUID)
    }

    pub(crate) fn connect_to(address: u64, service: u128) -> io::Result<Socket> {
        let socket = socket()?;
        socket.connect(&sockaddr(address, service, 0)?)?;
        Ok(socket)
    }

    /// Bonded computers and phones, from the local cache only (no inquiry).
    /// Empty when there is no radio.
    pub(crate) fn paired_devices() -> Vec<u64> {
        let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
            fReturnAuthenticated: true.into(),
            fReturnRemembered: true.into(),
            fReturnConnected: true.into(),
            ..Default::default()
        };
        let mut info = BLUETOOTH_DEVICE_INFO {
            dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        let mut out = Vec::new();
        // SAFETY: both structures are initialised and carry their own size.
        let Ok(find) = (unsafe { BluetoothFindFirstDevice(&search, &mut info) }) else {
            return out;
        };
        loop {
            // Major device class: 1 computer, 2 phone.
            let major = (info.ulClassofDevice >> 8) & 0x1F;
            if info.fAuthenticated.as_bool() && matches!(major, 1 | 2) {
                // SAFETY: both union members cover the same initialised bytes.
                out.push(unsafe { info.Address.Anonymous.ullLong });
            }
            // SAFETY: `find` is open and `info` still carries its size.
            if out.len() >= 16 || unsafe { BluetoothFindNextDevice(find, &mut info) }.is_err() {
                break;
            }
        }
        // SAFETY: `find` came from `BluetoothFindFirstDevice` and is closed once.
        let _ = unsafe { BluetoothFindDeviceClose(find) };
        out
    }

    /// `true` once a read will not block (data, hang-up or error).
    pub(crate) fn wait_readable(socket: &Socket, timeout: Duration) -> io::Result<bool> {
        let mut poll = [WSAPOLLFD {
            fd: SOCKET(socket.as_raw_socket() as usize),
            events: POLLRDNORM,
            revents: Default::default(),
        }];
        let millis = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        // SAFETY: one valid descriptor, borrowed from `socket` for the call.
        match unsafe { WSAPoll(poll.as_mut_ptr(), 1, millis) } {
            0 => Ok(false),
            n if n > 0 => Ok(true),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

#[cfg(not(windows))]
#[path = "stub.rs"]
mod other;
#[cfg(not(windows))]
pub(crate) use other::{Server, connect, paired_devices, server, wait_readable};
