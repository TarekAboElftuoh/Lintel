//! Single-use token, one session cookie, and the PC-side approval state.

mod secrets;

use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lintel_crypto::{Backoff, SourceKey};
use lintel_proto::Secret;
use zeroize::Zeroizing;

use secrets::unhex;
pub(crate) use secrets::{hex, random_code, random_secret};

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

/// Wrong codes from anywhere before the short code is worth nothing: a hundred
/// addresses guessing together still have one chance in a hundred thousand.
const MAX_WRONG_CODES: u32 = 10;

struct State {
    token: Option<Secret<32>>,
    /// Six digits for a device without a camera. It ends together with the token.
    code: Option<Secret<6>>,
    wrong_codes: u32,
    minted: Instant,
    session: Option<Session>,
    backoff: Backoff<SourceKey>,
}

pub(crate) struct Auth(Mutex<State>);

impl Auth {
    #[cfg(test)]
    pub(crate) fn new(token: Secret<32>, now: Instant) -> Self {
        Self::with_code(token, None, now)
    }

    pub(crate) fn with_code(token: Secret<32>, code: Option<Secret<6>>, now: Instant) -> Self {
        Self(Mutex::new(State {
            token: Some(token),
            code,
            wrong_codes: 0,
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
            state.code = None;
        }
        let short: Option<&[u8; 6]> = offered.try_into().ok();
        let matches = match (short, unhex(offered)) {
            (Some(digits), _) => state.code.as_ref().is_some_and(|code| {
                let mut digits = *digits;
                code.ct_eq_bool(&Secret::take_from(&mut digits))
            }),
            (_, Some(offered)) => state.token.as_ref().is_some_and(|token| token.ct_eq_bool(&offered)),
            _ => false,
        };
        if !matches {
            if short.is_some() {
                state.wrong_codes += 1;
                if state.wrong_codes >= MAX_WRONG_CODES {
                    state.code = None;
                }
            }
            state.backoff.record_failure(key, now);
            return Err(Refused::Unauthorized);
        }
        let cookie = random_secret().map_err(|_| Refused::Unauthorized)?;
        let value = hex(cookie.expose());
        state.token = None;
        state.code = None;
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

    /// A browser can still sign in, or is signed in.
    pub(crate) fn is_open(&self, now: Instant) -> bool {
        let state = self.lock();
        let unused = state.token.is_some() && now.saturating_duration_since(state.minted) < IDLE_TIMEOUT;
        unused || state.session.as_ref().is_some_and(|s| !s.expired(now) && s.approval != Approval::Denied)
    }

    /// Wipes the token, the code and the session.
    pub(crate) fn close(&self) {
        let mut state = self.lock();
        state.token = None;
        state.code = None;
        state.session = None;
    }
}
