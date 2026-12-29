//! The two tasks of a link.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::Duration;

use lintel_crypto::Channel;
use lintel_proto::TransportChannel;
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::pacer::RecvCredit;
use crate::session::LinkId;
use crate::transport::{LinkReader, LinkWriter, SecureLink};
use crate::wire::{Body, Message};

/// Data units queued ahead of the socket.
const DATA_QUEUE: usize = 4;
/// Control frames handed to the writer at once.
const CONTROL_QUEUE: usize = 4096;
/// Frames waiting behind those before a link counts as wedged. Bursts of a
/// resume or a large skipped manifest stay far below this.
const BACKLOG: usize = 1 << 17;
/// Time a violating peer gets to take `ERROR(12)`.
const CLOSE_DEADLINE: Duration = Duration::from_secs(1);

pub(super) enum Inbound {
    Record(LinkId, Vec<Message>),
    /// The link failed. `violation` asks for `ERROR(12)` before closing.
    Down(LinkId, bool),
}

pub(super) struct Port {
    pub kind: TransportChannel,
    pub peer_caps: u32,
    control: mpsc::Sender<Message>,
    backlog: VecDeque<Message>,
    pub data: mpsc::Sender<Message>,
    pub credit: RecvCredit,
    pub meter: super::report::Meter,
    rekey_asked: bool,
    channel: Arc<Channel>,
    /// Records read but not yet handled.
    pending: Arc<AtomicUsize>,
    fatal: oneshot::Sender<Message>,
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
}

impl Port {
    pub fn open(
        id: LinkId,
        link: SecureLink,
        inbound: mpsc::Sender<Inbound>,
        wake: Arc<Notify>,
        moving: Arc<AtomicBool>,
    ) -> Self {
        let SecureLink {
            reader,
            writer,
            peer,
            ..
        } = link;
        let peer_caps = peer.caps;
        let (kind, channel) = (writer.kind, Arc::clone(&writer.channel));
        let (control, control_rx) = mpsc::channel(CONTROL_QUEUE);
        let (data, data_rx) = mpsc::channel(DATA_QUEUE);
        let (fatal, fatal_rx) = oneshot::channel();
        let pending = Arc::new(AtomicUsize::new(0));
        let down = inbound.clone();
        let queues = Queues {
            fatal: fatal_rx,
            control: control_rx,
            data: data_rx,
            moving,
        };
        Self {
            kind,
            peer_caps,
            control,
            backlog: VecDeque::new(),
            data,
            credit: RecvCredit::new(kind),
            meter: super::report::Meter::default(),
            rekey_asked: false,
            channel,
            fatal,
            reader: tokio::spawn(read_loop(id, reader, inbound, Arc::clone(&pending))),
            writer: tokio::spawn(write_loop(id, writer, queues, down, wake)),
            pending,
        }
    }

    /// Queues a control frame. `false` means the link is wedged.
    pub fn push(&mut self, message: Message) -> bool {
        self.backlog.push_back(message);
        self.drain();
        self.backlog.len() <= BACKLOG
    }

    /// Hands queued frames to the writer, in order, while it has room.
    pub fn drain(&mut self) {
        while !self.backlog.is_empty() {
            let Ok(permit) = self.control.try_reserve() else {
                return;
            };
            if let Some(message) = self.backlog.pop_front() {
                permit.send(message);
            }
        }
    }

    pub fn taken(&self) {
        self.pending.fetch_sub(1, SeqCst);
    }

    /// Frames from this link are still waiting to be handled.
    pub fn unread(&self) -> bool {
        self.pending.load(SeqCst) > 0
    }

    /// True once, when the link's keys are due for replacement.
    pub fn rekey_due(&mut self) -> bool {
        let due = !self.rekey_asked && self.channel.needs_rekey(std::time::Instant::now());
        self.rekey_asked |= due;
        due
    }

    pub fn rekeying(&self) -> bool {
        self.rekey_asked
    }

    /// Drops the link at once; nothing more is sent.
    pub fn kill(self) {
        self.channel.close();
        self.reader.abort();
        self.writer.abort();
    }

    /// Drops what is queued, tries to send `last`, and closes by the deadline
    /// even if the peer has stopped reading.
    pub fn close_after_flush(self, last: Message) {
        self.reader.abort();
        let _ = self.fatal.send(last);
        let (channel, mut writer) = (self.channel, self.writer);
        tokio::spawn(async move {
            if tokio::time::timeout(CLOSE_DEADLINE, &mut writer)
                .await
                .is_err()
            {
                channel.close();
                writer.abort();
            }
        });
    }
}

async fn read_loop(
    id: LinkId,
    mut reader: LinkReader,
    inbound: mpsc::Sender<Inbound>,
    pending: Arc<AtomicUsize>,
) {
    loop {
        match reader.recv().await {
            Ok(messages) => {
                pending.fetch_add(1, SeqCst);
                if inbound.send(Inbound::Record(id, messages)).await.is_err() {
                    return;
                }
            }
            Err(e) => {
                // A bad record closed the channel already, so nothing is sent.
                let violation =
                    !reader.channel.is_closed() && !matches!(e, crate::error::CoreError::Io(_));
                let _ = inbound.send(Inbound::Down(id, violation)).await;
                return;
            }
        }
    }
}

struct Queues {
    fatal: oneshot::Receiver<Message>,
    control: mpsc::Receiver<Message>,
    data: mpsc::Receiver<Message>,
    moving: Arc<AtomicBool>,
}

/// Control frames preempt queued data. An idle writer sends `PING` by itself,
/// so a slow disk in the engine does not look like a dead link to the peer.
async fn write_loop(
    id: LinkId,
    mut writer: LinkWriter,
    mut queues: Queues,
    down: mpsc::Sender<Inbound>,
    wake: Arc<Notify>,
) {
    loop {
        // While bytes move, the peer should notice a lost radio soon.
        let idle = Duration::from_millis(match writer.kind {
            TransportChannel::BluetoothRfcomm => 1_000,
            _ if queues.moving.load(SeqCst) => 100,
            _ => 250,
        });
        let message = tokio::select! {
            biased;
            Ok(last) = &mut queues.fatal => {
                let _ = writer.send(&last).await;
                break;
            }
            m = queues.control.recv() => {
                // Room for the backlog.
                if queues.control.is_empty() {
                    wake.notify_one();
                }
                m
            }
            m = queues.data.recv() => {
                wake.notify_one();
                m
            }
            () = tokio::time::sleep(idle) => Some(Message::bare(Body::Ping([0; 8]))),
        };
        let Some(message) = message else {
            break;
        };
        if writer.send(&message).await.is_err() {
            let _ = down.send(Inbound::Down(id, false)).await;
            break;
        }
    }
    writer.close().await;
}
