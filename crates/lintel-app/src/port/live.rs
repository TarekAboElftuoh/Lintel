//! Live-backend snapshot fields carried inside `UiModel` for `bind::apply`.

use super::state::Channel;
use crate::Sheet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveDevice {
    /// Encoded `DeviceId`.
    pub id: String,
    pub label: String,
    pub channel: Channel,
    pub paired: bool,
    /// Lanes that are up, in protocol order.
    pub lanes: [bool; 4],
    /// A browser, for as long as it is connected.
    pub guest: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveTrayItem {
    pub name: String,
    pub bytes: u64,
    pub folder: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveHistory {
    pub id: u64,
    /// The device, as it is called now.
    pub name: String,
    pub title: String,
    pub more: u32,
    pub bytes: u64,
    pub received: bool,
    /// Unix seconds.
    pub at: u64,
    /// Its files are known, so it can be sent once more.
    pub again: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveSas {
    pub attempt_id: u64,
    pub code: String,
    pub channel: Channel,
    pub guest: bool,
    pub remaining_secs: u64,
    /// 0 = compare (pre-Match), 1 = waiting, 2 = matched, 3 = rejected.
    pub phase: u8,
    pub matched_name: String,
    /// Encoded `DeviceId` of the peer, set only once matched.
    pub peer_id: String,
}

/// The one incoming offer the sheet is asking about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveOffer {
    pub peer_key: [u8; 32],
    pub transfer_id: u32,
    pub peer_name: String,
    pub title: String,
    pub entries: u32,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoomState {
    /// On the way to the server.
    #[default]
    Joining,
    Waiting,
    /// A phone is there; its code comes next.
    Connecting,
    Offline,
    Failed,
}

/// The room in which a phone without Lintel meets this PC.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveRoom {
    pub code: String,
    /// What the square code opens.
    pub url: String,
    pub state: RoomState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LivePortal {
    pub active: bool,
    pub url: String,
    pub fingerprint: String,
    /// `(request_id, ip)` of the browser being asked about.
    pub pending: Option<(u64, String)>,
    pub remaining_secs: u64,
    /// Six digits for a device without a camera.
    pub code: String,
    /// Address of the browser that was let in, and how many files it sent.
    pub connected: Option<String>,
    pub received: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LivePrefs {
    pub trusted: bool,
    pub background: bool,
    pub clipboard: bool,
    pub skip: bool,
    pub arabic: bool,
    /// Where received files go now, and whether the user chose it.
    pub folder: String,
    pub custom_folder: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Alert {
    /// The vault exists but cannot be opened; it was left untouched.
    VaultUnreadable(String),
    /// A pairing change is live but could not be written to disk.
    SaveFailed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveView {
    pub peer_name: String,
    /// Devices in reach now: connected, or announcing themselves nearby.
    pub devices: Vec<LiveDevice>,
    /// Every paired device, in reach or not: encoded id and name.
    pub trusted: Vec<(String, String)>,
    pub selected_device: Option<usize>,
    pub tray: Vec<LiveTrayItem>,
    pub tray_total_bytes: u64,
    /// A phone is on the USB cable, whether or not Lintel is open on it.
    pub cable: bool,
    /// "No router" was chosen on a PC without Wi-Fi.
    pub no_wifi: bool,
    pub qr_payload: Option<Vec<u8>>,
    pub qr_remaining_secs: u64,
    pub sas: Option<LiveSas>,
    pub offer: Option<LiveOffer>,
    pub portal: LivePortal,
    pub room: Option<LiveRoom>,
    /// What runs over the Wi-Fi fibre is a browser, perhaps over mobile data.
    pub browser: bool,
    pub history: Vec<LiveHistory>,
    /// A device the window should choose, applied once per new number.
    pub choice: (i32, String),
    pub prefs: LivePrefs,
    /// Bumped when the UI toggles must be re-read from `prefs`.
    pub prefs_rev: i32,
    /// `open_sheet` is applied once per new `sheet_seq`.
    pub sheet_seq: i32,
    pub open_sheet: Option<Sheet>,
    pub alert: Option<Alert>,
}
