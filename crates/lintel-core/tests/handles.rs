//! Files the caller opened, as Android hands them over, at both ends.

mod common;

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use lintel_core::{Config, Engine, Event, FileSink, SendItem};
use lintel_proto::RelPath;
use lintel_proto::TransportChannel::Usb;

const BIG: u64 = 12 * MIB;
/// More than the part files the receiver keeps open at once.
const SMALL: usize = 40;

/// Stands in for a document provider: one flat file per index.
struct Docs {
    dir: PathBuf,
    names: Mutex<HashMap<u32, String>>,
    discarded: Mutex<Vec<u32>>,
}

impl Docs {
    fn new(dir: &Path) -> Arc<Self> {
        Arc::new(Self {
            dir: dir.to_owned(),
            names: Mutex::default(),
            discarded: Mutex::default(),
        })
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.join(name.replace('/', "_"))
    }
}

impl FileSink for Docs {
    fn open(&self, index: u32, path: &RelPath) -> io::Result<File> {
        let mut names = self.names.lock().unwrap();
        names.insert(index, path.as_str().to_owned());
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        options.open(self.at(path.as_str()))
    }

    fn discard(&self, index: u32, _path: &RelPath) {
        self.discarded.lock().unwrap().push(index);
    }
}

/// True if no other handle to `path` is open. Only Windows can tell.
fn alone(path: &Path) -> bool {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    options.open(path).is_ok()
}

async fn closed(paths: &[PathBuf]) {
    let wait = async {
        while !paths.iter().all(|p| alone(p)) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let done = tokio::time::timeout(Duration::from_secs(10), wait).await;
    assert!(done.is_ok(), "a handle stayed open");
}

fn item(dir: &Path, name: &str, bytes: &[u8]) -> (SendItem, PathBuf) {
    let at = dir.join(name.replace('/', "_"));
    fs::write(&at, bytes).unwrap();
    let file = SendItem::File {
        path: RelPath::parse(name).unwrap(),
        file: File::open(&at).unwrap(),
        size: bytes.len() as u64,
    };
    (file, at)
}

struct Pair {
    send: Engine,
    sent: tokio::sync::mpsc::Receiver<Event>,
    recv: Engine,
    got: tokio::sync::mpsc::Receiver<Event>,
}

async fn pair(dir: &Path, limit: u64) -> Pair {
    let (pc, phone) = (Device::new(), Device::new());
    let (recv, got) = Engine::start(Config::new(dir.join("in")), phone.public(), pc.public());
    let (send, sent) = Engine::start(Config::new(dir.join("none")), pc.public(), phone.public());
    let (a, b, _) = link((&pc, 1), (&phone, 2), Usb, limit).await;
    recv.add_link(b).await.unwrap();
    send.add_link(a).await.unwrap();
    Pair {
        send,
        sent,
        recv,
        got,
    }
}

fn folders(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch(name);
    let (src, out) = (dir.join("src"), dir.join("out"));
    for at in [&src, &out, &dir.join("in")] {
        fs::create_dir_all(at).unwrap();
    }
    (dir, src, out)
}

fn done(e: &Event) -> bool {
    matches!(
        e,
        Event::TransferComplete { .. } | Event::TransferFailed { .. }
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn handles_at_both_ends() {
    let (dir, src, out) = folders("handles");
    let mut files = vec![
        ("tree/big.bin".to_owned(), pattern(BIG)),
        ("tree/zero.bin".to_owned(), Vec::new()),
    ];
    files.extend((0..SMALL).map(|i| (format!("tree/s{i}.txt"), vec![i as u8; 700])));
    let (items, sources): (Vec<_>, Vec<_>) = files
        .iter()
        .map(|(name, bytes)| item(&src, name, bytes))
        .unzip();
    let docs = Docs::new(&out);
    // An older, longer document must not keep its tail.
    fs::write(docs.at("tree/s0.txt"), vec![9; 5000]).unwrap();

    let mut p = pair(&dir, u64::MAX).await;
    let id = p.send.send_items("t", items).await.unwrap();
    until(&mut p.got, |e| matches!(e, Event::Offered { .. })).await;
    p.recv.accept_into(id, docs.clone()).await.unwrap();
    for events in [&mut p.got, &mut p.sent] {
        let seen = until(events, done).await;
        assert!(matches!(seen.last(), Some(Event::TransferComplete { .. })));
    }
    for (name, bytes) in &files {
        assert!(&fs::read(docs.at(name)).unwrap() == bytes, "{name} differs");
    }
    let targets: Vec<_> = files.iter().map(|f| docs.at(&f.0)).collect();
    closed(&targets).await;
    closed(&sources).await;
    assert!(docs.discarded.lock().unwrap().is_empty());
    assert_eq!(fs::read_dir(dir.join("in")).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_abort_closes_and_discards() {
    let (dir, src, out) = folders("handles-abort");
    let (one, source) = item(&src, "big.bin", &pattern(BIG));
    let docs = Docs::new(&out);
    let mut p = pair(&dir, 4 * MIB).await;
    let id = p.send.send_items("t", vec![one]).await.unwrap();
    until(&mut p.got, |e| matches!(e, Event::Offered { .. })).await;
    p.recv.accept_into(id, docs.clone()).await.unwrap();
    until(&mut p.got, |e| matches!(e, Event::Progress { .. })).await;
    let target = docs.at("big.bin");
    #[cfg(windows)]
    assert!(!alone(&target) && !alone(&source));
    p.recv.abort(id).await.unwrap();
    p.send.abort(id).await.unwrap();
    until(&mut p.got, done).await;
    until(&mut p.sent, done).await;
    closed(&[target, source]).await;
    assert_eq!(*docs.discarded.lock().unwrap(), [0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_size_is_refused() {
    let (dir, src, _) = folders("handles-size");
    let (one, _) = item(&src, "a.bin", b"abc");
    let SendItem::File { path, file, .. } = one else {
        panic!("a file item");
    };
    let p = pair(&dir, u64::MAX).await;
    let wrong = SendItem::File {
        path,
        file,
        size: 4,
    };
    assert!(p.send.send_items("t", vec![wrong]).await.is_err());
}
