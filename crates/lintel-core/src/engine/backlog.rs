//! Control frames waiting for a link's writer, bounded in number and in bytes.

use std::collections::VecDeque;

use crate::wire::{Body, Message};

/// Frames that wait before a link counts as wedged. Bursts of a resume or a
/// large skipped manifest stay far below this.
const FRAMES: usize = 1 << 17;
/// And the memory they may take.
const BYTES: usize = 32 << 20;

#[derive(Default)]
pub(super) struct Backlog {
    queue: VecDeque<Message>,
    bytes: usize,
}

/// What a waiting frame holds on to, near enough.
fn cost(message: &Message) -> usize {
    let body = match &message.body {
        Body::Range(data) => data.len(),
        Body::Clip { bytes, .. } => bytes.len(),
        Body::Offer { title, .. } => title.len(),
        Body::Manifest(entries) => entries
            .iter()
            .map(|e| size_of_val(e).saturating_add(e.path.len()))
            .fold(0, usize::saturating_add),
        _ => 0,
    };
    size_of::<Message>().saturating_add(body)
}

impl Backlog {
    pub fn push(&mut self, message: Message) {
        self.bytes = self.bytes.saturating_add(cost(&message));
        self.queue.push_back(message);
    }

    pub fn pop(&mut self) -> Option<Message> {
        let message = self.queue.pop_front()?;
        self.bytes = self.bytes.saturating_sub(cost(&message));
        Some(message)
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn within_bounds(&self) -> bool {
        self.queue.len() <= FRAMES && self.bytes <= BYTES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_frames_fill_it_long_before_their_number_does() {
        let mut backlog = Backlog::default();
        let mut frames = 0;
        while backlog.within_bounds() {
            let body = Body::Offer {
                entries: 0,
                bytes: 0,
                title: "t".repeat(1 << 20),
            };
            backlog.push(Message::bare(body));
            frames += 1;
        }
        assert_eq!(frames, 32);
        while backlog.pop().is_some() {}
        assert!(backlog.is_empty() && backlog.within_bounds() && backlog.bytes == 0);
    }
}
