use std::net::SocketAddr;

use tokio::sync::watch;

use super::{AGAIN, APPS, Pairable, id_of, reach};

/// While the user looks for a device: which phones wait to be paired.
pub(super) async fn look(
    addr: SocketAddr,
    phones: watch::Receiver<Vec<String>>,
    mut looking: watch::Receiver<bool>,
    found: watch::Sender<Vec<Pairable>>,
) {
    loop {
        if !*looking.borrow_and_update() {
            found.send_if_modified(|old| !std::mem::take(old).is_empty());
            if looking.changed().await.is_err() { return; }
            continue;
        }
        let mut now = Vec::new();
        let plugged = phones.borrow().clone();
        for serial in plugged {
            for app in APPS {
                // Connecting is the question; the phone sees a caller that says nothing.
                if reach(addr, &serial, app, "pair").await.is_ok() {
                    now.push(Pairable { id: id_of(&serial, app), serial: serial.clone(), app });
                }
            }
        }
        let still = *looking.borrow();
        found.send_if_modified(|old| {
            let changed = still && *old != now;
            if changed { *old = now; }
            changed
        });
        tokio::select! {
            changed = looking.changed() => if changed.is_err() { return },
            () = tokio::time::sleep(AGAIN) => {}
        }
    }
}

