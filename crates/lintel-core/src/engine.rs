//! One engine per peer: it owns all transfer state, and one reader and one
//! writer task per link move the bytes. It never waits on a full send queue.

mod actor;
mod backlog;
mod clips;
mod commands;
mod dispatch;
mod links;
mod pace;
mod paths;
mod pump;
mod report;
mod writer;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::{mpsc, oneshot};
use zeroize::Zeroizing;

use crate::error::CoreError;
use crate::events::{Event, Events};
use crate::items::{SendItem, collect};
use crate::leases::LeaseTable;
use crate::session::{LinkId, new_transfer_id};
use crate::storage::{Conflict, FileSink};
use crate::transport::SecureLink;
use crate::walk::Source;
use crate::wire::PeerPath;

#[derive(Clone)]
pub struct Config {
    /// Where received files go.
    pub inbox: PathBuf,
    /// `None` waits for [`Engine::accept`].
    pub auto_accept: Option<Conflict>,
    pub clipboard: bool,
    /// Cap on outgoing file bytes per second.
    pub rate_limit: Option<u64>,
    /// Share one table between all engines writing to the same inbox.
    pub leases: Arc<LeaseTable>,
}

impl Config {
    pub fn new(inbox: PathBuf) -> Self {
        let leases = Arc::default();
        Self {
            inbox,
            auto_accept: None,
            clipboard: false,
            rate_limit: None,
            leases,
        }
    }
}

enum Command {
    AddLink(Box<SecureLink>, oneshot::Sender<Result<LinkId, CoreError>>),
    DropLink(LinkId),
    Send(u32, String, Vec<Source>),
    Accept(u32, Conflict),
    AcceptInto(u32, Arc<dyn FileSink>),
    Decline(u32),
    Abort(u32),
    Clip(u8, Zeroizing<Vec<u8>>),
    Pause(u32, bool),
    SetPaths(Vec<PeerPath>),
}

/// Handle to a running engine. Dropping the last one stops it and its links.
#[derive(Clone)]
pub struct Engine {
    commands: mpsc::Sender<Command>,
    local: [u8; 32],
    peer: [u8; 32],
}

impl Engine {
    /// Must be called inside a Tokio runtime with I/O and time enabled.
    pub fn start(config: Config, local: [u8; 32], peer: [u8; 32]) -> (Self, mpsc::Receiver<Event>) {
        let (commands, inbox) = mpsc::channel(32);
        let (events, stream) = Events::new();
        let actor = actor::Actor::new(config, local, peer, events);
        // Disk writes and hashing run off the async workers. The keeper task
        // is dropped when the runtime shuts down, which stops the actor.
        let (alive, gone) = oneshot::channel::<()>();
        let keeper = tokio::spawn(async move {
            let _alive = alive;
            std::future::pending::<()>().await;
        });
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            runtime.block_on(actor.run(inbox, gone));
            keeper.abort();
        });
        (
            Self {
                commands,
                local,
                peer,
            },
            stream,
        )
    }

    async fn command(&self, command: Command) -> Result<(), CoreError> {
        self.commands
            .send(command)
            .await
            .map_err(|_| CoreError::Closed)
    }

    /// Bonds an authenticated link of this peer.
    pub async fn add_link(&self, link: SecureLink) -> Result<LinkId, CoreError> {
        if link.peer_static != self.peer || link.local_static != self.local {
            return Err(CoreError::Violation("link belongs to another peer"));
        }
        let (tx, rx) = oneshot::channel();
        self.command(Command::AddLink(Box::new(link), tx)).await?;
        rx.await.map_err(|_| CoreError::Closed)?
    }

    /// Closes a link, as when its interface goes away.
    pub async fn drop_link(&self, link: LinkId) -> Result<(), CoreError> {
        self.command(Command::DropLink(link)).await
    }

    /// Offers files and folders; returns the transfer id.
    pub async fn send(&self, title: &str, roots: Vec<PathBuf>) -> Result<u32, CoreError> {
        let items = roots.into_iter().map(SendItem::Path).collect();
        self.send_items(title, items).await
    }

    /// Offers under a stored id, so the receiver can resume.
    pub async fn send_as(
        &self,
        id: u32,
        title: &str,
        roots: Vec<PathBuf>,
    ) -> Result<(), CoreError> {
        let items = roots.into_iter().map(SendItem::Path).collect();
        self.send_items_as(id, title, items).await
    }

    /// As [`Engine::send`], and also takes files the caller opened.
    pub async fn send_items(&self, title: &str, items: Vec<SendItem>) -> Result<u32, CoreError> {
        let id = new_transfer_id(&self.local, &self.peer)?;
        self.send_items_as(id, title, items).await?;
        Ok(id)
    }

    pub async fn send_items_as(
        &self,
        id: u32,
        title: &str,
        items: Vec<SendItem>,
    ) -> Result<(), CoreError> {
        let sources = tokio::task::spawn_blocking(move || collect(items))
            .await
            .map_err(|_| CoreError::Closed)??;
        self.command(Command::Send(id, title.to_owned(), sources))
            .await
    }

    /// Accepts an offer and writes its files into what `sink` opens. It does
    /// nothing for a transfer that is unknown or already accepted, such as
    /// with [`Config::auto_accept`]; `sink` is then dropped.
    pub async fn accept_into(&self, id: u32, sink: Arc<dyn FileSink>) -> Result<(), CoreError> {
        self.command(Command::AcceptInto(id, sink)).await
    }

    pub async fn accept(&self, id: u32, conflict: Conflict) -> Result<(), CoreError> {
        self.command(Command::Accept(id, conflict)).await
    }

    pub async fn decline(&self, id: u32) -> Result<(), CoreError> {
        self.command(Command::Decline(id)).await
    }

    /// Cancels one transfer. 0 is not an id and does nothing.
    pub async fn abort(&self, id: u32) -> Result<(), CoreError> {
        self.command(Command::Abort(id)).await
    }

    /// Stops moving a transfer's bytes. There is no wire frame for this: a
    /// sender issues no `RANGE`, a receiver withholds `CREDIT`.
    pub async fn pause(&self, id: u32) -> Result<(), CoreError> {
        self.command(Command::Pause(id, true)).await
    }

    pub async fn resume(&self, id: u32) -> Result<(), CoreError> {
        self.command(Command::Pause(id, false)).await
    }

    /// `kind` 1 is UTF-8 text, 2 is PNG.
    pub async fn send_clip(&self, kind: u8, bytes: Zeroizing<Vec<u8>>) -> Result<(), CoreError> {
        self.command(Command::Clip(kind, bytes)).await
    }

    /// Advertises our listening IP endpoints to a `CAP_PATHS` peer over an
    /// authenticated lane (protocol §6).
    pub async fn set_paths(&self, paths: Vec<PeerPath>) -> Result<(), CoreError> {
        self.command(Command::SetPaths(paths)).await
    }
}
