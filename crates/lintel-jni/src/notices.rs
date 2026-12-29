//! The bridge's own reports. Pushing never waits: a UI that stops polling loses
//! the oldest rather than stalling a task or the engine. Reports of a saved or
//! waiting file and of a pairing are kept, as nothing would repeat them.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

use crate::events::Notice;

pub const CAPACITY: usize = 1024;

#[derive(Default)]
pub struct Notices {
    queue: Mutex<VecDeque<Notice>>,
    ready: Notify,
}

impl Notices {
    fn lock(&self) -> MutexGuard<'_, VecDeque<Notice>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn push(&self, notice: Notice) {
        let mut queue = self.lock();
        let spare = |n: &Notice| {
            !matches!(
                n,
                Notice::FileReady { .. } | Notice::FileSaved(..) | Notice::Paired { .. }
            )
        };
        if queue.len() >= CAPACITY
            && let Some(oldest) = queue.iter().position(spare)
        {
            queue.remove(oldest);
        }
        queue.push_back(notice);
        drop(queue);
        self.ready.notify_one();
    }

    /// For the one poller. Cancelling it loses nothing.
    pub async fn next(&self) -> Notice {
        loop {
            if let Some(notice) = self.lock().pop_front() {
                return notice;
            }
            self.ready.notified().await;
        }
    }
}
