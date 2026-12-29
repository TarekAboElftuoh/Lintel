//! Heap-pinned secrets, wiped on drop. No `Debug`, `Clone`, `Copy` or `==`.

use rand::TryRng;
use rand::rngs::SysRng;
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

use crate::error::CryptoError;
use crate::resolver;

/// `N` secret bytes. Moving it copies only the pointer.
pub struct Secret<const N: usize>(Box<Zeroizing<[u8; N]>>);

impl<const N: usize> Secret<N> {
    fn zeroed() -> Self {
        Self(Box::new(Zeroizing::new([0u8; N])))
    }

    /// Takes the bytes and wipes `source`.
    pub fn take_from(source: &mut [u8; N]) -> Self {
        let mut out = Self::zeroed();
        out.0.copy_from_slice(source);
        source.zeroize();
        out
    }

    /// Fills a new secret from the operating system.
    pub fn random() -> Result<Self, CryptoError> {
        let mut out = Self::zeroed();
        SysRng
            .try_fill_bytes(&mut out.0[..])
            .map_err(|_| CryptoError::Rng)?;
        Ok(out)
    }

    /// Borrow only; do not copy the result into unwiped memory.
    pub fn expose(&self) -> &[u8; N] {
        &self.0
    }

    /// Constant-time comparison.
    pub fn ct_matches(&self, other: &[u8]) -> bool {
        self.expose()[..].ct_eq(other).into()
    }
}

/// Long-term X25519 identity. The vault stores both halves.
pub struct StaticKeypair {
    private: Secret<32>,
    public: [u8; 32],
}

impl StaticKeypair {
    pub fn generate() -> Result<Self, CryptoError> {
        let params = "Noise_XX_25519_ChaChaPoly_SHA256"
            .parse()
            .map_err(|_| CryptoError::Handshake)?;
        let pair = snow::Builder::with_resolver(params, resolver::zeroizing())
            .generate_keypair()
            .map_err(|_| CryptoError::Rng)?;
        // Wipe snow's heap copy whatever happens next.
        let private = Zeroizing::new(pair.private);
        let mut bytes = Zeroizing::new([0u8; 32]);
        if private.len() != bytes.len() {
            return Err(CryptoError::Handshake);
        }
        bytes.copy_from_slice(&private);
        let public = pair
            .public
            .as_slice()
            .try_into()
            .map_err(|_| CryptoError::Handshake)?;
        Ok(Self::from_parts(&mut bytes, public))
    }

    /// Loads a stored pair and wipes `private`.
    pub fn from_parts(private: &mut [u8; 32], public: [u8; 32]) -> Self {
        Self {
            private: Secret::take_from(private),
            public,
        }
    }

    pub fn public(&self) -> &[u8; 32] {
        &self.public
    }

    pub fn private(&self) -> &Secret<32> {
        &self.private
    }
}
