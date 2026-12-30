//! `nativeOpenFd` in both directions, from the descriptor inward. Turning the
//! number into a file is Unix-only and not run on this host.

use std::fs::{self, File};

use super::support::connect;
use super::{Pair, command, text, wait_any, wait_for};
use crate::session;

fn offer(request: u32, names: &[&str]) -> Vec<u8> {
    let mut body = request.to_be_bytes().to_vec();
    text(&mut body, "title");
    body.extend_from_slice(&(names.len() as u16).to_be_bytes());
    names.iter().for_each(|n| text(&mut body, n));
    command(17, &body)
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[test]
fn descriptors_cross_both_ways() {
    // Clipboard only: auto-accept would bypass the documents.
    let pair = Pair::with("files", 1);
    connect(pair.a, pair.b);
    wait_for(pair.a, 18);
    wait_for(pair.b, 18);
    let contents = [vec![5u8; 200_000], Vec::new()];
    for (index, content) in contents.iter().enumerate() {
        let source = pair.dir.join(format!("source{index}"));
        fs::write(&source, content).unwrap();
        let file = File::open(&source).unwrap();
        assert!(session::open_file(pair.a, 7, index as u32, file, false));
    }
    let again = File::open(pair.dir.join("source0")).unwrap();
    assert!(!session::open_file(pair.a, 7, 0, again, false), "duplicate");
    let names = ["photos/a.bin", "photos/empty.txt"];
    assert!(session::command(pair.a, &offer(7, &names)));
    let transfer = u32_at(&wait_for(pair.b, 5), 0);
    assert!(session::command(
        pair.b,
        &command(18, &transfer.to_be_bytes())
    ));

    let mut saved = 0;
    while saved < contents.len() {
        // Both files may be ready before the first one is saved.
        let (tag, ready) = wait_any(pair.b, &[20, 21]);
        if tag == 21 {
            let file = u32_at(&ready, 4);
            assert_eq!(ready[8], 1);
            let target = pair.dir.join(format!("document{file}"));
            assert_eq!(fs::read(target).unwrap(), contents[file as usize]);
            saved += 1;
            continue;
        }
        let (file, size) = (u32_at(&ready, 4), u32_at(&ready, 12) as usize);
        assert_eq!(size, contents[file as usize].len());
        let target = pair.dir.join(format!("document{file}"));
        // An older, longer document must not keep its tail.
        fs::write(&target, vec![9; 300_000]).unwrap();
        let to = File::options().write(true).open(&target).unwrap();
        assert!(session::open_file(pair.b, transfer, file, to, true));
    }
}

#[test]
fn a_send_with_a_descriptor_missing_is_refused_whole() {
    let pair = Pair::new("short");
    let source = pair.dir.join("one");
    fs::write(&source, b"x").unwrap();
    let file = File::open(&source).unwrap();
    assert!(session::open_file(pair.a, 1, 0, file, false));
    assert!(!session::command(pair.a, &offer(1, &["a", "b"])));
    assert!(!session::command(pair.a, &offer(1, &["a"])), "dropped");
    // Nothing is ready to be saved, and no session is no place to stage.
    let file = File::open(&source).unwrap();
    assert!(!session::open_file(pair.a, 1, 0, file, true));
    let file = File::open(&source).unwrap();
    assert!(!session::open_file(u64::MAX, 1, 0, file, false));
}

#[test]
fn cancel_staged_drops_only_that_request() {
    let pair = Pair::new("cancel-staged");
    let source = pair.dir.join("one");
    fs::write(&source, b"hello").unwrap();
    assert!(session::open_file(
        pair.a,
        1,
        0,
        File::open(&source).unwrap(),
        false
    ));
    assert!(session::open_file(
        pair.a,
        2,
        0,
        File::open(&source).unwrap(),
        false
    ));
    assert!(session::command(pair.a, &command(19, &1u32.to_be_bytes())));
    // Request 1 was drained: re-staging (1, 0) is accepted, and (2, 0) is still held.
    assert!(!session::command(pair.a, &offer(1, &["a.txt"])));
    assert!(session::open_file(
        pair.a,
        1,
        0,
        File::open(&source).unwrap(),
        false
    ));
    assert!(!session::open_file(
        pair.a,
        2,
        0,
        File::open(&source).unwrap(),
        false
    ));
    // Idempotent for an unknown request.
    assert!(session::command(pair.a, &command(19, &99u32.to_be_bytes())));
}

#[test]
fn malformed_send_descriptors_drains_staged_fds() {
    let pair = Pair::new("bad-op17");
    let source = pair.dir.join("one");
    fs::write(&source, b"data").unwrap();

    // RelPath::parse error ("../escape") must drain staged FDs for request 9.
    assert!(session::open_file(
        pair.a,
        9,
        0,
        File::open(&source).unwrap(),
        false
    ));
    assert!(!session::command(pair.a, &offer(9, &["../escape"])));
    assert!(!session::command(pair.a, &offer(9, &["good.txt"])));
    assert!(session::open_file(
        pair.a,
        9,
        0,
        File::open(&source).unwrap(),
        false
    ));

    // Truncated op 17 payload must also drain staged FDs for request 10.
    assert!(session::open_file(
        pair.a,
        10,
        0,
        File::open(&source).unwrap(),
        false
    ));
    let mut truncated = 10u32.to_be_bytes().to_vec();
    truncated.extend_from_slice(&5u16.to_be_bytes());
    assert!(!session::command(pair.a, &command(17, &truncated)));
    assert!(session::open_file(
        pair.a,
        10,
        0,
        File::open(&source).unwrap(),
        false
    ));
}

#[test]
fn discard_file_removes_spooled_file_and_prunes() {
    let pair = Pair::with("discard", 1);
    connect(pair.a, pair.b);
    wait_for(pair.a, 18);
    wait_for(pair.b, 18);
    let contents = [b"skip-me".to_vec(), b"keep-me".to_vec()];
    for (index, content) in contents.iter().enumerate() {
        let source = pair.dir.join(format!("src{index}"));
        fs::write(&source, content).unwrap();
        assert!(session::open_file(
            pair.a,
            3,
            index as u32,
            File::open(&source).unwrap(),
            false
        ));
    }
    assert!(session::command(pair.a, &offer(3, &["a.bin", "b.bin"])));
    let transfer = u32_at(&wait_for(pair.b, 5), 0);
    assert!(session::command(
        pair.b,
        &command(18, &transfer.to_be_bytes())
    ));

    let mut ready_files = Vec::new();
    while ready_files.len() < 2 {
        ready_files.push(u32_at(&wait_for(pair.b, 20), 4));
    }
    assert!(ready_files.contains(&0) && ready_files.contains(&1));

    // Discard file 0 (op 20): spooled file is removed and cannot be saved.
    let mut discard_body = transfer.to_be_bytes().to_vec();
    discard_body.extend_from_slice(&0u32.to_be_bytes());
    assert!(session::command(pair.b, &command(20, &discard_body)));
    let target0 = pair.dir.join("out0");
    let to0 = File::create(&target0).unwrap();
    assert!(!session::open_file(pair.b, transfer, 0, to0, true));

    // Save file 1 normally.
    let target1 = pair.dir.join("out1");
    let to1 = File::create(&target1).unwrap();
    assert!(session::open_file(pair.b, transfer, 1, to1, true));
    let done = wait_for(pair.b, 21);
    assert_eq!((u32_at(&done, 4), done[8]), (1, 1));
    assert_eq!(fs::read(target1).unwrap(), contents[1]);

    // Verify no leftover spooled files remain on disk under inbox/.spool-*.
    for entry in fs::read_dir(pair.dir.join("in")).unwrap().flatten() {
        if entry.file_name().to_string_lossy().starts_with(".spool-") {
            assert_eq!(fs::read_dir(entry.path()).unwrap().count(), 0);
        }
    }
}
