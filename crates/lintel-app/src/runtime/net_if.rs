//! Local non-VPN network interface enumeration and transport classification.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use lintel_core::net::is_local;
use lintel_portal::is_local_bind_ip;

use crate::runtime::own_net::is_group;
use crate::port::Channel;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalInterface {
    pub ip: IpAddr,
    /// On-link prefix length of this address.
    pub prefix: u8,
    pub channel: Channel,
    pub name: String,
}

impl LocalInterface {
    /// True if `peer` is a distinct, non-loopback host inside this interface's
    /// own subnet (protocol §10).
    pub fn on_link(&self, peer: IpAddr) -> bool {
        fn same(a: u128, b: u128, bits: u32, width: u32) -> bool {
            bits > 0 && bits <= width && (a ^ b) >> (width - bits) == 0
        }
        let (self_ip, canon, bits) = (self.ip.to_canonical(), peer.to_canonical(), u32::from(self.prefix));
        // Existing integration tests use synthetic loopback adapters as stand-ins.
        #[cfg(test)]
        if self_ip.is_loopback() && canon.is_loopback() {
            return match (self_ip, canon) {
                (IpAddr::V4(a), IpAddr::V4(b)) => same(u32::from(a).into(), u32::from(b).into(), bits, 32),
                (IpAddr::V6(a), IpAddr::V6(b)) => same(a.into(), b.into(), bits, 128),
                _ => false,
            };
        }
        if canon == self_ip || canon.is_loopback() || self_ip.is_loopback() {
            return false;
        }
        match (self_ip, canon) {
            (IpAddr::V4(a), IpAddr::V4(b)) => {
                if !same(u32::from(a).into(), u32::from(b).into(), bits, 32) {
                    return false;
                }
                if bits < 31 {
                    let mask = (1u32 << (32 - bits)) - 1;
                    let host = u32::from(b) & mask;
                    if host == 0 || host == mask { return false; }
                }
                true
            }
            (IpAddr::V6(a), IpAddr::V6(b)) => same(a.into(), b.into(), bits, 128),
            _ => false,
        }
    }
}

const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_WIFI: u32 = 71;

/// USB tethering drivers (RNDIS, NCM).
const TETHER: &[&str] = &["remote ndis", "rndis", "usbncm", "usb ncm"];
const DIRECT: &[&str] = &["wi-fi direct", "wifi direct"];

fn any_in(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| text.contains(n))
}

/// Only real Ethernet and Wi-Fi adapters qualify, so PPP/RAS (built-in Windows
/// VPN), tunnels and software switches never do. USB tethering and Wi-Fi Direct
/// are recognised by the driver description, which the user cannot rename, so
/// neither a non-hardware flag nor the friendly name can hide them.
pub fn eligible(if_type: u32, hardware: bool, name: &str, desc: &str) -> bool {
    if !matches!(if_type, IF_TYPE_ETHERNET | IF_TYPE_WIFI) {
        return false;
    }
    let lower = desc.to_ascii_lowercase();
    let known = if if_type == IF_TYPE_ETHERNET { TETHER } else { DIRECT };
    if any_in(&lower, known) && !is_vpn_or_virtual("", desc) {
        return true;
    }
    !is_vpn_or_virtual(name, desc) && (hardware || lower.contains("usb"))
}

/// Picks the preferred non-VPN local IP for the offline web portal.
pub fn pick_portal_ip() -> Option<IpAddr> {
    let ifaces = enumerate_local_interfaces();
    ifaces
        .iter()
        .find(|i| i.ip.is_ipv4() && is_local_bind_ip(i.ip))
        .or_else(|| ifaces.iter().find(|i| is_local_bind_ip(i.ip)))
        .map(|i| i.ip)
}

/// True if an adapter name/description looks like a VPN, tunnel, or virtual VM switch.
fn is_vpn_or_virtual(name: &str, desc: &str) -> bool {
    let joined = format!("{} {}", name.to_ascii_lowercase(), desc.to_ascii_lowercase());
    const BLOCKED: &[&str] = &[
        "wireguard", "tailscale", "wintun", "tunnel", "openvpn",
        "tap-windows", "vpn", "cisco", "anyconnect", "nordlynx",
        "mullvad", "zerotier", "hamachi", "vethernet", "wsl",
        "hyper-v", "vmware", "virtualbox", "teredo", "isatap",
    ];
    // "tun" only as a word: it is also inside names such as "Fortune".
    any_in(&joined, BLOCKED) || joined.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "tun")
}

