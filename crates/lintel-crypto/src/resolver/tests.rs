use std::sync::{Arc, Mutex};

use super::*;

type Keys = Arc<Mutex<Vec<Vec<u8>>>>;

/// Records every key it is given.
struct Spy(Keys);

impl Dh for Spy {
    fn name(&self) -> &'static str {
        "25519"
    }
    fn pub_len(&self) -> usize {
        32
    }
    fn priv_len(&self) -> usize {
        32
    }
    fn set(&mut self, privkey: &[u8]) {
        self.0.lock().unwrap().push(privkey.to_vec());
    }
    fn generate(&mut self, _: &mut dyn Random) -> Result<(), Error> {
        Ok(())
    }
    fn pubkey(&self) -> &[u8] {
        &ZERO_KEY
    }
    fn privkey(&self) -> &[u8] {
        &ZERO_KEY
    }
    fn dh(&self, _: &[u8], _: &mut [u8]) -> Result<(), Error> {
        Ok(())
    }
}

impl Cipher for Spy {
    fn name(&self) -> &'static str {
        "ChaChaPoly"
    }
    fn set(&mut self, key: &[u8; 32]) {
        self.0.lock().unwrap().push(key.to_vec());
    }
    fn encrypt(&self, _: u64, _: &[u8], _: &[u8], _: &mut [u8]) -> usize {
        0
    }
    fn decrypt(&self, _: u64, _: &[u8], _: &[u8], _: &mut [u8]) -> Result<usize, Error> {
        Ok(0)
    }
}

#[test]
fn dh_and_cipher_keys_are_overwritten_on_drop() {
    let keys = Keys::default();
    let mut dh = WipingDh(Box::new(Spy(keys.clone())));
    dh.set(&[7; 32]);
    drop(dh);
    let mut cipher = WipingCipher(Box::new(Spy(keys.clone())));
    cipher.set(&[9; 32]);
    drop(cipher);
    let seen = keys.lock().unwrap();
    let zero = ZERO_KEY.to_vec();
    assert_eq!(*seen, [vec![7; 32], zero.clone(), vec![9; 32], zero]);
}

#[test]
fn the_resolver_covers_every_suite_primitive() {
    let resolver = zeroizing();
    assert!(resolver.resolve_rng().is_some());
    assert!(resolver.resolve_dh(&DHChoice::Curve25519).is_some());
    assert!(resolver.resolve_hash(&HashChoice::SHA256).is_some());
    for choice in [CipherChoice::AESGCM, CipherChoice::ChaChaPoly] {
        assert!(resolver.resolve_cipher(&choice).is_some());
    }
}
