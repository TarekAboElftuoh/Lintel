use super::file::Leaf;
use super::{MAX_OPEN, Receiver, Slot};
use crate::error::{Code, CoreError};
use crate::events::{Event, Events};
use crate::integrity::leaf_range;
use crate::session::{LinkId, Outbox, error_frame};
use crate::wire::{Body, Message, ack};

pub(super) const BAD_FILE: CoreError = CoreError::Violation("frame for an unlisted file");

pub(super) fn reply(
    to: LinkId,
    id: u32,
    file: u32,
    offset: u64,
    len: u64,
    status: u8,
) -> (Option<LinkId>, Message) {
    (
        Some(to),
        Message::new(id, file, offset, Body::Ack { len, status }),
    )
}

impl Receiver {
    /// Marks a file's handle as recently used, closing the oldest beyond the cap.
    pub(super) fn touch(&mut self, id: u32, index: u32) {
        if self.open.back() == Some(&(id, index)) {
            return;
        }
        self.open.retain(|o| *o != (id, index));
        self.open.push_back((id, index));
        while self.open.len() > MAX_OPEN {
            let Some((old, at)) = self.open.pop_front() else {
                break;
            };
            let entry = self
                .active
                .get_mut(&old)
                .and_then(|r| r.entries.get_mut(at as usize));
            if let Some((_, Slot::File(f))) = entry {
                f.part.close();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn range(
        &mut self,
        link: LinkId,
        id: u32,
        index: u32,
        offset: u64,
        data: &[u8],
        out: &mut Outbox,
        events: &mut Events,
    ) -> Result<(), CoreError> {
        self.touch(id, index);
        let rx = self.active.get_mut(&id).ok_or(BAD_FILE)?;
        let (_, slot) = rx.entries.get_mut(index as usize).ok_or(BAD_FILE)?;
        let len = data.len() as u64;
        let file = match slot {
            Slot::File(f) if !f.committed => f,
            Slot::Folder => return Err(BAD_FILE),
            _ => {
                out.push(reply(link, id, index, offset, len, ack::STORED));
                return Ok(());
            }
        };
        let new = match file.write(&mut self.inbox, offset, data) {
            Ok(Some(new)) => new,
            Ok(None) => return Err(CoreError::Violation("RANGE outside the file")),
            Err(e) => {
                // A sink says so of a document it will not overwrite.
                let code = match e.kind() {
                    std::io::ErrorKind::AlreadyExists => Code::Exists,
                    _ => CoreError::disk_code(&e),
                };
                self.skip_file(link, id, index, code, out, events);
                return Ok(());
            }
        };
        out.push(reply(link, id, index, offset, len, ack::STORED));
        let ready = file.ready_leaves(offset, len);
        rx.progress(id, new, events);
        for (leaf, digest) in ready {
            self.check_leaf(link, id, index, leaf, &digest, out, events);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_leaf(
        &mut self,
        link: LinkId,
        id: u32,
        index: u32,
        leaf: u64,
        digest: &[u8; 32],
        out: &mut Outbox,
        events: &mut Events,
    ) {
        let entry = self
            .active
            .get_mut(&id)
            .and_then(|r| r.entries.get_mut(index as usize));
        let Some((_, Slot::File(file))) = entry else {
            return;
        };
        let Some((start, len)) = leaf_range(file.size, leaf) else {
            return;
        };
        match file.verify(&mut self.inbox, leaf, digest) {
            Ok(Leaf::Verified) => {
                out.push(reply(link, id, index, start, len, ack::VERIFIED));
                if let Some(root) = file.held_root {
                    self.try_commit(link, id, index, root, out, events);
                }
            }
            Ok(Leaf::Resend) => out.push(reply(link, id, index, start, len, ack::RESEND)),
            Ok(Leaf::GiveUp) => {
                self.skip_file(link, id, index, Code::DigestMismatch, out, events);
            }
            Err(e) => {
                let code = CoreError::disk_code(&e);
                self.skip_file(link, id, index, code, out, events);
            }
        }
    }

    /// Gives up one file: `ERROR` plus `ACK(8)`.
    pub(super) fn skip_file(
        &mut self,
        link: LinkId,
        id: u32,
        index: u32,
        code: Code,
        out: &mut Outbox,
        events: &mut Events,
    ) {
        let Some(rx) = self.active.get_mut(&id) else {
            return;
        };
        let Some((_, slot)) = rx.entries.get_mut(index as usize) else {
            return;
        };
        if let Slot::File(f) = slot {
            if f.committed {
                return;
            }
            f.part.discard();
            rx.unfinished -= 1;
            let held = f.resume.received().ranges().iter();
            let left = f.size.saturating_sub(held.map(|&(s, e)| e - s).sum());
            let path = std::mem::take(&mut f.name);
            *slot = Slot::Skipped(code);
            events.emit(Event::FileFailed {
                transfer: id,
                file: index,
                path,
                code: code as u16,
            });
            rx.progress(id, left, events);
        }
        out.push(reply(link, id, index, 0, 0, ack::SKIPPED));
        out.push((Some(link), error_frame(id, index, code)));
        self.try_complete(link, id, out, events);
    }

    /// The sender cannot finish a file (source changed or unreadable).
    pub(super) fn sender_error(
        &mut self,
        link: LinkId,
        id: u32,
        index: u32,
        code: u16,
        out: &mut Outbox,
        events: &mut Events,
    ) {
        if index == u32::MAX {
            return self.close(id, Some(code), events);
        }
        let code = if code == Code::SourceChanged as u16 {
            Code::SourceChanged
        } else {
            Code::Disk
        };
        self.skip_file(link, id, index, code, out, events);
    }
}
