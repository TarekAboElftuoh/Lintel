//! Pairing that starts here: the user picked a device that is nearby.

use std::net::IpAddr;

use lintel_core::Transport;
use lintel_core::error::CoreError;

use crate::Sheet;
use crate::port::Channel;
use crate::runtime::actor::RuntimeActor;
use crate::runtime::pairing::{LinkOrigin, to_transport};
use crate::runtime::sas::{SasPrompt, dial_sas};

impl RuntimeActor {
    pub(crate) fn pair_with(&mut self, nearby_id: [u8; 16]) {
        if self.pair_by_cable(nearby_id) { return; }
        let found = self.discovered.iter().find(|d| d.ephemeral_id == nearby_id).cloned();
        let local = found.as_ref().and_then(|d| self.ifaces.iter().find(|i| i.on_link(d.addr.ip())).map(|i| i.ip));
        let (Some(disc), Some(local_ip)) = (found, local) else {
            self.dial_seq += 1;
            self.active_sheet = Sheet::Sas;
            self.sas = None;
            self.on_sas_prompt(SasPrompt::Unreachable { dial: self.dial_seq });
            return;
        };
        let connect = lintel_core::net::connect_from(local_ip, disc.addr);
        self.pair_over(connect, disc.channel, Some((disc.addr.ip(), local_ip)));
    }

    /// `ips` are the peer's address and our own towards it, on an IP channel.
    pub(crate) fn pair_over<S: Transport>(
        &mut self, connect: impl Future<Output = Result<S, CoreError>> + Send + 'static,
        channel: Channel, ips: Option<(IpAddr, IpAddr)>,
    ) {
        if self.sas_pending() { return; }
        if let Some(old) = self.sas_dial.take() { old.abort(); }
        (self.sas, self.active_sheet) = (None, Sheet::Sas);
        self.open_pairing_mode();
        let (seen, ctx, sas_tx, link_tx) = (self.ctx.clone(), self.ctx.clone(), self.sas_tx.clone(), self.link_tx.clone());
        self.dial_seq += 1;
        let dial = self.dial_seq;
        self.sas_dial = Some(tokio::spawn(async move {
            match dial_sas(connect, to_transport(channel), ctx, sas_tx.clone()).await {
                Ok((link, id)) => {
                    if let Some((theirs, _)) = ips { seen.remember(theirs, link.peer_static); }
                    let _ = link_tx.send((link, LinkOrigin::Sas(id), ips.map(|i| i.1)));
                }
                Err(_) => { let _ = sas_tx.send(SasPrompt::Unreachable { dial }); }
            }
        }));
    }
}
