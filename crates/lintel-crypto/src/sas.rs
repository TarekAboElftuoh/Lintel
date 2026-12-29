//! Six-digit code with a commit-reveal exchange over a finished `XX` channel.
//!
//! `C_I -> r_R -> r_I -> verify -> code`, then each user confirms. The channel
//! and the peer key are released only after both confirmations.
//!
//! Each side pays for an attempt before it releases its random value: from then
//! on the peer can compute the code, so dropping the exchange must not be free.
//!
//! Every step must happen within [`SAS_TTL`](crate::handshake::SAS_TTL) of the
//! `XX` handshake. The caller drops parked state at [`XxSession::deadline`].

mod code;

use std::time::Instant;

use subtle::ConstantTimeEq;

use crate::error::CryptoError;
use crate::handshake::{Established, XxSession};
use crate::limits::{Charge, PairingMode};
use crate::secret::Secret;
use crate::transport::Record;

pub use code::SasCode;
use code::{commitment, derive_code, open32};

const MATCH: &[u8] = b"Lintel-SAS-Match-v2";

/// Initiator that has sent its commitment.
pub struct SasInitiator {
    xx: XxSession,
    r_i: Secret<32>,
}

impl SasInitiator {
    pub fn start(
        xx: XxSession,
        mode: &PairingMode,
        now: Instant,
    ) -> Result<(Self, Record), CryptoError> {
        mode.require_open_for_new(now)?;
        xx.check_deadline(now)?;
        if !xx.initiator {
            return Err(CryptoError::Protocol);
        }
        let r_i = Secret::random()?;
        let commit = xx
            .channel
            .seal(commitment(&xx, r_i.expose()).as_bytes(), now)?;
        Ok((Self { xx, r_i }, commit))
    }

    /// Takes `r_R` and returns the record that reveals `r_I`.
    pub fn reveal(
        self,
        r_r: &Record,
        mode: &mut PairingMode,
        now: Instant,
    ) -> Result<(SasPending, Record), CryptoError> {
        mode.require_open()?;
        self.xx.check_deadline(now)?;
        let r_r = mode.track(open32(&self.xx, r_r, now), now)?;
        let charge = mode.charge(now)?;
        let reveal = self.xx.channel.seal(self.r_i.expose(), now)?;
        let code = derive_code(&self.xx, self.r_i.expose(), r_r.expose());
        let pending = SasPending {
            xx: self.xx,
            code,
            charge,
        };
        Ok((pending, reveal))
    }
}

/// Responder that holds the commitment and has sent `r_R`.
pub struct SasResponder {
    xx: XxSession,
    commit: Secret<32>,
    r_r: Secret<32>,
    charge: Charge,
}

impl SasResponder {
    pub fn start(
        xx: XxSession,
        commit: &Record,
        mode: &mut PairingMode,
        now: Instant,
    ) -> Result<(Self, Record), CryptoError> {
        mode.require_open_for_new(now)?;
        xx.check_deadline(now)?;
        let commit = (|| {
            if xx.initiator {
                return Err(CryptoError::Protocol);
            }
            open32(&xx, commit, now)
        })();
        let commit = mode.track(commit, now)?;
        let charge = mode.charge(now)?;
        let r_r: Secret<32> = Secret::random()?;
        let record = xx.channel.seal(r_r.expose(), now)?;
        let state = Self {
            xx,
            commit,
            r_r,
            charge,
        };
        Ok((state, record))
    }

    /// Checks the revealed `r_I` against the commitment.
    pub fn verify(
        self,
        reveal: &Record,
        mode: &mut PairingMode,
        now: Instant,
    ) -> Result<SasPending, CryptoError> {
        mode.require_open()?;
        self.xx.check_deadline(now)?;
        let r_i = open32(&self.xx, reveal, now).inspect_err(|_| mode.close_if_spent())?;
        let expected = commitment(&self.xx, r_i.expose());
        if !bool::from(expected.as_bytes()[..].ct_eq(&self.commit.expose()[..])) {
            mode.close_if_spent();
            return Err(CryptoError::SasMismatch);
        }
        let code = derive_code(&self.xx, r_i.expose(), self.r_r.expose());
        Ok(SasPending {
            xx: self.xx,
            code,
            charge: self.charge,
        })
    }
}

/// Waiting for the local user to compare codes.
pub struct SasPending {
    xx: XxSession,
    code: SasCode,
    /// This side's attempt, already counted.
    charge: Charge,
}

impl SasPending {
    pub fn code(&self) -> SasCode {
        self.code
    }

    /// The user tapped "Match". Send the returned record to the peer.
    pub fn confirm(
        self,
        mode: &PairingMode,
        now: Instant,
    ) -> Result<(SasConfirmed, Record), CryptoError> {
        mode.require_open()?;
        self.xx.check_deadline(now)?;
        let record = self.xx.channel.seal(MATCH, now)?;
        let confirmed = SasConfirmed {
            xx: self.xx,
            charge: self.charge,
        };
        Ok((confirmed, record))
    }

    /// The codes differ.
    pub fn reject(self, mode: &mut PairingMode) {
        self.xx.channel.close();
        mode.close_if_spent();
    }
}

/// The local user confirmed; the peer's confirmation is still needed.
pub struct SasConfirmed {
    xx: XxSession,
    charge: Charge,
}

impl SasConfirmed {
    /// Only now may the caller store `remote_static`.
    pub fn finish(
        self,
        peer: &Record,
        mode: &mut PairingMode,
        now: Instant,
    ) -> Result<Established, CryptoError> {
        mode.require_open()?;
        let result = (|| {
            let xx = self.xx;
            xx.check_deadline(now)?;
            if xx.channel.open(peer, now)?.as_slice() != MATCH {
                return Err(CryptoError::Protocol);
            }
            let remote_static = if xx.initiator {
                xx.responder_static
            } else {
                xx.initiator_static
            };
            Ok(Established {
                channel: xx.channel,
                remote_static,
            })
        })();
        match &result {
            Ok(_) => mode.refund(self.charge),
            Err(_) => mode.close_if_spent(),
        }
        result
    }
}

#[cfg(test)]
mod tests;
