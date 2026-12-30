//! The writing task of a link, and the rhythm it keeps when it has nothing to
//! say (protocol §8.6).

use std::sync::Arc;
use std::time::Duration;

use lintel_proto::TransportChannel;
use tokio::sync::{Notify, mpsc, oneshot, watch};

use super::links::Inbound;
use crate::session::LinkId;
use crate::transport::{BATCH, LinkWriter};
use crate::wire::{Body, Message};

/// Longest silence with nothing going on, for a peer that can be told of it.
const QUIET: Duration = Duration::from_secs(5);

pub(super) struct Queues {
    pub fatal: oneshot::Receiver<Message>,
    pub control: mpsc::Receiver<Message>,
    pub data: mpsc::Receiver<Message>,
    /// Something is going on: the peer should notice a lost link soon.
    pub brisk: watch::Receiver<bool>,
    /// The peer understands `CADENCE`.
    pub declares: bool,
}

/// Longest this end stays silent. A peer that cannot be told keeps the old pace.
fn rhythm(kind: TransportChannel, brisk: bool, declares: bool) -> Duration {
    match kind {
        _ if !brisk && declares => QUIET,
        TransportChannel::BluetoothRfcomm => Duration::from_secs(1),
        _ if brisk => Duration::from_millis(100),
        _ => Duration::from_millis(250),
    }
}

/// `CADENCE` goes out before the rhythm changes, so the peer never expects more
/// than it gets. Speeding up also sends a `PING`, to be answered at once.
async fn announce(writer: &mut LinkWriter, pace: Duration, faster: bool) -> bool {
    let max_silence_ms = u32::try_from(pace.as_millis()).unwrap_or(u32::MAX);
    let cadence = Message::bare(Body::Cadence { max_silence_ms });
    if writer.send(&cadence).await.is_err() {
        return false;
    }
    !faster || writer.send(&Message::bare(Body::Ping([0; 8]))).await.is_ok()
}

/// Writes `first` together with what waits behind it, control frames first. It
/// never waits for more, so a lone frame leaves as soon as it always did.
async fn write_with_waiting(
    writer: &mut LinkWriter,
    first: Message,
    queues: &mut Queues,
    wake: &Notify,
) -> bool {
    let mut next = Some(first);
    while let Some(message) = next.take() {
        if writer.queue(&message).is_err() {
            return false;
        }
        // A slow radio gets one record at a time: control must not wait behind more.
        if writer.kind != TransportChannel::BluetoothRfcomm && writer.queued() < BATCH {
            next = queues.control.try_recv().ok();
            if next.is_none() {
                next = queues.data.try_recv().ok();
                if next.is_some() {
                    wake.notify_one();
                }
            } else if queues.control.is_empty() {
                wake.notify_one();
            }
        }
    }
    writer.flush().await.is_ok()
}

/// Control frames preempt queued data. An idle writer sends `PING` by itself,
/// so a slow disk in the engine does not look like a dead link to the peer.
pub(super) async fn write_loop(
    id: LinkId,
    mut writer: LinkWriter,
    mut queues: Queues,
    down: mpsc::Sender<Inbound>,
    wake: Arc<Notify>,
) {
    let mut declared = None;
    loop {
        let brisk = *queues.brisk.borrow_and_update();
        let idle = rhythm(writer.kind, brisk, queues.declares);
        if queues.declares && declared != Some(idle) {
            let faster = declared.is_some_and(|old| idle < old);
            declared = Some(idle);
            if !announce(&mut writer, idle, faster).await {
                let _ = down.send(Inbound::Down(id, false)).await;
                break;
            }
        }
        let message = tokio::select! {
            biased;
            Ok(last) = &mut queues.fatal => {
                let _ = writer.send(&last).await;
                break;
            }
            Ok(()) = queues.brisk.changed() => continue,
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
        if !write_with_waiting(&mut writer, message, &mut queues, &wake).await {
            let _ = down.send(Inbound::Down(id, false)).await;
            break;
        }
    }
    writer.close().await;
}
