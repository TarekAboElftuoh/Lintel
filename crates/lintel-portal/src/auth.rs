//! Single-use token, one session cookie, and the PC-side approval state.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lintel_crypto::{Backoff, SourceKey};
use lintel_proto::Secret;
use ring::rand::{SecureRandom, SystemRandom};
use zeroize::Zeroizing;

use crate::PortalError;

pub(crate) const IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
pub(crate) const HARD_CAP: Duration = Duration::from_secs(2 * 60 * 60);

/// Asks the person at the PC "Allow browser from `ip`?". Runs on a blocking
/// thread; no answer within the timeout means no. Implementations must
/// still return eventually, or runtime shutdown waits for them.
pub trait ApprovalGate: Send + Sync + 'static {
    fn allow_browser(&self, ip: IpAddr) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Approval {
    Pending,
    Approved,
    Denied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Wait this long before the next try.
    Backoff(Duration),
    Unauthorized,
}

struct Session {
    cookie: Secret<32>,
    ip: IpAddr,
    created: Instant,
    last_used: Instant,
    approval: Approval,
}

impl Session {
    fn expired(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.created) >= HARD_CAP
            || now.saturating_duration_since(self.last_used) >= IDLE_TIMEOUT
    }
}

struct State {
    token: Option<Secret<32>>,
    minted: Instant,
    session: Option<Session>,
    backoff: Backoff<SourceKey>,
}

pub(crate) struct Auth(Mutex<State>);

pub(crate) fn random_secret() -> Result<Secret<32>, PortalError> {
    Secret::try_init(|bytes| {
        SystemRandom::new()
            .fill(bytes)
            .map_err(|_| PortalError::Random)
    })
}

pub(crate) fn hex(bytes: &[u8]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(bytes.len() * 2));
    for byte in bytes {
        for nibble in [byte >> 4, byte & 0x0f] {
            out.push(char::from_digit(u32::from(nibble), 16).unwrap_or('0'));
        }
    }
    out
}

fn unhex(text: &[u8]) -> Option<Secret<32>> {
    if text.len() != 64 {
        return None;
    }
    Secret::try_init(|out| {
        for (slot, pair) in out.iter_mut().zip(text.as_chunks::<2>().0) {
            let high = char::from(pair[0]).to_digit(16).ok_or(())?;
            let low = char::from(pair[1]).to_digit(16).ok_or(())?;
            *slot = u8::try_from(high << 4 | low).map_err(|_| ())?;
        }
        Ok::<(), ()>(())
    })
    .ok()
}

impl Auth {
    pub(crate) fn new(token: Secret<32>, now: Instant) -> Self {
        Self(Mutex::new(State {
            token: Some(token),
            minted: now,
            session: None,
            backoff: Backoff::default(),
        }))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Burns the token and opens a `Pending` session. Returns the cookie value.
    pub(crate) fn exchange(
        &self,
        peer: SocketAddr,
        offered: &[u8],
        now: Instant,
    ) -> Result<Zeroizing<String>, Refused> {
        let mut state = self.lock();
        let key = SourceKey::from(peer);
        state.backoff.check(&key, now).map_err(Refused::Backoff)?;
        if now.saturating_duration_since(state.minted) >= IDLE_TIMEOUT {
            state.token = None;
        }
        let matches = match (unhex(offered), &state.token) {
            (Some(offered), Some(token)) => token.ct_eq_bool(&offered),
            _ => false,
        };
        if !matches {
            state.backoff.record_failure(key, now);
            return Err(Refused::Unauthorized);
        }
        let cookie = random_secret().map_err(|_| Refused::Unauthorized)?;
        let value = hex(cookie.expose());
        state.token = None;
        state.backoff.record_success(&key);
        state.session = Some(Session {
            cookie,
            ip: peer.ip(),
            created: now,
            last_used: now,
            approval: Approval::Pending,
        });
        Ok(value)
    }

    /// Verifies the cookie. `touch` restarts the idle timer of an approved one.
    /// Matches an active session before `/64` backoff so LAN peers cannot lock
    /// out an already-authenticated browser on shared IPv6 ULA prefixes.
    pub(crate) fn check(
        &self,
        peer: SocketAddr,
        cookie: Option<&str>,
        now: Instant,
        touch: bool,
    ) -> Result<Approval, Refused> {
        let mut state = self.lock();
        if state.session.as_ref().is_some_and(|s| s.expired(now)) {
            state.session = None;
        }
        if let Some(offered) = cookie.and_then(|c| unhex(c.as_bytes()))
            && let Some(s) = &mut state.session
            && s.ip == peer.ip()
            && s.cookie.ct_eq_bool(&offered)
        {
            if touch && s.approval == Approval::Approved {
                s.last_used = now;
            }
            return Ok(s.approval);
        }
        let key = SourceKey::from(peer);
        state.backoff.check(&key, now).map_err(Refused::Backoff)?;
        if cookie.is_some() {
            state.backoff.record_failure(key, now);
        }
        Err(Refused::Unauthorized)
    }

    /// Records the answer of the PC user. Only a live `Pending` session changes.
    pub(crate) fn decide(&self, allowed: bool, now: Instant) {
        let mut state = self.lock();
        if state.session.as_ref().is_some_and(|s| s.expired(now)) {
            state.session = None;
            return;
        }
        if let Some(session) = &mut state.session
            && session.approval == Approval::Pending
        {
            session.approval = if allowed {
                session.last_used = now;
                Approval::Approved
            } else {
                Approval::Denied
            };
        }
    }

    /// Keeps an approved session alive during a long transfer; never revives one.
    /// `false` once the session is gone, unapproved, or expired.
    pub(crate) fn keep_alive(&self, now: Instant) -> bool {
        match &mut self.lock().session {
            Some(session) if session.approval == Approval::Approved && !session.expired(now) => {
                session.last_used = now;
                true
            }
            _ => false,
        }
    }

    /// Remaining time before `HARD_CAP` for a live approved session.
    pub(crate) fn remaining_hard_cap(&self, now: Instant) -> Option<Duration> {
        let state = self.lock();
        let session = state.session.as_ref()?;
        if session.approval != Approval::Approved || session.expired(now) {
            return None;
        }
        HARD_CAP.checked_sub(now.saturating_duration_since(session.created))
    }

    /// IP address of the currently approved, non-expired session, if any.
    pub(crate) fn approved_ip(&self, now: Instant) -> Option<IpAddr> {
        let state = self.lock();
        let session = state.session.as_ref()?;
        (session.approval == Approval::Approved && !session.expired(now)).then_some(session.ip)
    }

    /// Wipes the token and the session.
    pub(crate) fn close(&self) {
        let mut state = self.lock();
        state.token = None;
        state.session = None;
    }
}
