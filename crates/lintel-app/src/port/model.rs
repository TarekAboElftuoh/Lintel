//! One latest-value model, folded from events. No I/O, no engine lock.

use super::live::LiveView;
use super::state::{Channel, State};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Route {
    /// Ids of this channel's live links.
    pub links: Vec<(u32, u64)>,
    pub severed: bool,
}

impl Route {
    /// Linked now, or lost during this transfer.
    pub fn present(&self) -> bool {
        self.severed || !self.links.is_empty()
    }

    pub fn bytes_per_sec(&self) -> u64 {
        self.links.iter().map(|(_, speed)| speed).sum()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortEvent {
    LinkUp {
        link: u32,
        channel: Channel,
    },
    LinkDown {
        link: u32,
        channel: Channel,
    },
    Throughput {
        link: u32,
        channel: Channel,
        bytes_per_sec: u64,
    },
    Progress {
        done: u64,
        total: u64,
    },
    TransferComplete,
    TransferFailed {
        code: u16,
    },
    Offered {
        title: String,
        entries: u32,
        bytes: u64,
    },
    FileVerified {
        file: u32,
    },
    FileFailed {
        file: u32,
        code: u16,
    },
    RekeyNeeded {
        link: u32,
        channel: Channel,
    },
    Clip {
        kind: u8,
        bytes: zeroize::Zeroizing<Vec<u8>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub title: String,
    pub entries: u32,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiModel {
    pub state: State,
    pub routes: [Route; 4],
    pub done: u64,
    pub total: u64,
    pub paused: bool,
    pub receiving: bool,
    pub error: Option<u16>,
    pub offer: Option<Offer>,
    pub verified: u32,
    /// Files skipped, with their error codes.
    pub failed: Vec<(u32, u16)>,
    /// The last clipboard received: `(kind, bytes)`.
    pub clip: Option<(u8, zeroize::Zeroizing<Vec<u8>>)>,
    /// Present when backed by `LivePort`; `None` in `MockPort` preview mode.
    pub live: Option<LiveView>,
}

impl UiModel {
    /// Blueprint 1.4: a paused transfer is `stalled`.
    pub fn shown_state(&self) -> State {
        if self.paused && self.state.transferring() {
            State::Stalled
        } else {
            self.state
        }
    }

    /// A transfer runs, or waits for an answer: no moment to restart.
    pub fn busy(&self) -> bool {
        self.state.transferring() || matches!(self.state, State::Waiting | State::Verifying | State::Pairing)
    }

    /// A new transfer, or none: earlier breaks are over.
    pub fn mend(&mut self) {
        self.routes.iter_mut().for_each(|r| r.severed = false);
    }

    /// Why a file of this transfer is not there. One that was skipped because it
    /// exists already (10) is no fault.
    pub fn fault(&self) -> Option<u16> {
        self.failed.iter().map(|(_, code)| *code).find(|code| *code != 10)
    }

    pub fn apply(&mut self, event: PortEvent) {
        match event {
            PortEvent::LinkUp { link, channel } => {
                let route = &mut self.routes[channel as usize];
                route.severed = false;
                route.links.push((link, 0));
                self.settle();
            }
            PortEvent::LinkDown { link, channel } => {
                let transferring = self.state.transferring();
                let route = &mut self.routes[channel as usize];
                route.links.retain(|(id, _)| *id != link);
                // Severed only when the channel's last link drops mid-transfer.
                route.severed |= transferring && route.links.is_empty();
                self.settle();
            }
            PortEvent::Throughput {
                link,
                channel,
                bytes_per_sec,
            } => {
                let links = &mut self.routes[channel as usize].links;
                if let Some(entry) = links.iter_mut().find(|(id, _)| *id == link) {
                    entry.1 = bytes_per_sec;
                }
            }
            // Progress may be dropped, so it never implies `done`.
            PortEvent::Progress { done, total } => (self.done, self.total) = (done, total),
            PortEvent::TransferComplete => match self.fault() {
                None => self.state = State::Done,
                Some(code) => (self.state, self.error) = (State::Failed, Some(code)),
            },
            // 1 cancelled and 2 declined are not failures.
            PortEvent::TransferFailed {
                code: code @ (1 | 2),
            } => {
                self.state = State::Idle;
                self.error = Some(code);
            }
            PortEvent::TransferFailed { code } => {
                self.state = State::Failed;
                self.error = Some(code);
                for route in &mut self.routes {
                    // A route that was never there did not fail.
                    route.severed = route.present();
                }
            }
            PortEvent::Offered {
                title,
                entries,
                bytes,
            } => {
                self.offer = Some(Offer {
                    title,
                    entries,
                    bytes,
                });
            }
            PortEvent::FileVerified { .. } => self.verified += 1,
            PortEvent::FileFailed { file, code } => self.failed.push((file, code)),
            // The engine dials the replacement; `LinkUp` then `LinkDown` follow.
            PortEvent::RekeyNeeded { .. } => {}
            PortEvent::Clip { kind, bytes } => self.clip = Some((kind, bytes)),
        }
    }

    fn settle(&mut self) {
        if !self.state.transferring() {
            return;
        }
        let any_live = self.routes.iter().any(|r| !r.links.is_empty());
        self.state = if !any_live {
            State::Stalled
        } else if self.routes.iter().any(|r| r.severed) {
            State::Degraded
        } else {
            State::Active
        };
    }
}