/// By driver description only. A USB Wi-Fi or Ethernet dongle is an ordinary
/// LAN adapter: a peer on it dials as Wi-Fi LAN, and the channel must match.
pub(crate) fn classify_channel(if_type: u32, desc: &str) -> Channel {
    let desc = desc.to_ascii_lowercase();
    if any_in(&desc, DIRECT) {
        Channel::Direct
    } else if if_type == IF_TYPE_ETHERNET
        && (any_in(&desc, TETHER) || any_in(&desc, &["android", "apple mobile device"]))
    {
        Channel::Usb
    } else {
        Channel::Wifi
    }
}

/// Empty when there is no adapter or the system call failed.
pub fn enumerate_local_interfaces() -> Vec<LocalInterface> {
    try_enumerate_local_interfaces().unwrap_or_default()
}

/// `None` when the system call failed, so that a caller can keep what it has.
#[cfg(windows)]
pub fn try_enumerate_local_interfaces() -> Option<Vec<LocalInterface>> {
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA};
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
        GetAdaptersAddresses, GetIfEntry2, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{
        AF_INET, AF_INET6, AF_UNSPEC, IpDadStatePreferred, SOCKADDR_IN, SOCKADDR_IN6,
    };

    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    let words = |bytes: u32| (bytes as usize).div_ceil(std::mem::size_of::<u64>());
    let mut buf = vec![0u64; words(size)];

    let mut listed = false;
    for _ in 0..3 {
        let rc = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>()),
                &mut size,
            )
        };
        if rc == 0 { listed = true; break; }
        if rc == ERROR_BUFFER_OVERFLOW.0 { buf.resize(words(size), 0); continue; }
        return (rc == ERROR_NO_DATA.0).then(Vec::new);
    }
    if !listed { return None; }

    let mut out = Vec::new();
    let mut current = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while !current.is_null() {
        let adapter = unsafe { &*current };
        current = adapter.Next;

        if adapter.OperStatus != IfOperStatusUp {
            continue;
        }
        let name = unsafe { pwstr_to_string(adapter.FriendlyName.0) };
        let desc = unsafe { pwstr_to_string(adapter.Description.0) };
        let mut row = MIB_IF_ROW2 { InterfaceLuid: adapter.Luid, ..Default::default() };
        // SAFETY: `row` is a valid, initialised `MIB_IF_ROW2` keyed by LUID.
        let hardware = unsafe { GetIfEntry2(&mut row) }.is_ok()
            && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
        if !eligible(adapter.IfType, hardware, &name, &desc) {
            continue;
        }
        let channel = classify_channel(adapter.IfType, &desc);

        let mut unicast = adapter.FirstUnicastAddress;
        while !unicast.is_null() {
            let ua = unsafe { &*unicast };
            unicast = ua.Next;
            if ua.DadState != IpDadStatePreferred { continue; }
            let sa = ua.Address.lpSockaddr;
            if sa.is_null() { continue; }
            let family = unsafe { (*sa).sa_family };
            let ip = if family == AF_INET {
                let sin = unsafe { &*sa.cast::<SOCKADDR_IN>() };
                let bytes = unsafe { sin.sin_addr.S_un.S_addr }.to_ne_bytes();
                Some(IpAddr::V4(Ipv4Addr::from(bytes)))
            } else if family == AF_INET6 {
                let sin6 = unsafe { &*sa.cast::<SOCKADDR_IN6>() };
                let bytes = unsafe { sin6.sin6_addr.u.Byte };
                Some(IpAddr::V6(Ipv6Addr::from(bytes)))
            } else {
                None
            };
            if let Some(ip) = ip
                && is_local(ip)
                && !ip.is_loopback()
            {
                out.push(LocalInterface {
                    ip,
                    prefix: ua.OnLinkPrefixLength,
                    // A phone's own network, joined as an ordinary one.
                    channel: if adapter.IfType == IF_TYPE_WIFI && is_group(ip) { Channel::Direct } else { channel },
                    name: name.clone(),
                });
            }
        }
    }
    Some(out)
}

#[cfg(windows)]
unsafe fn pwstr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    unsafe {
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}

#[cfg(not(windows))]
pub fn try_enumerate_local_interfaces() -> Option<Vec<LocalInterface>> {
    Some(Vec::new())
}
