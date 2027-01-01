//! What the runtime actor keeps about peers, prompts and the tray.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::Instant;

use lintel_core::{Engine, Event};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

use crate::port::Channel;
use crate::runtime::lanes::{Job, Outcome};
use crate::runtime::pairing::LinkOrigin;
use crate::runtime::room_ws::RoomEvent;
use crate::runtime::sas::SasPrompt;

pub(crate) enum TraySource {
    /// Path, name, bytes, and whether it is a folder.
    File(PathBuf, String, u64, bool),
    Text(String, String, u64),
}

pub(crate) struct PeerHandle {
    pub engine: Engine,
    pub channel: Channel,
    pub active_transfer: Option<u32>,
    /// Whether this engine takes `CLIP`, fixed when it was started.
    pub clipboard: bool,
    /// Live links, so unpairing can take them off the route strip.
    pub routes: Vec<(Channel, u32)>,
    /// Local interface address bound to each live IP link, for immediate drop.
    pub link_ips: HashMap<u32, IpAddr>,
}

/// The SAS attempt on screen. Answers must quote its `id`.
pub(crate) struct SasSession {
    pub id: u64,
    pub code: String,
    pub channel: Channel,
    pub guest: bool,
    pub deadline: Instant,
    /// 0 = compare, 1 = waiting, 2 = matched, 3 = rejected.
    pub phase: u8,
    pub peer: Option<[u8; 32]>,
    pub answer: Option<mpsc::Sender<bool>>,
}

pub(crate) struct PendingOffer {
    pub peer_key: [u8; 32],
    pub transfer: u32,
    pub title: String,
    pub entries: u32,
    pub bytes: u64,
}

/// Inputs the actor loop drains besides UI commands.
pub(crate) struct Inbound {
    pub core: mpsc::UnboundedReceiver<([u8; 32], Event)>,
    pub link: mpsc::UnboundedReceiver<(lintel_core::SecureLink, LinkOrigin, Option<IpAddr>)>,
    pub sas: mpsc::UnboundedReceiver<SasPrompt>,
    pub clip: mpsc::UnboundedReceiver<(u8, Zeroizing<Vec<u8>>)>,
    /// Folder sizes, counted off the actor.
    pub sized: mpsc::UnboundedReceiver<(PathBuf, u64)>,
    /// How the dials of the lane planner went.
    pub dialed: mpsc::UnboundedReceiver<(Job, Outcome)>,
    /// What happens in the room of the Browser sheet.
    pub room: mpsc::UnboundedReceiver<(u64, RoomEvent)>,
}
