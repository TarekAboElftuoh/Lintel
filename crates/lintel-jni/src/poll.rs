//! One event at a time for Kotlin: the bridge's reports, then the engine's.

use std::time::Duration;

use lintel_core::Event;
use tokio::sync::mpsc;
use zeroize::Zeroize;

use crate::events::{self, Bytes, Notice};
use crate::session::{self, Session};

pub struct Outbound {
    /// `None` on a pairing screen, which has no engine.
    pub engine: Option<mpsc::Receiver<Event>>,
    pub closed: bool,
}

impl Drop for Outbound {
    fn drop(&mut self) {
        // Unread clipboard text is wiped as each event is dropped.
        if let Some(engine) = &mut self.engine {
            engine.close();
            while engine.try_recv().is_ok() {}
        }
    }
}

/// Waits up to `timeout` for one event.
pub fn poll(id: u64, timeout: Duration) -> Option<Bytes> {
    let session = session::get(id)?;
    let mut cancelled = session.cancel.subscribe();
    session.runtime.block_on(async {
        let next = async {
            let mut outbound = session.outbound.lock().await;
            next_event(&session, &mut outbound).await
        };
        tokio::select! {
            biased;
            _ = cancelled.wait_for(|&stopped| stopped) => None,
            event = tokio::time::timeout(timeout, next) => event.ok(),
        }
    })
}

async fn next_event(session: &Session, out: &mut Outbound) -> Bytes {
    let engine = async {
        match &mut out.engine {
            Some(engine) if !out.closed => engine.recv().await,
            _ => std::future::pending().await,
        }
    };
    // Biased so a request's outcome precedes the traffic it causes.
    let event = tokio::select! {
        biased;
        notice = session.notices.next() => return events::notice(&notice),
        event = engine => event,
    };
    let Some(mut event) = event else {
        out.closed = true;
        return events::notice(&Notice::Closed);
    };
    let bytes = events::event(&event);
    session.fds.observe(&event, &session.notices);
    if let Event::Clip { bytes: clip, .. } = &mut event {
        clip.zeroize();
    }
    bytes
}
