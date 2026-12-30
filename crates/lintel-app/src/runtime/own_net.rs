//! "No router": the QR code names a network that does not exist yet. The phone
//! that scans it opens it as a Wi-Fi Direct group (protocol §3), and this PC
//! waits for it and joins. Nobody types anything, and Windows keeps no profile.

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lintel_crypto::Secret;
use zeroize::Zeroizing;

/// This PC asked to join such a network, and has not left it.
static JOINING: AtomicBool = AtomicBool::new(false);

/// Android gives every group this subnet, and itself the first address.
fn in_subnet(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.octets()[..3] == [192, 168, 49])
}

/// An address on the phone's own network. A router may use the same numbers:
/// there both ends call the lane Wi-Fi, and must go on agreeing.
pub(crate) fn is_group(ip: IpAddr) -> bool {
    JOINING.load(Ordering::Acquire) && in_subnet(ip)
}

/// What the code says about the network. New for each time the code is shown.
pub(crate) struct Ticket {
    pub ssid: String,
    pub passphrase: Zeroizing<String>,
}

impl Ticket {
    pub fn new() -> Option<Self> {
        let secret = Secret::<12>::random().ok()?;
        let hex = |bytes: &[u8]| Zeroizing::new(bytes.iter().map(|b| format!("{b:02x}")).collect::<String>());
        // Android asks for `DIRECT-` and two characters. The name is no secret.
        // Nothing more: each letter makes the code finer.
        let ssid = format!("DIRECT-{}", hex(&secret.expose()[..1]).as_str());
        Some(Self { ssid, passphrase: hex(&secret.expose()[1..]) })
    }
}

/// Looks for the network until it is joined. Dropped, it leaves it again.
pub(crate) struct OwnNet {
    pub ticket: Ticket,
    stop: Arc<AtomicBool>,
}

impl OwnNet {
    /// `None` on a PC without Wi-Fi.
    pub fn open() -> Option<Self> {
        let ticket = Ticket::new()?;
        let stop = Arc::new(AtomicBool::new(false));
        join::start(&ticket, stop.clone()).then_some(Self { ticket, stop })
    }
}

impl Drop for OwnNet {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[cfg(not(windows))]
mod join {
    pub(super) fn start(_: &super::Ticket, _: super::Arc<super::AtomicBool>) -> bool { false }
}

#[cfg(windows)]
mod join {
    use std::time::Duration;

    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::NetworkManagement::WiFi::*;
    use windows::core::{GUID, HSTRING, PCWSTR};

    use super::{Arc, AtomicBool, JOINING, Ordering, Ticket, Zeroizing, is_group};
    use crate::runtime::net_if::enumerate_local_interfaces;

    const LOOK: Duration = Duration::from_millis(500);
    /// A search takes Windows up to four seconds, joining about two.
    const SEARCH_EACH: u32 = 8;
    const JOIN_EACH: u32 = 12;
    /// The code lives two minutes, and a phone that just scanned it needs a moment.
    /// Searching slows the Wi-Fi, so it never goes on behind a forgotten sheet.
    const LAST_TURN: u32 = 320;

    /// However the thread ends, addresses mean what they always did.
    struct Joining;

    impl Drop for Joining {
        fn drop(&mut self) { JOINING.store(false, Ordering::Release); }
    }

    struct Wlan(HANDLE);

    impl Drop for Wlan {
        fn drop(&mut self) {
            // SAFETY: opened by `Wlan::open`, closed once.
            unsafe { WlanCloseHandle(self.0, None) };
        }
    }

    impl Wlan {
        fn open() -> Option<Self> {
            let (mut version, mut handle) = (0, HANDLE::default());
            // SAFETY: both pointers are live locals.
            (unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) } == 0).then_some(Self(handle))
        }

