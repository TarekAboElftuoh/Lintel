//! A live session and the process-wide table of them. Every call takes an id,
//! so one that races `stop` fails instead of touching freed state.

use std::fs::File;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use lintel_core::connect::{Identity, local_caps};
use lintel_core::leases::LeaseTable;
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine};
use lintel_crypto::Secret;
use lintel_crypto::handshake::PairedPeers;
use tokio::runtime::Runtime;
use tokio::sync::{Semaphore, mpsc, watch};

use crate::bluetooth::Pipes;
use crate::codec::{self, Command};
use crate::context::{Context, Local, Role};
use crate::dispatch::{self, Job};
use crate::fds::Fds;
use crate::notices::Notices;
use crate::pairing::Screen;
use crate::poll::Outbound;
use crate::spool;
use crate::table::HandleTable;

/// Commands waiting for the engine before `command` refuses more.
const QUEUE: usize = 64;
/// Concurrent blocking spool-to-document copies per session.
const MAX_SAVES: usize = 4;

/// One runtime for all sessions, never dropped, so no racing call can end up
/// tearing a runtime down.
static RUNTIME: LazyLock<Option<Runtime>> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .ok()
});
static LEASES: LazyLock<Arc<LeaseTable>> = LazyLock::new(Arc::default);
static SESSIONS: LazyLock<HandleTable<Session>> = LazyLock::new(HandleTable::default);

pub struct Session {
    pub(crate) runtime: &'static Runtime,
    pub(crate) cancel: watch::Sender<bool>,
    jobs: mpsc::Sender<Job>,
    pub(crate) outbound: tokio::sync::Mutex<Outbound>,
    pub(crate) pipes: Arc<Pipes>,
    pub(crate) notices: Arc<Notices>,
    pub(crate) fds: Arc<Fds>,
    pairing: bool,
    saves: Arc<Semaphore>,
    screen: Mutex<Option<Screen>>,
}

pub fn get(id: u64) -> Option<Arc<Session>> {
    SESSIONS.get(id)
}

/// Returns 0 on failure.
pub fn start(config: &[u8]) -> u64 {
    open(config).unwrap_or(0)
}

fn open(config: &[u8]) -> Option<u64> {
    let settings = codec::settings(config)?;
    let runtime = RUNTIME.as_ref()?;
    let _entered = runtime.enter();
    let spool = spool::spool_dir(&settings.inbox)?;
    let public = *settings.keys.public();
    let local = Local {
        keys: settings.keys,
        me: Identity {
            // Fresh per engine: the peer resets its clipboard ids on a new group.
            group_id: *Secret::<16>::random().ok()?.expose(),
            caps: local_caps(),
            name: settings.name,
        },
    };
    let (role, engine_events, screen) = match settings.peer {
        Some(remote) => {
            let mut config = Config::new(settings.inbox);
            config.auto_accept = settings.auto_accept.then_some(Conflict::KeepBoth);
            config.clipboard = settings.clipboard;
            config.rate_limit = settings.rate_limit;
            config.leases = Arc::clone(&LEASES);
            let (engine, events) = Engine::start(config, public, remote);
            let mut paired = PairedPeers::default();
            paired.add(remote);
            let role = Role::Paired {
                engine,
                remote,
                paired: Mutex::new(paired),
                peer_aes_hw: AtomicBool::new(settings.peer_aes_hw),
            };
            (role, Some(events), None)
        }
        None => (Role::Pairing, None, Some(Screen::open()?)),
    };
    let notices = Arc::<Notices>::default();
    let context = Context::new(local, role, Arc::clone(&notices));
    let (jobs, queue) = mpsc::channel(QUEUE);
    let (cancel, cancelled) = watch::channel(false);
    runtime.spawn(dispatch::run(context, queue, cancelled));
    SESSIONS.insert(Session {
        runtime,
        cancel,
        jobs,
        outbound: tokio::sync::Mutex::new(Outbound {
            engine: engine_events,
            closed: false,
        }),
        pipes: Arc::default(),
        notices,
        fds: Arc::new(Fds::new(spool)),
        pairing: settings.peer.is_none(),
        saves: Arc::new(Semaphore::new(MAX_SAVES)),
        screen: Mutex::new(screen),
    })
}

/// Unknown and already stopped ids are ignored.
pub fn stop(id: u64) {
    if let Some(session) = SESSIONS.remove(id) {
        // Wakes blocked calls and ends the task that owns the engine.
        session.cancel.send_replace(true);
        session.pipes.clear();
        session.fds.clear();
        let mut screen = session
            .screen
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        screen.take();
    }
}

/// `true` means accepted; the outcome arrives as an event.
pub fn command(id: u64, bytes: &[u8]) -> bool {
    let Some(session) = get(id) else {
        return false;
    };
    let mut opened = None;
    let job = match codec::command(bytes) {
        // Pipes change now, so bytes may be pumped as soon as this returns.
        Some(Command::BluetoothOpen {
            request,
            link,
            dialer,
        }) => {
            let cancel = &session.cancel;
            match session.pipes.open(link, || *cancel.borrow()) {
                Some((io, pipe)) => {
                    opened = Some(link);
                    Job::Bluetooth {
                        request,
                        io,
                        dialer,
                        pipe,
                    }
                }
                None => return false,
            }
        }
        Some(Command::BluetoothClose(link)) => return session.pipes.close(link),
        Some(Command::SendFiles(request, title, names)) => match session.fds.take(request, names) {
            Some(items) => Job::SendFiles(request, title, items),
            None => return false,
        },
        Some(Command::AcceptFiles(transfer)) => {
            if session.pairing {
                return false;
            }
            Job::AcceptInto(transfer, session.fds.spool(transfer))
        }
        Some(Command::CancelStaged(request)) => {
            session.fds.cancel_staged(request);
            return true;
        }
        Some(Command::DiscardFile(transfer, file)) => {
            session.fds.discard(transfer, file);
            return true;
        }
        Some(Command::MoveFile(transfer, file, to)) => {
            return session.fds.move_to(transfer, file, &to);
        }
        Some(command) => Job::Command(command),
        None => {
            if let Some(request) = codec::send_files_request(bytes) {
                session.fds.cancel_staged(request);
            }
            return false;
        }
    };
    let queued = session.jobs.try_send(job).is_ok();
    if let (false, Some(link)) = (queued, opened) {
        session.pipes.close(link);
    }
    queued
}

/// A descriptor from Kotlin: a source to send, or with `write` the destination
/// of a ready file. It is closed on failure.
pub fn open_file(id: u64, transfer: u32, index: u32, file: File, write: bool) -> bool {
    let Some(session) = get(id) else {
        return false;
    };
    if !write {
        return session.fds.stage(transfer, index, file);
    }
    let notices = Arc::clone(&session.notices);
    match session.fds.save(transfer, index, file, notices) {
        Some(copy) => {
            let saves = Arc::clone(&session.saves);
            session.runtime.spawn(async move {
                if let Ok(_permit) = saves.acquire_owned().await {
                    let _ = tokio::task::spawn_blocking(copy).await;
                }
            });
            true
        }
        None => false,
    }
}
