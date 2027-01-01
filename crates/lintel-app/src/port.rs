//! The only door between the UI and the engine (blueprint 2.5). `PortEvent`
//! mirrors `lintel_core::Event`; the live port will map one onto the other.

mod id;
mod live;
mod mock;
mod model;
mod state;
#[cfg(test)]
mod tests;

pub use id::DeviceId;
pub use live::{
    Alert, LiveDevice, LiveHistory, LiveOffer, LivePortal, LivePrefs, LiveRoom, LiveSas,
    LiveTrayItem, LiveView, RoomState,
};
pub use mock::MockPort;
pub use model::{Offer, PortEvent, Route, UiModel};
pub use state::{Channel, State};

/// What the UI may ask for. Anything aimed at a peer, prompt or request names
/// it explicitly: never a list index, never a bare yes/no.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// The dock button: everything in the tray, to one peer.
    Send {
        peer_key: [u8; 32],
    },
    /// A drop on a device: exactly this payload, never what the tray holds.
    SendTo {
        peer_key: [u8; 32],
        payload: crate::drop::Payload,
    },
    PauseToggle,
    Accept {
        peer_key: [u8; 32],
        transfer_id: u32,
        conflict: u8,
    },
    Decline {
        peer_key: [u8; 32],
        transfer_id: u32,
    },
    Abort,
    /// Something is held over the window, or no longer is.
    Hold(bool),
    AddFiles(Vec<std::path::PathBuf>),
    /// Files from Explorer's menu.
    Handoff(Vec<std::path::PathBuf>),
    AddText(String),
    RemoveItem(usize),
    SelectDevice(Option<DeviceId>),
    SheetChanged(crate::Sheet),
    /// Dial one nearby device for SAS pairing.
    PairWith {
        nearby_id: [u8; 16],
    },
    SasAnswer {
        attempt_id: u64,
        matched: bool,
    },
    PortalAnswer {
        request_id: u64,
        allow: bool,
    },
    NewQr,
    /// The code should also open a network of its own: "No router" is chosen.
    OwnNetwork(bool),
    ReceiveSettings {
        trusted: bool,
        background: bool,
        clipboard: bool,
        skip: bool,
    },
    Language {
        arabic: bool,
    },
    /// Where received files go; `None` is the usual folder.
    Folder(Option<std::path::PathBuf>),
    OpenFolder,
    /// Lintel was started again: show the window of this one.
    Show,
    Rename {
        peer_key: [u8; 32],
        name: String,
    },
    Unpair {
        peer_key: [u8; 32],
    },
    /// History: show an item in its folder, or send it once more.
    Reveal {
        id: u64,
    },
    SendAgain {
        id: u64,
    },
    ClearHistory,
    /// The Browser sheet: this PC's own page instead of the site, for when there is no internet.
    LocalPage(bool),
    /// The program ends: connected browsers are told.
    Quit,
}

impl Command {
    /// Only an offer answer closes its sheet. Closing the SAS or portal sheet
    /// would tear down the very session that was just approved.
    pub fn closes_sheet(&self) -> bool {
        matches!(self, Self::Accept { .. } | Self::Decline { .. })
    }
}

/// Commands must not block; `snapshot` returns the latest folded model.
pub trait UiPort {
    fn command(&mut self, command: Command);
    fn snapshot(&self) -> UiModel;
    /// The last call. Waits a moment for goodbyes.
    fn finish(&mut self) {}
}
