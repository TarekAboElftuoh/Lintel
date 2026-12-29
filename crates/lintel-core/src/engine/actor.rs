//! The engine's event loop.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinSet;

use super::links::{Inbound, Port};
use super::paths::PathsState;
use super::{Command, Config};
use crate::bond::Group;
use crate::clip::ClipReceiver;
use crate::events::Events;
use crate::pacer::Pacer;
use crate::recv::Receiver;
use crate::scheduler::Scheduler;
use crate::send::Sender;
use crate::session::{LinkId, Outbox};

/// Files flushed to disk at once, off this thread.
const MAX_SYNCS: usize = 8;
const TICK: Duration = Duration::from_millis(20);
const REPORT_NS: u64 = 250_000_000;

pub(super) struct Actor {
    pub(super) local: [u8; 32],
    pub(super) peer: [u8; 32],
    pub(super) ports: BTreeMap<LinkId, Port>,
    pub(super) group: Group,
    pub(super) next_link: LinkId,
    pub(super) sched: Scheduler,
    pub(super) senders: HashMap<u32, Sender>,
    pub(super) receiver: Receiver,
    /// Cancelled ids, repeated on new links (protocol §8.4).
    pub(super) aborted: VecDeque<u32>,
    pub(super) paused: HashSet<u32>,
    /// `CREDIT` kept back for paused incoming transfers, per link.
    pub(super) withheld: HashMap<(u32, LinkId), u64>,
    pub(super) clip: ClipReceiver,
    pub(super) clip_id: u32,
    pub(super) pacer: Pacer,
    pub(super) events: Events,
    pub(super) out: Outbox,
    pub(super) epoch: Instant,
    pub(super) wake: Arc<Notify>,
    /// When file bytes last moved, and whether that was just now.
    pub(super) moved_at: u64,
    pub(super) moving: Arc<AtomicBool>,
    pub(super) paths: PathsState,
    /// When control frames were last repeated, and whether more are waiting.
    pub(super) resent_at: Option<u64>,
    pub(super) resend_due: bool,
}

impl Actor {
    pub fn new(config: Config, local: [u8; 32], peer: [u8; 32], events: Events) -> Self {
        let receiver = Receiver::new(local, peer, config.inbox, config.leases, config.auto_accept);
        Self {
            local,
            peer,
            ports: BTreeMap::new(),
            group: Group::default(),
            next_link: 0,
            sched: Scheduler::default(),
            senders: HashMap::new(),
            receiver,
            aborted: VecDeque::new(),
            paused: HashSet::new(),
            withheld: HashMap::new(),
            clip: ClipReceiver::new(config.clipboard),
            clip_id: 0,
            pacer: Pacer::new(config.rate_limit),
            events,
            out: Vec::new(),
            epoch: Instant::now(),
            wake: Arc::default(),
            moved_at: 0,
            moving: Arc::default(),
            paths: PathsState::default(),
            resent_at: None,
            resend_due: false,
        }
    }

    pub(super) fn now(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    pub async fn run(
        mut self,
        mut commands: mpsc::Receiver<Command>,
        mut gone: oneshot::Receiver<()>,
    ) {
        let (inbound_tx, mut inbound) = mpsc::channel(64);
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let wake = Arc::clone(&self.wake);
        let mut reported = 0;
        let mut syncs = JoinSet::new();
        loop {
            // Ordered so that a flood of frames starves neither shutdown, the
            // user nor the timer. `wake` is last: hashing re-arms it.
            let mut ticked = false;
            tokio::select! {
                biased;
                _ = &mut gone => break,
                command = commands.recv() => {
                    let Some(command) = command else { break };
                    self.sched.set_clock(self.now());
                    self.command(command, &inbound_tx);
                }
                _ = tick.tick() => {
                    let now = self.now();
                    self.sched.set_clock(now);
                    self.liveness(now);
                    if now.saturating_sub(reported) >= REPORT_NS {
                        self.report(now - reported);
                        reported = now;
                    }
                    self.receiver.retry_commits(&mut self.out, &mut self.events);
                    self.events.flush();
                    ticked = true;
                }
                Some(done) = syncs.join_next(), if !syncs.is_empty() => {
                    if let Ok((ticket, result)) = done {
                        self.sched.set_clock(self.now());
                        self.receiver.synced(ticket, result, &mut self.out, &mut self.events);
                    }
                }
                message = inbound.recv() => {
                    self.sched.set_clock(self.now());
                    match message {
                        Some(Inbound::Record(link, messages)) => self.record(link, messages),
                        Some(Inbound::Down(link, violation)) => self.down(link, violation),
                        None => {}
                    }
                }
                _ = wake.notified() => self.sched.set_clock(self.now()),
            }
            while syncs.len() < MAX_SYNCS
                && let Some((ticket, file)) =
                    self.receiver.next_sync(&mut self.out, &mut self.events)
            {
                syncs.spawn_blocking(move || (ticket, file.sync_all()));
            }
            self.pump();
            // The next tick is due a full period after the work, so slow
            // disk work cannot keep the timer ahead of the inbound frames.
            if ticked {
                tick.reset();
            }
        }
        for (_, port) in std::mem::take(&mut self.ports) {
            port.kill();
        }
    }
}
