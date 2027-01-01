//! Background Tokio actor coordinating Engine, TCP listener, pairing, discovery, and portal.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lintel_core::connect::{Identity, local_caps};
use lintel_core::leases::LeaseTable;
use lintel_core::Event;
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, PairingMode, Secret};
use tokio::sync::{Semaphore, mpsc, watch};
use zeroize::Zeroizing;

use crate::Sheet;
use crate::port::{Alert, Channel, Command, DeviceId, LiveView, UiModel};
pub(crate) use crate::runtime::actor_parts::{Inbound, PeerHandle, PendingOffer, SasSession, TraySource};
use crate::runtime::bluetooth;
use crate::runtime::own_net::OwnNet;
use crate::runtime::clip_sync::HeldClip;
use crate::runtime::clipboard::ClipboardBridge;
use crate::runtime::discovery::DiscoveredPeer;
use crate::runtime::discovery_run::run_discovery;
use crate::runtime::history::History;
use crate::runtime::lanes::{Job, Lanes, Outcome};
use crate::runtime::listen::LinkSender;
use crate::runtime::net_if::{LocalInterface, pick_portal_ip};
use crate::runtime::net_watch::{Network, scan_interfaces};
use crate::runtime::pairing::PairingContext;
use crate::runtime::portal::PortalManager;
use crate::runtime::prefs::landing_folder;
use crate::runtime::room::Room;
use crate::runtime::room_ws::RoomEvent;
use crate::runtime::sas::SasPrompt;
use crate::runtime::store::IdentityStore;
use crate::runtime::usb::Cable;

pub struct RuntimeActor {
    pub(crate) store: IdentityStore,
    pub(crate) ctx: Arc<PairingContext>,
    pub(crate) leases: Arc<LeaseTable>,
    /// Where received files go, and where they go by default.
    pub(crate) inbox: PathBuf,
    pub(crate) home: PathBuf,
    pub(crate) ifaces: Vec<LocalInterface>,
    pub(crate) tcp_port: u16,
    pub(crate) net: Network,
    pub(crate) lanes: Lanes,
    pub(crate) peers: HashMap<[u8; 32], PeerHandle>,
    pub(crate) discovered: Vec<DiscoveredPeer>,
    pub(crate) clipboard: ClipboardBridge,
    pub(crate) selected: Option<DeviceId>,
    pub(crate) tray: Vec<TraySource>,
    pub(crate) history: History,
    /// The newest text copied here, until it is sent.
    pub(crate) held: Option<HeldClip>,
    /// The engines are to be replaced once no transfer runs.
    pub(crate) regroup: bool,
    /// Freshly paired by QR: the window chooses it, once per number.
    pub(crate) choice: (i32, String),
    pub(crate) qr_payload: Option<Vec<u8>>,
    pub(crate) qr_expires: Option<Instant>,
    pub(crate) sas: Option<SasSession>,
    pub(crate) sas_dial: Option<tokio::task::JoinHandle<()>>,
    pub(crate) dial_seq: u64,
    pub(crate) offers: VecDeque<PendingOffer>,
    pub(crate) portal: PortalManager,
    pub(crate) active_sheet: Sheet,
    pub(crate) sheet_request: Option<Sheet>,
    pub(crate) sheet_seq: i32,
    pub(crate) save_failed: bool,
    pub(crate) model: UiModel,
    pub(crate) shared: Arc<Mutex<UiModel>>,
    pub(crate) notify: Arc<dyn Fn() + Send + Sync>,
    pub(crate) core_tx: mpsc::UnboundedSender<([u8; 32], Event)>,
    pub(crate) link_tx: LinkSender,
    pub(crate) sas_tx: mpsc::UnboundedSender<SasPrompt>,
    pub(crate) dialed_tx: mpsc::UnboundedSender<(Job, Outcome)>,
    pub(crate) sized_tx: mpsc::UnboundedSender<(PathBuf, u64)>,
    /// Paired peers that are not on Bluetooth, for the RFCOMM dialer.
    pub(crate) bt_wanted: watch::Sender<bluetooth::Wanted>,
    /// The network that the code on screen promises.
    pub(crate) own_net: Option<OwnNet>,
    /// It was asked for, and this PC has no Wi-Fi.
    pub(crate) no_wifi: bool,
    /// Lanes through `adb`. `None` until the runtime runs.
    pub(crate) cable: Option<Cable>,
    /// Peers whose cable lane needs new keys.
    pub(crate) cable_due: HashSet<[u8; 32]>,
    /// Open while the Browser sheet waits for a phone, and what is heard from it.
    pub(crate) room: Option<Room>,
    pub(crate) room_seq: u64,
    pub(crate) room_tx: mpsc::UnboundedSender<(u64, RoomEvent)>,
    /// Browsers that are connected, by key, and what they call themselves. Never stored.
    pub(crate) guests: HashMap<[u8; 32], String>,
    /// Bytes of the transfer, and since when they are as many.
    pub(crate) moved: (u64, Instant),
}

