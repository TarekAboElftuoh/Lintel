use std::fs;
use std::path::PathBuf;

use lintel_proto::RelPath;

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lintel-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A new install has no receive folder yet, and the user may delete it later.
#[test]
fn a_missing_receive_folder_is_made() {
    let dir = scratch("fresh");
    let root = dir.join("Downloads/Lintel");
    let mut inbox = Inbox::new(root.clone());
    for name in ["a.bin", "sub/b.bin"] {
        let mut part = PartFile::new(&inbox, RelPath::parse(name).unwrap(), 1, 0);
        part.write_at(&mut inbox, 0, b"abc").unwrap();
        assert!(part.commit(&mut inbox, Conflict::KeepBoth).unwrap());
        assert_eq!(fs::read(root.join(name)).unwrap(), b"abc");
        drop(part);
        inbox.release();
        fs::remove_dir_all(&root).unwrap();
    }
    fs::remove_dir_all(dir).unwrap();
}

/// Eviction of the handle cache must not unpin a file being written.
#[test]
fn eviction_keeps_the_folders_of_an_open_file() {
    let dir = scratch("pins");
    let mut inbox = Inbox::new(dir.clone());
    let rel = RelPath::parse("live/a.bin").unwrap();
    let mut part = PartFile::new(&inbox, rel, 1, 0);
    part.write_at(&mut inbox, 0, b"abc").unwrap();
    for i in 0..300 {
        let other = RelPath::parse(&format!("d{i}")).unwrap();
        inbox.ensure_dir(&other).unwrap();
    }
    // Windows refuses to rename a folder while it is held.
    #[cfg(windows)]
    assert!(fs::rename(dir.join("live"), dir.join("moved")).is_err());
    assert!(part.commit(&mut inbox, Conflict::KeepBoth).unwrap());
    assert_eq!(fs::read(dir.join("live/a.bin")).unwrap(), b"abc");
    drop((part, inbox));
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_linked_folder_is_refused_before_and_during_a_write() {
    use std::os::unix::fs::symlink;
    let dir = scratch("links");
    let outside = scratch("outside");
    symlink(&outside, dir.join("evil")).unwrap();
    let mut inbox = Inbox::new(dir.clone());
    let evil = RelPath::parse("evil/a.bin").unwrap();
    assert!(inbox.ensure_parent(&evil).is_err());

    let rel = RelPath::parse("live/a.bin").unwrap();
    let mut part = PartFile::new(&inbox, rel, 1, 0);
    part.write_at(&mut inbox, 0, b"abc").unwrap();
    fs::rename(dir.join("live"), dir.join("moved")).unwrap();
    symlink(&outside, dir.join("live")).unwrap();
    assert!(part.commit(&mut inbox, Conflict::Replace).is_err());
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    fs::remove_dir_all(dir).unwrap();
    fs::remove_dir_all(outside).unwrap();
}

#[cfg(windows)]
#[test]
fn walk_does_not_follow_a_junction() {
    let dir = scratch("junction");
    let (src, outside) = (dir.join("src"), dir.join("outside"));
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), b"x").unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(src.join("link"))
        .arg(&outside)
        .output()
        .unwrap();
    assert!(made.status.success());
    let found = crate::walk::walk(std::slice::from_ref(&src)).unwrap();
    assert_eq!(found.len(), 1, "only the folder itself");
    let mut inbox = Inbox::new(src);
    let through = RelPath::parse("link/a.bin").unwrap();
    assert!(inbox.ensure_parent(&through).is_err());
    fs::remove_dir(dir.join("src/link")).unwrap();
    fs::remove_dir_all(dir).unwrap();
}
