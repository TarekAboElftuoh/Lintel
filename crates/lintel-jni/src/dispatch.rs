//! The one task that owns a session's engine. It runs commands in order; dials,
//! listeners and sends run beside it. Cancelling it drops them all and with
//! them every `Engine` clone, which ends the engine and wipes its links.

use std::collections::HashMap;
use std::sync::Arc;

use lintel_core::SendItem;
use tokio::io::DuplexStream;
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, JoinSet};

use crate::bluetooth::PipeRef;
use crate::codec::Command;
use crate::context::{Context, Role};
use crate::events::Notice;
use crate::pairing;
use crate::spool::Spool;

/// Four adapters and the USB cable.
const MAX_LISTENERS: usize = 5;
/// Dials and sends running at once.
const MAX_TASKS: usize = 32;

pub enum Job {
    Command(Command),
    Bluetooth {
        request: u32,
        io: DuplexStream,
        dialer: bool,
        pipe: PipeRef,
    },
    SendFiles(u32, String, Vec<SendItem>),
    AcceptInto(u32, Arc<Spool>),
}

impl Context {
    async fn send(self, request: u32, title: String, what: Vec<SendItem>) {
        let Role::Paired { engine, .. } = &*self.role else {
            return self.report(Notice::RequestFailed(request));
        };
        self.report(match engine.send_items(&title, what).await {
            Ok(transfer) => Notice::SendStarted(request, transfer),
            Err(_) => Notice::RequestFailed(request),
        });
    }

    async fn run(&self, job: Job, tasks: &mut JoinSet<()>, listeners: &mut Listeners) {
        let this = self.clone();
        let full = tasks.len() >= MAX_TASKS + listeners.len();
        let command = match job {
            Job::Command(command) => command,
            Job::Bluetooth {
                request,
                io,
                dialer,
                pipe,
            } => {
                tasks.spawn(this.bluetooth(request, io, dialer, pipe));
                return;
            }
            Job::SendFiles(request, title, items) if !full => {
                tasks.spawn(this.send(request, title, items));
                return;
            }
            Job::SendFiles(request, ..) => return self.report(Notice::RequestFailed(request)),
            Job::AcceptInto(transfer, spool) => {
                if let Role::Paired { engine, .. } = &*self.role {
                    // An error means the engine has ended, which `Closed` reports.
                    let _ = engine.accept_into(transfer, spool).await;
                }
                return;
            }
        };
        match command {
            Command::Dial(request, kind, addr) if !full => {
                tasks.spawn(this.dial(request, kind, addr, None, 0));
            }
            Command::DialBound {
                request,
                kind,
                addr,
                source,
                net_handle,
            } if !full => {
                tasks.spawn(this.dial(request, kind, addr, source, net_handle));
            }
            Command::QrPair {
                request,
                kind,
                addr,
                pc_static,
                psk,
                source,
                net_handle,
            } if !full => {
                tasks.spawn(pairing::qr(this, request, kind, addr, pc_static, psk, source, net_handle));
            }
            Command::Send(request, title, roots) if !full => {
                let items = roots.into_iter().map(SendItem::Path).collect();
                tasks.spawn(this.send(request, title, items));
            }
            Command::Dial(request, ..)
            | Command::DialBound { request, .. }
            | Command::QrPair { request, .. }
            | Command::Send(request, ..) => self.report(Notice::RequestFailed(request)),
            Command::Listen(request, ..) | Command::ListenUsb(request, _) => {
                listeners.retain(|_, task| !task.is_finished());
                if listeners.len() >= MAX_LISTENERS || listeners.contains_key(&request) {
                    return self.report(Notice::RequestFailed(request));
                }
                let task = match command {
                    Command::Listen(_, kind, addr) => tasks.spawn(this.listen(request, kind, addr)),
                    Command::ListenUsb(_, name) => tasks.spawn(this.listen_usb(request, name)),
                    _ => return,
                };
                listeners.insert(request, task);
            }
            Command::StopListen(request) => {
                if let Some(task) = listeners.remove(&request) {
                    task.abort();
                }
            }
            Command::Decide(attempt, matched) => self.decisions.decide(attempt, matched),
            command => self.engine_command(command).await,
        }
    }

    async fn engine_command(&self, command: Command) {
        let Role::Paired { engine, .. } = &*self.role else {
            return;
        };
        // Errors here mean the engine has ended, which `Closed` reports.
        let _ = match command {
            Command::Accept(id, conflict) => engine.accept(id, conflict).await,
            Command::Decline(id) => engine.decline(id).await,
            Command::Abort(id) => engine.abort(id).await,
            Command::Pause(id) => engine.pause(id).await,
            Command::Resume(id) => engine.resume(id).await,
            Command::Clip(kind, bytes) => engine.send_clip(kind, bytes).await,
            Command::DropLink(link) => engine.drop_link(link).await,
            Command::SetPaths(paths) => engine.set_paths(paths).await,
            _ => Ok(()),
        };
    }
}

/// Listeners by the request that asked for them.
type Listeners = HashMap<u32, AbortHandle>;

pub async fn run(
    context: Context,
    mut queue: mpsc::Receiver<Job>,
    mut cancelled: watch::Receiver<bool>,
) {
    let mut tasks = JoinSet::new();
    let mut listeners = Listeners::new();
    let work = async {
        loop {
            tokio::select! {
                job = queue.recv() => match job {
                    Some(job) => context.run(job, &mut tasks, &mut listeners).await,
                    None => break,
                },
                Some(_) = tasks.join_next() => {}
            }
        }
    };
    tokio::select! {
        biased;
        _ = cancelled.wait_for(|&stopped| stopped) => {}
        () = work => {}
    }
}