impl RuntimeActor {
    /// Wires state around an opened vault. Opens no socket.
    pub(crate) fn new(
        store: IdentityStore,
        inbox: PathBuf,
        ifaces: Vec<LocalInterface>,
        shared: Arc<Mutex<UiModel>>,
        notify: Arc<dyn Fn() + Send + Sync>,
    ) -> (Self, Inbound) {
        let mut priv_copy = Zeroizing::new(*store.keypair().private().expose());
        let keys = Arc::new(lintel_crypto::StaticKeypair::from_parts(
            &mut priv_copy,
            *store.keypair().public(),
        ));
        let mut paired = PairedPeers::default();
        for p in store.peers() { paired.add(p.static_key); }
        let group_id = Secret::<16>::random().map(|s| *s.expose()).unwrap_or([1; 16]);
        let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Lintel PC".into());
        let ctx = Arc::new(PairingContext {
            keys,
            identity: Mutex::new(Identity { group_id, caps: local_caps(), name: host }),
            peers: Arc::new(Mutex::new(paired)), slots: Arc::new(HandshakeSlots::default()),
            mode: Arc::new(Mutex::new(PairingMode::default())), qr_offer: Arc::new(Mutex::new(None)),
            sas_gate: Semaphore::new(1), backoff: Mutex::default(), known_ips: Mutex::default(),
        });
        let (core_tx, core) = mpsc::unbounded_channel();
        let (link_tx, link) = mpsc::unbounded_channel();
        let (sas_tx, sas) = mpsc::unbounded_channel();
        let (clip_tx, clip) = mpsc::unbounded_channel();
        let (sized_tx, sized) = mpsc::unbounded_channel();
        let (dialed_tx, dialed) = mpsc::unbounded_channel();
        let (room_tx, room) = mpsc::unbounded_channel();
        let mut clipboard = ClipboardBridge::new(clip_tx);
        clipboard.set_enabled(store.prefs().clipboard);
        let home = inbox;
        let inbox = landing_folder(store.prefs().folder.as_deref(), &home);
        let portal = PortalManager::new(inbox.clone(), notify.clone());
        let history = History::load(store.beside("history.dpapi"));
        let actor = Self {
            store, ctx, leases: Arc::default(), inbox, home, ifaces, tcp_port: 0, net: Network::default(), lanes: Lanes::default(),
            peers: HashMap::new(), discovered: Vec::new(), clipboard,
            selected: None, tray: Vec::new(), history, held: None,
            regroup: false, choice: Default::default(), qr_payload: None,
            qr_expires: None, sas: None, sas_dial: None, dial_seq: 0, offers: VecDeque::new(), portal,
            active_sheet: Sheet::None, sheet_request: None, sheet_seq: 0, save_failed: false,
            model: UiModel::default(), shared, notify, core_tx, link_tx, sas_tx, sized_tx, dialed_tx,
            bt_wanted: watch::channel(Default::default()).0, own_net: None, no_wifi: false, cable: None, cable_due: HashSet::new(),
            room: None, room_seq: 0, room_tx, guests: HashMap::new(), moved: (0, Instant::now()),
        };
        (actor, Inbound { core, link, sas, clip, sized, dialed, room })
    }

