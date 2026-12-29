//! Typed telemetry for the UI (Slint and Android JNI). The queue is bounded:
//! throughput and progress are dropped when the UI lags, the rest waits.

use std::collections::VecDeque;

use lintel_proto::TransportChannel;
use tokio::sync::mpsc;
use zeroize::Zeroizing;

use crate::session::LinkId;
use crate::wire::PeerPath;

const QUEUE: usize = 1024;

/// Which way a link's bytes are moving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Counted when the peer acknowledges them.
    Send,
    /// Counted when they are on disk.
    Receive,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Event {
    LinkUp {
        link: LinkId,
        channel: TransportChannel,
    },
    /// Dial a new link of this type; it replaces this one.
    RekeyNeeded {
        link: LinkId,
        channel: TransportChannel,
    },
    /// `requeued` bytes were unacknowledged and move to other links.
    LinkDown {
        link: LinkId,
        channel: TransportChannel,
        requeued: u64,
    },
    Throughput {
        link: LinkId,
        channel: TransportChannel,
        direction: Direction,
        bytes_per_sec: u64,
        /// Share of all current throughput this way, in thousandths.
        share_permille: u16,
        /// File bytes this link has carried this way since it came up.
        total: u64,
        /// Nothing acknowledged for 500 ms (2 s on Bluetooth).
        idle: bool,
    },
    Offered {
        transfer: u32,
        title: String,
        entries: u32,
        bytes: u64,
    },
    /// The offer was accepted, by the peer or by us.
    Accepted {
        transfer: u32,
    },
    Progress {
        transfer: u32,
        done: u64,
        total: u64,
    },
    /// Sender and receiver both report it once the file root matched.
    FileVerified {
        transfer: u32,
        file: u32,
    },
    FileFailed {
        transfer: u32,
        file: u32,
        /// Relative path; empty if the peer's path was itself refused.
        path: String,
        code: u16,
    },
    TransferComplete {
        transfer: u32,
    },
    TransferFailed {
        transfer: u32,
        code: u16,
    },
    /// `kind` 1 is UTF-8 text, 2 is PNG.
    Clip {
        kind: u8,
        bytes: Zeroizing<Vec<u8>>,
    },
    /// Authenticated peer listening addresses from `PATHS` (protocol §6).
    PeerPaths {
        paths: Vec<PeerPath>,
    },
}

impl Event {
    fn terminal(&self) -> bool {
        matches!(
            self,
            Self::TransferComplete { .. } | Self::TransferFailed { .. }
        )
    }

    fn droppable(&self) -> bool {
        matches!(self, Self::Throughput { .. } | Self::Progress { .. })
    }
}

/// The engine's side of the queue. It never blocks the engine.
pub struct Events {
    tx: mpsc::Sender<Event>,
    waiting: VecDeque<Event>,
}

impl Events {
    pub fn new() -> (Self, mpsc::Receiver<Event>) {
        let (tx, rx) = mpsc::channel(QUEUE);
        (
            Self {
                tx,
                waiting: VecDeque::new(),
            },
            rx,
        )
    }

    pub fn emit(&mut self, event: Event) {
        self.flush();
        if self.waiting.is_empty() {
            if let Err(mpsc::error::TrySendError::Full(e)) = self.tx.try_send(event)
                && !e.droppable()
            {
                self.waiting.push_back(e);
            }
        } else if !event.droppable() {
            // Bounded even if the UI never reads: per-file notices go first,
            // then the oldest event that is not an outcome.
            if self.waiting.len() >= QUEUE {
                let notice = |e: &Event| matches!(e, Event::FileVerified { .. });
                let at = self
                    .waiting
                    .iter()
                    .position(notice)
                    .or_else(|| self.waiting.iter().position(|e| !e.terminal()));
                if at.is_none() && !event.terminal() {
                    return;
                }
                self.waiting.remove(at.unwrap_or(0));
            }
            self.waiting.push_back(event);
        }
    }

    /// Events wait for room in the channel.
    pub fn backlogged(&self) -> bool {
        !self.waiting.is_empty()
    }

    pub fn flush(&mut self) {
        while !self.waiting.is_empty() {
            let Ok(permit) = self.tx.try_reserve() else {
                return;
            };
            if let Some(event) = self.waiting.pop_front() {
                permit.send(event);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalled_ui_cannot_grow_the_queue() {
        let (mut events, _rx) = Events::new();
        for transfer in 0..3 * QUEUE as u32 {
            events.emit(Event::TransferComplete { transfer });
        }
        assert_eq!(events.waiting.len(), QUEUE);
    }
}
