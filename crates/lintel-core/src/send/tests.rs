//! `ACK`s that arrive late, or cover what no honest receiver would report.

use std::fs::File;
use std::sync::Arc;

use lintel_proto::TransportChannel::Usb;
use lintel_proto::{RelPath, resume::LEAF_SIZE};

use super::*;
use crate::events::Events;
use crate::scheduler::Scheduler;
use crate::walk::{Origin, stamp};
use crate::wire::ack;

const SIZE: u64 = LEAF_SIZE + 10;

struct Run {
    sender: Sender,
    sched: Scheduler,
    events: Events,
    out: Outbox,
}

impl Run {
    /// A file held by the caller, listed, sent and confirmed as stored.
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("lintel-{name}-{}", std::process::id()));
        std::fs::write(&path, vec![7; SIZE as usize]).unwrap();
        let file = File::open(&path).unwrap();
        let source = Source {
            rel: RelPath::parse("f").unwrap(),
            file: Some(stamp(&file.metadata().unwrap())),
            origin: Origin::File(Arc::new(file)),
        };
        let mut run = Self {
            sender: Sender::new(1, "t".into(), vec![source]),
            sched: Scheduler::default(),
            events: Events::new().0,
            out: Outbox::new(),
        };
        run.sched.add_link(0, Usb, 0);
        run.sched.grant(0, 8 << 20).unwrap();
        run.say(Body::Accept { conflict: 0 }, 0).unwrap();
        run.ack(ack::MANIFEST, 0, 1).unwrap();
        while run.sender.poll(&mut run.sched, &mut run.out) {}
        while let Some(s) = run.sched.pull(0, 0) {
            run.ack(ack::STORED, s.offset, s.len).unwrap();
        }
        run.out.clear();
        run
    }

    fn say(&mut self, body: Body, offset: u64) -> Result<(), CoreError> {
        let msg = Message::new(1, 0, offset, body);
        let (sched, events) = (&mut self.sched, &mut self.events);
        self.sender
            .on_message(0, &msg, sched, events, &mut self.out)
    }

    fn ack(&mut self, status: u8, offset: u64, len: u64) -> Result<(), CoreError> {
        self.say(Body::Ack { len, status }, offset)
    }

    /// Nothing is queued again and nothing is reported broken.
    fn untouched_by_a_resend(&mut self) {
        let done = self.sender.done;
        self.ack(ack::RESEND, 0, LEAF_SIZE).unwrap();
        while self.sender.poll(&mut self.sched, &mut self.out) {}
        assert!(self.sched.pull(0, 0).is_none(), "sent again");
        assert_eq!(self.sender.done, done);
        let error = |m: &Message| matches!(m.body, Body::Error { .. });
        assert!(!self.out.iter().any(|(_, m)| error(m)));
    }
}

#[test]
fn a_late_resend_leaves_a_verified_leaf_and_a_finished_file_alone() {
    let mut run = Run::new("verified");
    run.ack(ack::VERIFIED, 0, LEAF_SIZE).unwrap();
    run.untouched_by_a_resend();
    assert!(run.sender.files[0].verified.covers(0, LEAF_SIZE));

    let mut run = Run::new("finished");
    run.ack(ack::COMMITTED, 0, SIZE).unwrap();
    assert!(run.sender.files[0].finished);
    run.untouched_by_a_resend();
    assert_eq!((run.sender.done, run.sender.total), (SIZE, SIZE));
}

#[test]
fn a_resend_of_an_unverified_leaf_still_works() {
    let mut run = Run::new("resend");
    run.ack(ack::RESEND, 0, LEAF_SIZE).unwrap();
    assert!(run.sched.pull(0, 0).is_some());
}

#[test]
fn verdicts_finer_than_a_leaf_are_refused() {
    let mut run = Run::new("crumbs");
    assert!(run.ack(ack::RESEND, 1, 1).is_err());
    assert!(run.ack(ack::VERIFIED, 0, 1).is_err());
    assert!(run.ack(ack::VERIFIED, 0, SIZE).is_ok(), "merged leaves");
}

#[test]
fn an_ack_for_bytes_never_sent_is_not_noted() {
    let mut run = Run::new("forged");
    run.sender.files[0].stored = Ranges::default();
    run.ack(ack::STORED, 1, 1).unwrap();
    assert!(!run.sender.files[0].stored.covers(1, 1));
}
