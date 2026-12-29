//! Record framing over any async byte stream (TCP on Wi-Fi LAN, USB and Wi-Fi
//! Direct; a platform RFCOMM stream). `len u16 | nonce u64 | ciphertext`.
//!
//! Reads and writes are not cancel-safe: a half that was dropped mid-record
//! must never be used again.

use std::sync::Arc;
use std::time::Instant;

use lintel_crypto::{Channel, CryptoError, Record};
use lintel_proto::TransportChannel;
use lintel_proto::channel::{AEAD_TAG_LEN, RECORD_NONCE_LEN};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::CoreError;
use crate::wire::{Hello, Message};

/// Largest record `len` before the peer's `HELLO` is accepted.
pub const PRE_HELLO_MAX: usize = 4096;
const OVERHEAD: usize = RECORD_NONCE_LEN + AEAD_TAG_LEN;

/// Any reliable, ordered byte stream a channel can run over.
pub trait Transport: AsyncRead + AsyncWrite + Send + Unpin + 'static {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> Transport for T {}

pub type ReadHalf = tokio::io::ReadHalf<Box<dyn Transport>>;
pub type WriteHalf = tokio::io::WriteHalf<Box<dyn Transport>>;

/// Largest record `len` accepted or sent.
pub fn max_record_len(kind: TransportChannel, hello_done: bool) -> usize {
    let max = kind.max_plaintext() + OVERHEAD;
    if hello_done {
        max
    } else {
        max.min(PRE_HELLO_MAX)
    }
}

/// Reads one record, refusing a bad length before allocating.
pub async fn read_record<R: AsyncRead + Unpin>(
    reader: &mut R,
    max: usize,
) -> Result<Record, CoreError> {
    let len = usize::from(reader.read_u16().await?);
    if len < OVERHEAD || len > max {
        return Err(CoreError::Violation("record length"));
    }
    let nonce = reader.read_u64().await?;
    let mut ciphertext = vec![0u8; len - RECORD_NONCE_LEN];
    reader.read_exact(&mut ciphertext).await?;
    Ok(Record { nonce, ciphertext })
}

pub async fn write_record<W: AsyncWrite + Unpin>(
    writer: &mut W,
    record: &Record,
) -> Result<(), CoreError> {
    let len = u16::try_from(record.ciphertext.len() + RECORD_NONCE_LEN)
        .map_err(|_| CoreError::Crypto(CryptoError::TooLarge))?;
    let mut out = Vec::with_capacity(usize::from(len) + 2);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&record.nonce.to_be_bytes());
    out.extend_from_slice(&record.ciphertext);
    writer.write_all(&out).await?;
    writer.flush().await?;
    Ok(())
}

/// Receiving half. A `Replay` or AEAD failure closes the channel for both halves.
pub struct LinkReader {
    pub io: ReadHalf,
    pub channel: Arc<Channel>,
    pub kind: TransportChannel,
}

impl LinkReader {
    /// The frames of the next record, after the `HELLO` exchange.
    pub async fn recv(&mut self) -> Result<Vec<Message>, CoreError> {
        self.recv_max(max_record_len(self.kind, true)).await
    }

    pub(crate) async fn recv_max(&mut self, max: usize) -> Result<Vec<Message>, CoreError> {
        let record = read_record(&mut self.io, max).await;
        let record = record.inspect_err(|_| self.channel.close())?;
        let plain = self
            .channel
            .open(&record, Instant::now())
            .inspect_err(|_| {
                self.channel.close();
            })?;
        Message::decode_record(&plain, self.kind)
    }
}

/// Sending half. It alone seals, so records leave in strict nonce order.
pub struct LinkWriter {
    pub io: WriteHalf,
    pub channel: Arc<Channel>,
    pub kind: TransportChannel,
}

impl LinkWriter {
    pub async fn send(&mut self, message: &Message) -> Result<(), CoreError> {
        let mut plain = Vec::new();
        message.encode(self.kind, &mut plain)?;
        let record = self.channel.seal(&plain, Instant::now())?;
        write_record(&mut self.io, &record).await
    }

    pub async fn close(&mut self) {
        self.channel.close();
        let _ = self.io.shutdown().await;
    }
}

/// An authenticated channel whose `HELLO` exchange is complete.
pub struct SecureLink {
    pub reader: LinkReader,
    pub writer: LinkWriter,
    pub peer_static: [u8; 32],
    pub local_static: [u8; 32],
    /// This side dialed the connection.
    pub initiator: bool,
    /// The peer's `HELLO`.
    pub peer: Hello,
}
