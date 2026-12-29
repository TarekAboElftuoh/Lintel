//! Background Tokio actor coordinating Engine, TCP listener, pairing, discovery, and portal.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lintel_core::connect::Identity;
use lintel_core::leases::LeaseTable;
use lintel_core::{Engine, Event};
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, PairingMode, Secret};
use tokio::sync::{Semaphore, mpsc, watch};
use zeroize::Zeroizing;

use crate::Sheet;
use crate::port::{Alert, Channel, Command, DeviceId, LiveHistory, LiveView, UiModel};
use crate::runtime::bluetooth;
use crate::runtime::clipboard::ClipboardBridge;
use crate::runtime::discovery::DiscoveredPeer;
use crate::runtime::discovery_run::run_discovery;
use crate::runtime::listen::LinkSender;
use crate::runtime::net_if::{LocalInterface, pick_portal_ip};
use crate::runtime::net_watch::{Network, scan_interfaces};
use crate::runtime::pairing::{LinkOrigin, PairingContext};
use crate::runtime::portal::PortalManager;
use crate::runtime::sas::SasPrompt;
use crate::runtime::store::IdentityStore;

pub(crate) enum TraySource {
    /// Path, name, bytes, and whether it is a folder.
    File(PathBuf, String, u64, bool),
    Text(String, String, u64),
}

pub(crate) struct PeerHandle {
    pub engine: Engine,
    pub name: String,
    pub channel: Channel,
    pub active_transfer: Option<u32>,
    /// Live links, so unpairing can take them off the route strip.
    pub routes: Vec<(Channel, u32)>,
}

/// The SAS attempt on screen. Answers must quote its `id`.
pub(crate) struct SasSession {
    pub id: u64,
    pub code: String,
    pub channel: Channel,
    pub deadline: Instant,
    /// 0 = compare, 1 = waiting, 2 = matched, 3 = rejected.
    pub phase: u8,
    pub name: String,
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
    pub link: mpsc::UnboundedReceiver<(lintel_core::SecureLink, LinkOrigin)>,
    pub sas: mpsc::UnboundedReceiver<SasPrompt>,
    pub clip: mpsc::UnboundedReceiver<(u8, Zeroizing<Vec<u8>>)>,
    /// Folder sizes, counted off the actor.
    pub sized: mpsc::UnboundedReceiver<(PathBuf, u64)>,
}

pub struct RuntimeActor {
    pub(crate) store: IdentityStore,
    pub(crate) ctx: Arc<PairingContext>,
    pub(crate) leases: Arc<LeaseTable>,
    pub(crate) inbox: PathBuf,
    pub(crate) ifaces: Vec<LocalInterface>,
    pub(crate) tcp_port: u16,
    pub(crate) net: Network,
    pub(crate) peers: HashMap<[u8; 32], PeerHandle>,
    pub(crate) discovered: Vec<DiscoveredPeer>,
    pub(crate) clipboard: ClipboardBridge,
    pub(crate) selected: Option<DeviceId>,
    pub(crate) tray: Vec<TraySource>,
    pub(crate) history: Vec<LiveHistory>,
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
    pub(crate) sized_tx: mpsc::UnboundedSender<(PathBuf, u64)>,
    /// Paired peers on an IP link but not on Bluetooth, for the RFCOMM dialer.
    pub(crate) bt_wanted: watch::Sender<Vec<[u8; 32]>>,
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
            keys, identity: Identity { group_id, caps: 0, name: host },
            peers: Arc::new(Mutex::new(paired)), slots: Arc::new(HandshakeSlots::default()),
            mode: Arc::new(Mutex::new(PairingMode::default())), qr_offer: Arc::new(Mutex::new(None)),
            sas_gate: Semaphore::new(1), backoff: Mutex::default(), known_ips: Mutex::default(),
        });
        let (core_tx, core) = mpsc::unbounded_channel();
        let (link_tx, link) = mpsc::unbounded_channel();
        let (sas_tx, sas) = mpsc::unbounded_channel();
        let (clip_tx, clip) = mpsc::unbounded_channel();
        let (sized_tx, sized) = mpsc::unbounded_channel();
        let mut clipboard = ClipboardBridge::new(clip_tx);
        clipboard.set_enabled(store.prefs().clipboard);
        let portal = PortalManager::new(inbox.clone(), notify.clone());
        let actor = Self {
            store, ctx, leases: Arc::default(), inbox, ifaces, tcp_port: 0, net: Network::default(),
            peers: HashMap::new(), discovered: Vec::new(), clipboard,
            selected: None, tray: Vec::new(), history: Vec::new(), qr_payload: None,
            qr_expires: None, sas: None, sas_dial: None, dial_seq: 0, offers: VecDeque::new(), portal,
            active_sheet: Sheet::None, sheet_request: None, sheet_seq: 0, save_failed: false,
            model: UiModel::default(), shared, notify, core_tx, link_tx, sas_tx, sized_tx,
            bt_wanted: watch::channel(Vec::new()).0,
        };
        (actor, Inbound { core, link, sas, clip, sized })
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
        actor.publish();
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => { let Some(cmd) = cmd else { break }; actor.on_command(cmd).await; }
                Some((peer_key, ev)) = rx.core.recv() => actor.on_core_event(peer_key, ev),
                Some((link, origin)) = rx.link.recv() => actor.on_link(link, origin).await,
                Some(scan) = scans.recv() => actor.sync_interfaces(scan),
                Some(prompt) = rx.sas.recv() => actor.on_sas_prompt(prompt),
                Ok(()) = disc_rx.changed() => {
                    actor.discovered = disc_rx.borrow_and_update().clone();
                    actor.publish();
                }
                Some((k, b)) = rx.clip.recv() => actor.on_local_clip(k, b).await,
                Some((path, bytes)) = rx.sized.recv() => actor.on_sized(&path, bytes),
                _ = tick.tick() => actor.on_tick().await,
            }
        }
        actor.portal.stop();
    }

    pub(crate) fn bluetooth_wanted(&self) -> Vec<[u8; 32]> {
        // Never first: the phone stops dialing IP once it holds any link.
        let wants = |key: &[u8; 32]| {
            self.peers.get(key).is_some_and(|p| {
                let radio = |r: &(Channel, u32)| r.0 == Channel::Bluetooth;
                !p.routes.iter().any(radio) && p.routes.iter().any(|r| !radio(r))
            })
        };
        self.store.peers().iter().map(|p| p.static_key).filter(|k| wants(k)).collect()
    }

    async fn on_tick(&mut self) {
        let wanted = self.bluetooth_wanted();
        self.bt_wanted.send_if_modified(|old| {
            let changed = *old != wanted;
            *old = wanted;
            changed
        });
        let mut changed = matches!(self.active_sheet, Sheet::Connect | Sheet::Sas);
        if self.portal.is_running() {
            self.portal.refresh_if_needed(pick_portal_ip()).await;
            changed = true;
        }
        if changed { self.publish(); }
    }
}
