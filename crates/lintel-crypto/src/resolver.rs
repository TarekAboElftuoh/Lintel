//! `snow`'s default resolver, with key-holding primitives overwritten on drop.
//!
//! The wipe goes through `snow`'s own traits (`set` with zeros), followed by
//! `black_box` so it is not treated as a dead store. It is not a volatile write,
//! and stack copies made inside `snow` remain.
//!
//! TODO(pre-GA): patch `snow` (path or upstream) to wipe `HandshakeState::psks`
//! and `SymmetricStateData`, which no resolver can reach.

use std::hint::black_box;

use snow::Error;
use snow::params::{CipherChoice, DHChoice, HashChoice};
use snow::resolvers::{BoxedCryptoResolver, CryptoResolver, DefaultResolver};
use snow::types::{Cipher, Dh, Hash, Random};

const ZERO_KEY: [u8; 32] = [0; 32];

pub(crate) fn zeroizing() -> BoxedCryptoResolver {
    Box::new(ZeroizingResolver)
}

struct ZeroizingResolver;

impl CryptoResolver for ZeroizingResolver {
    fn resolve_rng(&self) -> Option<Box<dyn Random>> {
        DefaultResolver.resolve_rng()
    }

    fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn Dh>> {
        let inner = DefaultResolver.resolve_dh(choice)?;
        Some(Box::new(WipingDh(inner)))
    }

    // Hash state holds no long-term key; the chaining key lives in `snow`.
    fn resolve_hash(&self, choice: &HashChoice) -> Option<Box<dyn Hash>> {
        DefaultResolver.resolve_hash(choice)
    }

    fn resolve_cipher(&self, choice: &CipherChoice) -> Option<Box<dyn Cipher>> {
        let inner = DefaultResolver.resolve_cipher(choice)?;
        Some(Box::new(WipingCipher(inner)))
    }
}

/// Holds the static `s` or the ephemeral `e` private key.
struct WipingDh(Box<dyn Dh>);

impl Drop for WipingDh {
    fn drop(&mut self) {
        self.0.set(&ZERO_KEY);
        black_box(&self.0);
    }
}

impl Dh for WipingDh {
    fn name(&self) -> &'static str {
        self.0.name()
    }
    fn pub_len(&self) -> usize {
        self.0.pub_len()
    }
    fn priv_len(&self) -> usize {
        self.0.priv_len()
    }
    fn set(&mut self, privkey: &[u8]) {
        self.0.set(privkey);
    }
    fn generate(&mut self, rng: &mut dyn Random) -> Result<(), Error> {
        self.0.generate(rng)
    }
    fn pubkey(&self) -> &[u8] {
        self.0.pubkey()
    }
    fn privkey(&self) -> &[u8] {
        self.0.privkey()
    }
    fn dh(&self, pubkey: &[u8], out: &mut [u8]) -> Result<(), Error> {
        self.0.dh(pubkey, out)
    }
    fn dh_len(&self) -> usize {
        self.0.dh_len()
    }
}

/// Holds a handshake or transport key.
struct WipingCipher(Box<dyn Cipher>);

impl Drop for WipingCipher {
    fn drop(&mut self) {
        self.0.set(&ZERO_KEY);
        black_box(&self.0);
    }
}

impl Cipher for WipingCipher {
    fn name(&self) -> &'static str {
        self.0.name()
    }
    fn set(&mut self, key: &[u8; 32]) {
        self.0.set(key);
    }
    fn encrypt(&self, nonce: u64, authtext: &[u8], plaintext: &[u8], out: &mut [u8]) -> usize {
        self.0.encrypt(nonce, authtext, plaintext, out)
    }
    fn decrypt(
        &self,
        nonce: u64,
        authtext: &[u8],
        ciphertext: &[u8],
        out: &mut [u8],
    ) -> Result<usize, Error> {
        self.0.decrypt(nonce, authtext, ciphertext, out)
    }
    fn rekey(&mut self) {
        self.0.rekey();
    }
}

#[cfg(test)]
mod tests;
