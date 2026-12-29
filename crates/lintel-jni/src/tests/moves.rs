//! Saving a received file by renaming it out of the spool.

use std::fs;

use lintel_core::{Event, FileSink};
use lintel_proto::RelPath;

use crate::fds::Fds;
use crate::notices::Notices;

#[test]
fn only_a_ready_file_is_renamed_and_only_to_a_free_name() {
    let dir = std::env::temp_dir().join(format!("lintel-move-{}", std::process::id()));
    let fds = Fds::new(dir.join("spool"));
    let spool = fds.spool(7);
    drop(spool.open(0, &RelPath::parse("a.bin").unwrap()).unwrap());
    let (to, taken) = (dir.join("new"), dir.join("taken"));
    fs::write(&taken, b"mine").unwrap();
    assert!(!fds.move_to(7, 0, &to), "still arriving");
    fds.observe(&Event::FileVerified { transfer: 7, file: 0 }, &Notices::default());
    assert!(!fds.move_to(7, 0, &taken), "never over a file");
    assert!(fds.move_to(7, 0, &to) && to.is_file() && !spool.at(0).exists());
    assert!(!fds.move_to(7, 0, &dir.join("again")));
    assert_eq!(fs::read(&taken).unwrap(), b"mine");
    fs::remove_dir_all(dir).unwrap();
}