    pub async fn run(
        store_path: PathBuf,
        inbox: PathBuf,
        shared: Arc<Mutex<UiModel>>,
        notify: Arc<dyn Fn() + Send + Sync>,
        mut cmd_rx: mpsc::UnboundedReceiver<Command>,
    ) {
        let Ok(store) = IdentityStore::load_or_create(store_path.clone()) else {
            // No identity, so no socket, beacon or clipboard watcher starts.
            // The file is left as it is for the user to restore or move.
            let shown = store_path.display().to_string();
            let model = UiModel {
                live: Some(LiveView { alert: Some(Alert::VaultUnreadable(shown)), ..Default::default() }),
                ..Default::default()
            };
            if let Ok(mut guard) = shared.lock() { *guard = model; }
            notify();
            while cmd_rx.recv().await.is_some() {}
            return;
        };
        let (mut actor, mut rx) = Self::new(store, inbox, Vec::new(), shared, notify);
        let (disc_tx, mut disc_rx) = watch::channel(Vec::new());
        tokio::spawn(run_discovery(actor.net.subscribe(), disc_tx));
        let mut scans = scan_interfaces();
        // Independent of the IP adapters: it works with none of them up.
        bluetooth::start(
            actor.ctx.clone(), actor.link_tx.clone(), actor.sas_tx.clone(), actor.bt_wanted.subscribe(),
        );
        let cable = Cable::start(actor.ctx.clone(), actor.link_tx.clone());
        let (mut phones, mut pairable) = (cable.phones.clone(), cable.pairable.clone());
        actor.cable = Some(cable);
        actor.settle_startup(actor.store.prefs().background);
        actor.publish();
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => { let Some(cmd) = cmd.filter(|c| *c != Command::Quit) else { break }; actor.on_command(cmd).await; }
                Some((peer_key, ev)) = rx.core.recv() => actor.on_core_event(peer_key, ev),
                Some((link, origin, local_ip)) = rx.link.recv() => actor.on_link_from(link, origin, local_ip).await,
                Some(scan) = scans.recv() => actor.sync_interfaces(scan),
                Some(prompt) = rx.sas.recv() => actor.on_sas_prompt(prompt),
                Ok(()) = disc_rx.changed() => {
                    actor.discovered = disc_rx.borrow_and_update().clone();
                    actor.dial_lanes();
                    actor.publish();
                }
                Ok(()) = phones.changed() => { actor.sync_cable(); actor.publish(); }
                Ok(()) = pairable.changed() => actor.publish(),
                Some((k, b)) = rx.clip.recv() => actor.on_local_clip(k, b),
                Some((job, outcome)) = rx.dialed.recv() => actor.on_dialed(job, outcome),
                Some((seq, event)) = rx.room.recv() => actor.on_room(seq, event),
                Some((path, bytes)) = rx.sized.recv() => actor.on_sized(&path, bytes),
                _ = tick.tick() => actor.on_tick().await,
            }
        }
        actor.portal.stop();
        actor.close_room();
        if !actor.guests.is_empty() {
            // The page then knows at once, and does not wait for this PC.
            actor.peers.clear();
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    }

    pub(crate) fn bluetooth_wanted(&self) -> bluetooth::Wanted {
        let radio = |p: &PeerHandle| p.routes.iter().any(|r| r.0 == Channel::Bluetooth);
        let near = |p: &PeerHandle| !p.routes.is_empty() || p.active_transfer.is_some();
        let lacks = |key: &[u8; 32]| !self.peers.get(key).is_some_and(radio);
        let mut keys: Vec<_> = self.store.peers().iter().map(|p| p.static_key).filter(lacks).collect();
        // Those that are here go first: the others may be anywhere.
        keys.sort_by_key(|key| !self.peers.get(key).is_some_and(near));
        let rush = keys.first().is_some_and(|key| self.peers.get(key).is_some_and(near));
        bluetooth::Wanted { keys, rush }
    }

    async fn on_tick(&mut self) {
        self.expire_clip();
        self.dial_lanes();
        self.sync_cable();
        self.tend_room();
        let relinking = self.sync_consent();
        let wanted = self.bluetooth_wanted();
        self.bt_wanted.send_if_modified(|old| {
            let changed = *old != wanted;
            *old = wanted;
            changed
        });
        let quiet = self.watch_guest(Instant::now());
        let mut changed = relinking || quiet || matches!(self.active_sheet, Sheet::Connect | Sheet::Sas | Sheet::Portal);
        if self.portal.is_running() {
            self.portal.refresh_if_needed(pick_portal_ip()).await;
            changed = true;
        }
        if changed { self.publish(); }
    }
}
