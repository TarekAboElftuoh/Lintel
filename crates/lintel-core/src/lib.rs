//! Lintel transfer engine: records over any byte stream, multi-channel bonding
//! and failover, and bounded-memory streaming of files and folders.
//!
//! `send` and `recv` are sans-I/O state machines; `engine` moves the bytes.
#![forbid(unsafe_code)]

pub mod bond;
pub mod clip;
pub mod connect;
pub mod engine;
pub mod error;
pub mod events;
pub mod integrity;
pub mod items;
pub mod leases;
pub mod net;
pub mod pacer;
pub mod recv;
pub mod scheduler;
pub mod send;
pub mod session;
pub mod storage;
pub mod transport;
pub mod walk;
pub mod wire;

pub use engine::{Config, Engine};
pub use error::{Code, CoreError};
pub use events::{Direction, Event};
pub use items::SendItem;
pub use storage::FileSink;
pub use transport::{SecureLink, Transport};
