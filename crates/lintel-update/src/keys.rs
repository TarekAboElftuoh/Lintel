//! The release keys this build trusts, and the bytes a signature covers.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

use crate::{Refused, SIGNATURE_LEN, unhex};

/// Keeps a release signature from ever meaning anything else.
const CONTEXT: &[u8] = b"Lintel-Release-v1\0";

/// Public halves only, as 64 hex digits. The next key lets users move on if
/// the current one is lost. "unset" trusts nothing.
const PINNED: [&str; 2] = [include_str!("../keys/current.pub"), include_str!("../keys/next.pub")];

#[derive(Clone, Debug, Default)]
pub struct Keyring(Vec<VerifyingKey>);

impl Keyring {
    /// The keys built into this program. Nothing at run time can add one.
    pub fn pinned() -> Self {
        Self(PINNED.iter().filter_map(|text| Self::parse(text)).collect())
    }

    /// For the signing tool and for tests. Weak keys are dropped.
    pub fn of(keys: &[[u8; 32]]) -> Self {
        Self(keys.iter().filter_map(Self::strong).collect())
    }

    fn parse(text: &str) -> Option<VerifyingKey> {
        Self::strong(&unhex(text.trim())?)
    }

    fn strong(bytes: &[u8; 32]) -> Option<VerifyingKey> {
        VerifyingKey::from_bytes(bytes).ok().filter(|key| !key.is_weak())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn holds(&self, public: &[u8; 32]) -> bool {
        self.0.iter().any(|key| key.as_bytes() == public)
    }

    pub(crate) fn verify(&self, manifest: &[u8], signature: &[u8]) -> Result<(), Refused> {
        if self.is_empty() {
            return Err(Refused::NoKey);
        }
        let raw: [u8; SIGNATURE_LEN] = signature.try_into().map_err(|_| Refused::BadSignature)?;
        let (signature, message) = (Signature::from_bytes(&raw), signed_bytes(manifest));
        let good = self.0.iter().any(|key| key.verify_strict(&message, &signature).is_ok());
        if good { Ok(()) } else { Err(Refused::BadSignature) }
    }
}

/// What is signed: the context, then the exact bytes of `manifest.json`.
pub fn signed_bytes(manifest: &[u8]) -> Vec<u8> {
    [CONTEXT, manifest].concat()
}

/// Signs exact manifest bytes. Only the local signing tool and tests call it.
/// The expanded key is wiped when it goes out of scope.
pub fn sign(seed: &[u8; 32], manifest: &[u8]) -> ([u8; 32], [u8; SIGNATURE_LEN]) {
    let key = SigningKey::from_bytes(seed);
    (key.verifying_key().to_bytes(), key.sign(&signed_bytes(manifest)).to_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_pinned_file_is_unset_or_a_strong_key() {
        for text in PINNED {
            assert!(text.trim() == "unset" || Keyring::parse(text).is_some(), "{text}");
        }
    }

    #[test]
    fn a_weak_key_is_never_trusted() {
        // The identity point: it "verifies" forged signatures of any message.
        let mut identity = [0; 32];
        identity[0] = 1;
        assert!(Keyring::of(&[identity, [0; 32]]).is_empty());
    }
}
