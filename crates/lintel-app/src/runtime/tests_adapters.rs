//! USB tethering and Wi-Fi Direct against VPN adapters.

use crate::port::Channel;
use crate::runtime::net_if::{classify_channel, eligible};

const ETHERNET: u32 = 6;
const WIFI: u32 = 71;

#[test]
fn usb_tethering_is_listed_as_usb_even_when_renamed_or_not_hardware() {
    for desc in [
        "Remote NDIS based Internet Sharing Device",
        "Remote NDIS Compatible Device #2",
        "SAMSUNG Mobile USB Remote NDIS Network Device",
        "UsbNcm Host Device",
    ] {
        // The friendly name is user-editable and must not decide.
        for name in ["Ethernet 3", "VPN phone", "Fortune", "vEthernet", "tun"] {
            assert!(eligible(ETHERNET, false, name, desc), "{name} / {desc}");
        }
        assert_eq!(classify_channel(ETHERNET, desc), Channel::Usb, "{desc}");
    }
}

#[test]
fn wi_fi_direct_virtual_adapters_are_listed_as_direct() {
    for desc in ["Microsoft Wi-Fi Direct Virtual Adapter", "Microsoft Wi-Fi Direct Virtual Adapter #2"] {
        assert!(eligible(WIFI, false, "Local Area Connection* 2", desc));
        assert!(eligible(WIFI, false, "VPN share", desc));
        assert_eq!(classify_channel(WIFI, desc), Channel::Direct);
    }
}

#[test]
fn usb_dongles_on_the_lan_stay_lan_adapters() {
    for (kind, desc) in [
        (WIFI, "Realtek 8812BU Wireless LAN 802.11ac USB NIC"),
        (ETHERNET, "Realtek USB GbE Family Controller"),
    ] {
        assert!(eligible(kind, true, "Fortune", desc));
        assert_eq!(classify_channel(kind, desc), Channel::Wifi, "{desc}");
    }
}

#[test]
fn a_driver_match_needs_its_adapter_type_and_no_vpn_marker() {
    for (kind, desc) in [
        (ETHERNET, "Example VPN Remote NDIS Adapter"),
        (WIFI, "Example VPN Wi-Fi Direct Adapter"),
        (WIFI, "Remote NDIS based Internet Sharing Device"),
        (ETHERNET, "Microsoft Wi-Fi Direct Virtual Adapter"),
    ] {
        assert!(!eligible(kind, false, "x", desc), "{desc}");
    }
}

#[test]
fn built_in_and_third_party_vpns_are_never_listed() {
    // Built-in Windows VPN: PPP (23) or tunnel (131) interfaces.
    for (kind, desc) in [
        (23, "WAN Miniport (IKEv2)"),
        (23, "WAN Miniport (L2TP)"),
        (23, "WAN Miniport (SSTP)"),
        (23, "WAN Miniport (PPTP)"),
        (131, "WAN Miniport (IKEv2)"),
    ] {
        assert!(!eligible(kind, true, "Work", desc), "{desc}");
    }
    // Software adapters that claim to be Ethernet.
    for desc in [
        "WireGuard Tunnel",
        "Wintun Userspace Tunnel",
        "TAP-Windows Adapter V9",
        "Tailscale Tunnel",
        "Example TUN Device",
        "ExampleTunnel Adapter",
        "Cisco AnyConnect Virtual Miniport Adapter",
        "Hyper-V Virtual Ethernet Adapter",
    ] {
        assert!(!eligible(ETHERNET, true, "Ethernet 9", desc), "{desc}");
    }
}

#[test]
fn the_phones_own_network_and_the_cable_are_dialed_side_by_side() {
    use crate::runtime::lanes::{Lanes, Peer};
    let at = |text: &str| -> std::net::SocketAddr { text.parse().unwrap() };
    let key = [9; 32];
    for (seen, has, want) in [
        (vec![(at("192.168.49.1:9"), Channel::Direct), (at("192.168.42.129:9"), Channel::Usb)], vec![], 2),
        (vec![(at("192.168.49.1:9"), Channel::Direct)], vec![Channel::Usb], 1),
        (vec![(at("192.168.42.129:9"), Channel::Usb)], vec![Channel::Direct], 1),
    ] {
        let known = seen.iter().map(|s| (s.0.ip(), key)).collect();
        let jobs = Lanes::default().next(&seen, &known, &[Peer { key, lanes: has }], true, std::time::Instant::now());
        assert_eq!(jobs.len(), want);
    }
}
