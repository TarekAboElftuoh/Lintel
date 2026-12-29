//! Secret holders: heap-pinned, wiped on drop, with constant-time equality
//! and no `Clone`, `Copy`, `Display` or `==`.

use subtle::{Choice, ConstantTimeEq};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

/// `N` secret bytes pinned on the heap inside `Zeroizing`.
/// Moving a `Secret` copies only a pointer, never secret bytes on the stack.
pub struct Secret<const N: usize>(Box<Zeroizing<[u8; N]>>);

/// One-time secret carried in the pairing QR code.
pub type QrSecret = Secret<32>;
/// Symmetric key material.
pub type SessionKey = Secret<32>;
/// 128-bit portal access token.
pub type SessionToken = Secret<16>;
/// 256-bit commit-reveal SAS nonce (`r_I` / `r_R`).
pub type SasNonce = Secret<32>;

impl<const N: usize> Secret<N> {
    /// Allocates zeroed heap storage and lets `f` fill it in place, avoiding
    /// stack copies of secret bytes. On error or unwind, the heap buffer is
    /// still zeroized on drop.
    pub fn try_init<E>(f: impl FnOnce(&mut [u8; N]) -> Result<(), E>) -> Result<Self, E> {
        let mut bytes = Box::new(Zeroizing::new([0u8; N]));
        f(&mut bytes)?;
        Ok(Self(bytes))
    }

    /// Takes the bytes and wipes `source`.
    pub fn take_from(source: &mut [u8; N]) -> Self {
        let mut bytes = Box::new(Zeroizing::new([0u8; N]));
        bytes.copy_from_slice(source);
        source.zeroize();
        Self(bytes)
    }

    /// Borrow only; do not copy the result into unwiped memory.
    pub fn expose(&self) -> &[u8; N] {
        &self.0
    }

    /// Constant-time equality check returning `bool`.
    pub fn ct_eq_bool(&self, other: &Self) -> bool {
        bool::from(ConstantTimeEq::ct_eq(self, other))
    }
}

impl<const N: usize> ConstantTimeEq for Secret<N> {
    fn ct_eq(&self, other: &Self) -> Choice {
        self.0.as_slice().ct_eq(other.0.as_slice())
    }
}

impl<const N: usize> core::fmt::Debug for Secret<N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Secret([REDACTED])")
    }
}

impl<const N: usize> Zeroize for Secret<N> {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

impl<const N: usize> ZeroizeOnDrop for Secret<N> {}
