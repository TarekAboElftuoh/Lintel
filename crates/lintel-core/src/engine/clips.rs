//! The clipboard on its way out. It is not a transfer and is never answered, so
//! the newest one is kept for a while: it waits for a link, and goes again when
//! the link that carried it falls silent. The receiver knows it by its id.

use lintel_proto::TransportChannel;
use lintel_proto::message::caps;
use zeroize::Zeroizing;

use super::actor::Actor;
use super::links::Port;
use crate::clip;
use crate::session::LinkId;

/// Older text is not something the user just copied.
const WAITS_NS: u64 = 300_000_000_000;
/// A dead link is found out well within this.
const SETTLES_NS: u64 = 30_000_000_000;

pub(super) struct LastClip {
    id: u32,
    kind: u8,
    bytes: Zeroizing<Vec<u8>>,
    copied: u64,
    /// The link that carried it, and when.
    carrier: Option<(LinkId, u64)>,
}

impl Actor {
    pub(super) fn send_clip(&mut self, kind: u8, bytes: Zeroizing<Vec<u8>>) {
        self.clip_id = self.clip_id.wrapping_add(1).max(1);
        let (id, copied) = (self.clip_id, self.now());
        self.last_clip = Some(LastClip { id, kind, bytes, copied, carrier: None });
        self.carry_clip();
    }

    /// Sends the newest clip, unless a link that still answers has carried it.
    pub(super) fn carry_clip(&mut self) {
        let Some(last) = &self.last_clip else { return };
        let holds = |link| self.ports.contains_key(&link) && !self.sched.is_suspect(link);
        if last.carrier.is_some_and(|(link, _)| holds(link)) {
            return;
        }
        // An older peer takes a large one for an attack, and RFCOMM would carry it
        // for half a minute with everything else behind it.
        let large = last.bytes.len() > clip::MAX_CLIP;
        let roomy = |p: &Port| {
            p.peer_caps & caps::PICTURE != 0 && p.kind != TransportChannel::BluetoothRfcomm
        };
        let fits = self.ports.iter().filter(|(_, p)| !large || roomy(p));
        let Some((link, port)) = fits.min_by_key(|(id, _)| self.sched.rank(**id)) else {
            return;
        };
        let link = *link;
        // All are silent: once more over the same one helps nobody.
        if last.carrier.is_some_and(|(old, _)| old == link) {
            return;
        }
        let chunk = port.kind.max_body().saturating_sub(5);
        let Ok(frames) = clip::split(last.id, last.kind, &last.bytes, chunk) else {
            self.last_clip = None;
            return;
        };
        self.out.extend(frames.into_iter().map(|m| (Some(link), m)));
        let now = self.now();
        if let Some(last) = &mut self.last_clip {
            last.carrier = Some((link, now));
        }
    }

    /// Wiped once it has surely arrived, or is too old to be wanted.
    pub(super) fn expire_clip(&mut self, now: u64) {
        let over = |c: &LastClip| {
            now.saturating_sub(c.copied) >= WAITS_NS
                || c.carrier.is_some_and(|(link, at)| {
                    now.saturating_sub(at) >= SETTLES_NS && self.ports.contains_key(&link)
                })
        };
        if self.last_clip.as_ref().is_some_and(over) {
            self.last_clip = None;
        }
    }
}
