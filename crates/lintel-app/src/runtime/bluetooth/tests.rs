//! The dial loop on its own: no radio is touched while nothing is wanted.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use lintel_core::connect::Identity;
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, PairingMode, StaticKeypair};
use tokio::sync::{Semaphore, mpsc, watch};

use super::{Live, Wanted, dial};
use crate::runtime::pairing::PairingContext;

#[tokio::test]
async fn the_dialer_ends_cleanly_when_nobody_can_want_anything() {
    let ctx = Arc::new(PairingContext {
        keys: Arc::new(StaticKeypair::generate().unwrap()),
        identity: Mutex::new(Identity { group_id: [1; 16], caps: 0, name: "t".into() }),
        peers: Arc::new(Mutex::new(PairedPeers::default())),
        slots: Arc::new(HandshakeSlots::default()),
        mode: Arc::new(Mutex::new(PairingMode::default())),
        qr_offer: Arc::new(Mutex::new(None)),
        sas_gate: Semaphore::new(1),
        backoff: Mutex::default(),
        known_ips: Mutex::default(),
    });
    let (link_tx, _links) = mpsc::unbounded_channel();
    let (wanted, watched) = watch::channel(Wanted::default());
    let task = tokio::spawn(dial(ctx, link_tx, watched, Live::default()));
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(wanted);
    let ended = tokio::time::timeout(Duration::from_secs(5), task).await;
    assert!(ended.is_ok_and(|done| done.is_ok()), "it must return, not panic");
}
