//! Mock data for every state, so Rows C, D and E can run without an engine.

use super::{Channel, Command, PortEvent, State, UiModel, UiPort};

#[derive(Default)]
pub struct MockPort {
    model: UiModel,
}

impl MockPort {
    pub fn in_state(state: State) -> Self {
        let mut port = Self::default();
        port.show(state);
        port
    }

    pub fn show(&mut self, state: State) {
        let mut model = UiModel {
            state: State::Active,
            total: 4_200_000_000,
            ..Default::default()
        };
        for (link, channel, speed) in [
            (1, Channel::Wifi, 96_000_000),
            (2, Channel::Usb, 38_000_000),
        ] {
            model.apply(PortEvent::LinkUp { link, channel });
            model.apply(PortEvent::Throughput {
                link,
                channel,
                bytes_per_sec: speed,
            });
        }
        model.done = match state {
            State::Verifying | State::Done => model.total,
            State::Active | State::Degraded | State::Stalled | State::Failed => 1_300_000_000,
            _ => 0,
        };
        let drop = |link, channel| PortEvent::LinkDown { link, channel };
        match state {
            State::Degraded => model.apply(drop(2, Channel::Usb)),
            State::Stalled => {
                model.apply(drop(1, Channel::Wifi));
                model.apply(drop(2, Channel::Usb));
            }
            State::Done => model.apply(PortEvent::TransferComplete),
            State::Failed => model.apply(PortEvent::TransferFailed { code: 7 }),
            other => model.state = other,
        }
        self.model = model;
    }
}

impl UiPort for MockPort {
    fn command(&mut self, command: Command) {
        match command {
            Command::Send { .. } => self.show(State::Active),
            Command::PauseToggle => self.model.paused = !self.model.paused,
            Command::Abort | Command::Decline { .. } => self.show(State::Idle),
            Command::Hold(true) if self.model.state == State::Idle => {
                self.model.state = State::Held;
            }
            Command::Hold(false) if self.model.state == State::Held => {
                self.model.state = State::Idle;
            }
            // The mock keeps a fixed tray and no peers.
            _ => {}
        }
    }

    fn snapshot(&self) -> UiModel {
        self.model.clone()
    }
}
