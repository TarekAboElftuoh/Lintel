//! The two halves of a link once its keys are agreed. Each keeps its buffers for
//! as long as it lives, and moves many records with one call to the system.

use std::io::ErrorKind;
use std::sync::Arc;
use std::time::Instant;

use lintel_crypto::{Channel, CryptoError};
use lintel_proto::TransportChannel;
use lintel_proto::channel::RECORD_NONCE_LEN;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use zeroize::{Zeroize, Zeroizing};

use super::{OVERHEAD, ReadHalf, WriteHalf, max_record_len};
use crate::error::CoreError;
use crate::wire::{Body, Message};

/// Sealed bytes that are worth a write of their own; also how much is read ahead.
pub const BATCH: usize = 256 * 1024;
/// `len u16` and the nonce in front of each ciphertext.
const HEAD: usize = 2 + RECORD_NONCE_LEN;

/// Receiving half. A `Replay` or AEAD failure closes the channel for both halves.
pub struct LinkReader {
    pub io: ReadHalf,
    pub channel: Arc<Channel>,
    pub kind: TransportChannel,
    /// Bytes `from..to` came in and were not looked at yet.
    ahead: Vec<u8>,
    from: usize,
    to: usize,
    plain: Zeroizing<Vec<u8>>,
}

impl LinkReader {
    pub(crate) fn new(io: ReadHalf, channel: Arc<Channel>, kind: TransportChannel) -> Self {
        Self {
            io,
            channel,
            kind,
            ahead: Vec::new(),
            from: 0,
            to: 0,
            plain: Zeroizing::default(),
        }
    }

    /// The frames of the next record, after the `HELLO` exchange.
    pub async fn recv(&mut self) -> Result<Vec<Message>, CoreError> {
        self.recv_max(max_record_len(self.kind, true)).await
    }

    pub(crate) async fn recv_max(&mut self, max: usize) -> Result<Vec<Message>, CoreError> {
        let record = self.next_record(max).await;
        let (nonce, start, end) = record.inspect_err(|_| self.channel.close())?;
        let sealed = &self.ahead[start..end];
        self.channel
            .open_into(nonce, sealed, Instant::now(), &mut self.plain)
            .inspect_err(|_| self.channel.close())?;
        let messages = Message::decode_record(&self.plain, self.kind);
        if !matches!(&messages, Ok(m) if m.iter().all(|m| !secret(m))) {
            self.plain.zeroize();
        }
        messages
    }

    /// Nonce of the next record and where its ciphertext lies in `ahead`. A bad
    /// length is refused before anything is made ready for it.
    async fn next_record(&mut self, max: usize) -> Result<(u64, usize, usize), CoreError> {
        // Nothing is read ahead for a peer that has not said `HELLO`.
        let room = if max < max_record_len(self.kind, true) {
            2 + max
        } else {
            (4 * (2 + max)).min(BATCH)
        };
        self.fill(2, room).await?;
        let len = usize::from(u16::from_be_bytes([
            self.ahead[self.from],
            self.ahead[self.from + 1],
        ]));
        if len < OVERHEAD || len > max {
            return Err(CoreError::Violation("record length"));
        }
        self.fill(2 + len, room).await?;
        let (start, end) = (self.from + HEAD, self.from + 2 + len);
        let mut nonce = [0; RECORD_NONCE_LEN];
        nonce.copy_from_slice(&self.ahead[self.from + 2..start]);
        self.from = end;
        Ok((u64::from_be_bytes(nonce), start, end))
    }

    /// Reads until `need` bytes wait, and takes whatever else is there.
    async fn fill(&mut self, need: usize, room: usize) -> Result<(), CoreError> {
        if self.from == self.to {
            (self.from, self.to) = (0, 0);
        }
        if self.ahead.len() < room {
            self.ahead.resize(room, 0);
        }
        if self.from + need > self.ahead.len() {
            self.ahead.copy_within(self.from..self.to, 0);
            (self.from, self.to) = (0, self.to - self.from);
        }
        while self.to - self.from < need {
            match self.io.read(&mut self.ahead[self.to..]).await? {
                0 => return Err(std::io::Error::from(ErrorKind::UnexpectedEof).into()),
                n => self.to += n,
            }
        }
        Ok(())
    }
}

/// Copied text or a picture: not to be left in a buffer that lives on.
fn secret(message: &Message) -> bool {
    matches!(message.body, Body::Clip { .. })
}

/// Sending half. It alone seals, so records leave in strict nonce order.
pub struct LinkWriter {
    pub io: WriteHalf,
    pub channel: Arc<Channel>,
    pub kind: TransportChannel,
    plain: Zeroizing<Vec<u8>>,
    /// Sealed records that were not written yet.
    sealed: Vec<u8>,
}

impl LinkWriter {
    pub(crate) fn new(io: WriteHalf, channel: Arc<Channel>, kind: TransportChannel) -> Self {
        Self {
            io,
            channel,
            kind,
            plain: Zeroizing::default(),
            sealed: Vec::new(),
        }
    }

    /// Seals `message` behind what already waits. [`Self::flush`] writes it.
    pub(crate) fn queue(&mut self, message: &Message) -> Result<(), CoreError> {
        self.plain.clear();
        message.encode(self.kind, &mut self.plain)?;
        let start = self.sealed.len();
        self.sealed.extend_from_slice(&[0; HEAD]);
        let nonce = self
            .channel
            .seal_into(&self.plain, Instant::now(), &mut self.sealed);
        if secret(message) {
            self.plain.zeroize();
        }
        let nonce = nonce.inspect_err(|_| self.sealed.truncate(start))?;
        let len = u16::try_from(self.sealed.len() - start - 2)
            .map_err(|_| CoreError::Crypto(CryptoError::TooLarge))?;
        self.sealed[start..start + 2].copy_from_slice(&len.to_be_bytes());
        self.sealed[start + 2..start + HEAD].copy_from_slice(&nonce.to_be_bytes());
        Ok(())
    }

    /// Bytes that wait for [`Self::flush`].
    pub(crate) fn queued(&self) -> usize {
        self.sealed.len()
    }

    /// Writes everything that waits, in one go.
    pub(crate) async fn flush(&mut self) -> Result<(), CoreError> {
        self.io.write_all(&self.sealed).await?;
        self.sealed.clear();
        Ok(self.io.flush().await?)
    }

    pub async fn send(&mut self, message: &Message) -> Result<(), CoreError> {
        self.queue(message)?;
        self.flush().await
    }

    pub async fn close(&mut self) {
        self.channel.close();
        let _ = self.io.shutdown().await;
    }
}
