//! Pure mapping from `lintel_core::Event` to `UiModel` and `PortEvent`.

use lintel_core::{Direction, Event};

use crate::port::{PortEvent, State, UiModel};
use crate::runtime::pairing::from_transport;

/// Applies a live `lintel_core::Event` to `UiModel` without any I/O or locks.
pub fn apply_core_event(model: &mut UiModel, event: &Event) {
    match event {
        Event::LinkUp { link, channel } => model.apply(PortEvent::LinkUp {
            link: *link,
            channel: from_transport(*channel),
        }),
        Event::LinkDown { link, channel, .. } => model.apply(PortEvent::LinkDown {
            link: *link,
            channel: from_transport(*channel),
        }),
        Event::RekeyNeeded { link, channel } => model.apply(PortEvent::RekeyNeeded {
            link: *link,
            channel: from_transport(*channel),
        }),
        Event::Throughput {
            link,
            channel,
            direction,
            bytes_per_sec,
            idle,
            ..
        } => {
            model.receiving = *direction == Direction::Receive;
            let bps = if *idle { 0 } else { *bytes_per_sec };
            model.apply(PortEvent::Throughput {
                link: *link,
                channel: from_transport(*channel),
                bytes_per_sec: bps,
            });
        }
        Event::Offered {
            title,
            entries,
            bytes,
            ..
        } => {
            model.receiving = true;
            model.apply(PortEvent::Offered {
                title: title.clone(),
                entries: *entries,
                bytes: *bytes,
            });
        }
        Event::Accepted { .. } => {
            model.error = None;
            model.mend();
            model.paused = false;
            model.failed.clear();
            model.verified = 0;
            model.offer = None;
            model.state = State::Active;
        }
        Event::Progress { done, total, .. } => {
            model.apply(PortEvent::Progress {
                done: *done,
                total: *total,
            });
            if *total > 0 && *done >= *total && model.state == State::Active {
                model.state = State::Verifying;
            }
        }
        Event::FileVerified { file, .. } => model.apply(PortEvent::FileVerified { file: *file }),
        Event::FileFailed { file, code, .. } => model.apply(PortEvent::FileFailed {
            file: *file,
            code: *code,
        }),
        Event::TransferComplete { .. } => {
            if model.total > 0 {
                model.done = model.total;
            }
            model.apply(PortEvent::TransferComplete);
        }
        Event::TransferFailed { code, .. } => {
            model.offer = None;
            model.apply(PortEvent::TransferFailed { code: *code });
        }
        // Clipboard bytes stay `Zeroizing<Vec<u8>>` and are written directly to
        // the OS clipboard (then wiped on drop) by `runtime::clipboard`, never
        // copied into `UiModel`.
        Event::Clip { .. } | Event::PeerPaths { .. } => {}
    }
}
