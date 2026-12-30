//! Embedded offline web portal lifecycle and PC-side browser approval gate.

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use lintel_portal::{ApprovalGate, Portal, PortalConfig, PortalError};

const PORTAL_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PortalSnapshot {
    pub active: bool,
    pub url: String,
    pub fingerprint: String,
    /// `(request_id, ip)` of the browser waiting for an answer.
    pub pending: Option<(u64, String)>,
    pub remaining_secs: u64,
    pub code: String,
    pub connected: Option<String>,
    pub received: u32,
}

static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct GateState {
    /// The one request on screen; later browsers wait for it to be resolved.
    pending: Option<(u64, IpAddr)>,
    /// Answer for `pending`.
    decision: Option<bool>,
    closed: bool,
}

/// Bridges `lintel-portal`'s blocking `ApprovalGate` to the Slint UI prompt.
pub struct UiApprovalGate {
    state: Mutex<GateState>,
    cvar: Condvar,
    timeout: Duration,
    notify: Arc<dyn Fn() + Send + Sync>,
}

impl UiApprovalGate {
    pub fn new(timeout: Duration, notify: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            state: Mutex::new(GateState::default()),
            cvar: Condvar::new(),
            timeout,
            notify,
        }
    }

    pub fn pending(&self) -> Option<(u64, IpAddr)> {
        // An answered request is gone, so a second tap cannot reach the next one.
        let s = self.state.lock().ok()?;
        s.pending.filter(|_| s.decision.is_none())
    }

    /// Ignored unless `request_id` is the request currently on screen.
    pub fn answer(&self, request_id: u64, allow: bool) {
        if let Ok(mut s) = self.state.lock()
            && s.pending.is_some_and(|(id, _)| id == request_id)
            && s.decision.is_none()
        {
            s.decision = Some(allow);
            self.cvar.notify_all();
        }
        (self.notify)();
    }

    pub fn close(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.closed = true;
            self.cvar.notify_all();
        }
    }
}

impl ApprovalGate for UiApprovalGate {
    fn allow_browser(&self, ip: IpAddr) -> bool {
        let deadline = Instant::now() + self.timeout;
        let Ok(s) = self.state.lock() else { return false };
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok((mut s, _)) =
            self.cvar.wait_timeout_while(s, left, |s| s.pending.is_some() && !s.closed)
        else {
            return false;
        };
        if s.closed || s.pending.is_some() {
            return false;
        }
        let request_id = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
        s.pending = Some((request_id, ip));
        s.decision = None;
        drop(s);
        (self.notify)();

        let Ok(s) = self.state.lock() else { return false };
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok((mut s, _)) =
            self.cvar.wait_timeout_while(s, left, |s| s.decision.is_none() && !s.closed)
        else {
            return false;
        };
        let allowed = !s.closed && s.decision.take().unwrap_or(false);
        s.pending = None;
        self.cvar.notify_all();
        drop(s);
        (self.notify)();
        allowed
    }
}

pub struct PortalManager {
    portal: Option<Portal>,
    gate: Option<Arc<UiApprovalGate>>,
    bound_ip: Option<IpAddr>,
    inbox: PathBuf,
    offered: Vec<PathBuf>,
    started_at: Option<Instant>,
    notify: Arc<dyn Fn() + Send + Sync>,
}

impl PortalManager {
    /// Counts from the next time the page is opened.
    pub fn set_inbox(&mut self, inbox: PathBuf) { self.inbox = inbox; }

    pub fn new(inbox: PathBuf, notify: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            portal: None,
            gate: None,
            bound_ip: None,
            inbox,
            offered: Vec::new(),
            started_at: None,
            notify,
        }
    }

    pub fn is_running(&self) -> bool {
        self.portal.is_some()
    }

    pub fn set_offered(&mut self, offered: Vec<PathBuf>) {
        if let Some(portal) = &self.portal { portal.offer(offered.clone()); }
        self.offered = offered;
    }

    pub async fn start(&mut self, bind_ip: IpAddr) -> Result<(), PortalError> {
        self.stop();
        let _ = std::fs::create_dir_all(&self.inbox);
        let mut cfg = PortalConfig::new(bind_ip, self.inbox.clone());
        cfg.offered = self.offered.clone();
        let gate = Arc::new(UiApprovalGate::new(cfg.approval_timeout, self.notify.clone()));
        let portal = Portal::start(cfg, gate.clone()).await?;
        self.portal = Some(portal);
        self.gate = Some(gate);
        self.bound_ip = Some(bind_ip);
        self.started_at = Some(Instant::now());
        (self.notify)();
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(gate) = self.gate.take() {
            gate.close();
        }
        self.portal = None;
        self.bound_ip = None;
        self.started_at = None;
        (self.notify)();
    }

    pub fn answer(&self, request_id: u64, allow: bool) {
        if let Some(gate) = &self.gate {
            gate.answer(request_id, allow);
        }
    }

    /// Restarts cleanly if the approved local IP changed, `needs_refresh` triggers, or
    /// the code ran out: what the sheet shows always works.
    pub async fn refresh_if_needed(&mut self, current_ip: Option<IpAddr>) {
        let Some(portal) = &self.portal else { return };
        let Some(ip) = current_ip else {
            self.stop();
            return;
        };
        if self.bound_ip != Some(ip) || portal.tls().needs_refresh(ip) || !portal.is_open() {
            let _ = self.start(ip).await;
        }
    }

    pub fn snapshot(&self) -> PortalSnapshot {
        let Some(portal) = &self.portal else {
            return PortalSnapshot::default();
        };
        let elapsed = self
            .started_at
            .map(|t| t.elapsed())
            .unwrap_or(Duration::ZERO);
        let remaining_secs = PORTAL_TTL.saturating_sub(elapsed).as_secs();
        let pending = self
            .gate
            .as_ref()
            .and_then(|g| g.pending())
            .map(|(id, ip)| (id, ip.to_string()));
        PortalSnapshot {
            active: true,
            url: portal.url().to_string(),
            fingerprint: portal.tls().fingerprint(),
            pending,
            remaining_secs,
            code: portal.code().to_string(),
            connected: portal.connected().map(|ip| ip.to_string()),
            received: portal.received(),
        }
    }
}
