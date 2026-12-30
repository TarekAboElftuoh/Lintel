//! One row per device. A device calls out once in every network it is in, and one
//! that was just restarted is heard under its old and its new name for a few
//! seconds: to the user all of these are one thing. Ours share the first half of
//! their id, those of older versions an address or a port. Only for showing:
//! the lane planner goes on using every address.

use crate::runtime::discovery::DiscoveredPeer;

/// Half of a beacon's id is the device's, half the adapter's.
pub(crate) const FAMILY: usize = 8;

fn same(a: &DiscoveredPeer, b: &DiscoveredPeer) -> bool {
    a.addr.ip() == b.addr.ip() || a.addr.port() == b.addr.port()
        || a.ephemeral_id[..FAMILY] == b.ephemeral_id[..FAMILY]
}

/// `heard` is in the order of first hearing, and so is the result.
pub(crate) fn one_each<'a>(heard: impl Iterator<Item = &'a DiscoveredPeer>) -> Vec<&'a DiscoveredPeer> {
    let mut groups: Vec<Vec<&DiscoveredPeer>> = Vec::new();
    for peer in heard {
        let (mut mine, others): (Vec<_>, Vec<_>) = groups.into_iter().partition(|g| g.iter().any(|p| same(p, peer)));
        groups = others;
        let mut joined: Vec<_> = mine.drain(..).flatten().collect();
        joined.push(peer);
        groups.push(joined);
    }
    let live = |group: Vec<&'a DiscoveredPeer>| {
        // The last to appear at an address is the one that listens there now.
        let newest = |p: &&DiscoveredPeer| !group.iter().rev().take_while(|q| !std::ptr::eq(**q, *p)).any(|q| q.addr.ip() == p.addr.ip());
        group.iter().copied().filter(|p| newest(p)).min_by_key(|p| p.channel as u8)
    };
    groups.into_iter().filter_map(live).collect()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::port::Channel::{self, Direct, Usb, Wifi};

    fn heard(id: u8, own: u8, addr: &str, channel: Channel) -> DiscoveredPeer {
        let mut ephemeral_id = [id; 16];
        ephemeral_id[FAMILY..].fill(own);
        DiscoveredPeer { ephemeral_id, addr: addr.parse().unwrap(), channel, last_seen: Instant::now() }
    }

    fn rows(all: &[DiscoveredPeer]) -> Vec<String> {
        one_each(all.iter()).iter().map(|p| p.addr.to_string()).collect()
    }

    /// The bug: "6-digit code" showed "Compare the code, Wi-Fi" once per beacon.
    #[test]
    fn a_phone_that_reopens_its_pairing_screen_is_one_row() {
        let all = [
            heard(1, 1, "192.168.1.7:40001", Wifi), heard(2, 2, "192.168.1.7:40002", Wifi),
            heard(3, 3, "192.168.1.7:40003", Wifi),
        ];
        assert_eq!(rows(&all), ["192.168.1.7:40003"], "and the one that still answers");
    }

    #[test]
    fn a_device_in_three_networks_is_one_row() {
        let all = [
            heard(9, 1, "192.168.42.129:40001", Usb), heard(9, 2, "192.168.1.7:40002", Wifi),
            heard(9, 3, "192.168.49.1:40003", Direct),
        ];
        assert_eq!(rows(&all), ["192.168.1.7:40002"]);
        // An older version: other ids, but one port everywhere.
        let old = [heard(1, 1, "192.168.1.5:5000", Wifi), heard(2, 2, "192.168.1.6:5000", Wifi)];
        assert_eq!(rows(&old).len(), 1);
    }

    #[test]
    fn two_devices_stay_two() {
        let all = [heard(1, 1, "192.168.1.7:40001", Wifi), heard(2, 2, "192.168.1.8:40002", Wifi)];
        assert_eq!(rows(&all), ["192.168.1.7:40001", "192.168.1.8:40002"]);
        assert!(rows(&[]).is_empty());
    }
}