        /// The first Wi-Fi adapter, and whether it is in a network now.
        fn adapter(&self) -> Option<(GUID, bool)> {
            let mut list = std::ptr::null_mut();
            // SAFETY: on success `list` holds at least the counted items, and is freed once.
            unsafe {
                if WlanEnumInterfaces(self.0, None, &mut list) != 0 || list.is_null() { return None; }
                let first = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0]);
                WlanFreeMemory(list.cast());
                first.map(|i| (i.InterfaceGuid, i.isState == wlan_interface_state_connected))
            }
        }

        /// `None` when Windows does not tell, as without its location consent.
        fn sees(&self, adapter: &GUID, name: &DOT11_SSID) -> Option<bool> {
            let mut list = std::ptr::null_mut();
            // SAFETY: as above; the items follow the header in one block.
            unsafe {
                if WlanGetAvailableNetworkList(self.0, adapter, 0, None, &mut list) != 0 || list.is_null() { return None; }
                let first = (&raw const (*list).Network).cast::<WLAN_AVAILABLE_NETWORK>();
                let found = (0..(*list).dwNumberOfItems as usize).any(|i| (*first.add(i)).dot11Ssid == *name);
                WlanFreeMemory(list.cast());
                Some(found)
            }
        }
    }

    fn profile(ticket: &Ticket) -> Zeroizing<String> {
        // Both are hex and dashes of our own making: nothing to escape.
        Zeroizing::new(format!(
            "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\
             <name>{0}</name><SSIDConfig><SSID><name>{0}</name></SSID></SSIDConfig>\
             <connectionType>ESS</connectionType><connectionMode>manual</connectionMode><MSM><security>\
             <authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption>\
             <useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType>\
             <protected>false</protected><keyMaterial>{1}</keyMaterial></sharedKey></security></MSM></WLANProfile>",
            ticket.ssid, ticket.passphrase.as_str(),
        ))
    }

    fn joined() -> bool {
        enumerate_local_interfaces().iter().any(|i| is_group(i.ip))
    }

    pub(super) fn start(ticket: &Ticket, stop: Arc<AtomicBool>) -> bool {
        let Some((adapter, _)) = Wlan::open().and_then(|wlan| wlan.adapter()) else { return false };
        let mut name = DOT11_SSID { uSSIDLength: ticket.ssid.len() as u32, ..Default::default() };
        for (to, from) in name.ucSSID.iter_mut().zip(ticket.ssid.bytes()) { *to = from; }
        let xml = HSTRING::from(profile(ticket).as_str());
        std::thread::Builder::new().name("lintel-own-net".into()).spawn(move || run(&adapter, &name, &xml, &stop)).is_ok()
    }

    fn run(adapter: &GUID, name: &DOT11_SSID, xml: &HSTRING, stop: &AtomicBool) {
        let Some(wlan) = Wlan::open() else { return };
        let how = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_temporary_profile,
            strProfile: PCWSTR(xml.as_ptr()),
            dot11BssType: dot11_BSS_type_infrastructure,
            ..Default::default()
        };
        let _joining = Joining;
        let (mut turn, mut asked, mut was_in) = (0u32, None::<u32>, false);
        while !stop.load(Ordering::Acquire) {
            let inside = asked.is_some() && joined();
            // The phone closed it: that is the end of this network.
            if (was_in && !inside) || (!inside && turn > LAST_TURN) { return; }
            was_in |= inside;
            if !inside {
                // SAFETY: all pointers are to values that outlive the calls.
                if turn.is_multiple_of(SEARCH_EACH) { unsafe { WlanScan(wlan.0, adapter, Some(name), None, None) }; }
                // Another network is only left for this one once it is there. Where
                // Windows does not tell, only a free adapter is tried.
                let free = || turn >= SEARCH_EACH && wlan.adapter().is_some_and(|(_, busy)| !busy);
                let due = asked.is_none_or(|at| turn - at >= JOIN_EACH);
                if due && wlan.sees(adapter, name).unwrap_or_else(free) {
                    JOINING.store(true, Ordering::Release);
                    // SAFETY: as above; `how` points at `xml`.
                    unsafe { WlanConnect(wlan.0, adapter, &how, None) };
                    asked = Some(turn);
                }
            }
            turn += 1;
            std::thread::sleep(if inside { LOOK * 4 } else { LOOK });
        }
        // SAFETY: plain call; only our own network is ever left.
        if asked.is_some() && joined() { unsafe { WlanDisconnect(wlan.0, adapter, None) }; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::pairing::build_qr_payload;

    #[test]
    fn each_ticket_is_new_and_fits_android_and_the_code() {
        let (a, b) = (Ticket::new().unwrap(), Ticket::new().unwrap());
        assert_ne!(*a.passphrase, *b.passphrase);
        assert_eq!(a.passphrase.len(), 22, "88 random bits");
        assert!(a.ssid.starts_with("DIRECT-") && a.ssid.len() <= 32);
        assert!(a.ssid.as_bytes()[7..9].iter().all(u8::is_ascii_alphanumeric));
        // Offline the code still has an address, and the network at its end.
        let code = build_qr_payload(&[1; 32], &Secret::random().unwrap(), &[], 0, Some(&a)).unwrap();
        assert_eq!((code[66], &code[68..72]), (1, &[192, 168, 49, 1][..]));
        assert!(code.ends_with(a.passphrase.as_bytes()));
        assert!(in_subnet("192.168.49.7".parse().unwrap()) && !in_subnet("192.168.4.9".parse().unwrap()));
        assert!(!is_group("192.168.49.7".parse().unwrap()), "a router with these numbers is a router");
    }
}
