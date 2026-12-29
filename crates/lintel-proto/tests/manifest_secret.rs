use lintel_proto::manifest::{MAX_PATH_BYTES, MAX_SEEN_NODES};
use lintel_proto::{Entry, EntryKind, Manifest, ManifestError, RelPath, SasNonce, Secret};
use subtle::ConstantTimeEq;
use zeroize::ZeroizeOnDrop;

fn file(path: &str, size: u64) -> Entry {
    Entry {
        path: RelPath::parse(path).unwrap(),
        kind: EntryKind::File { size, mtime_ms: 0 },
    }
}

fn folder(path: &str) -> Entry {
    Entry {
        path: RelPath::parse(path).unwrap(),
        kind: EntryKind::Folder,
    }
}

#[test]
fn manifest_indexes_and_totals() {
    let mut m = Manifest::new(3);
    assert_eq!(m.push(file("d/a", 4)), Ok(0));
    assert_eq!(m.push(folder("d")), Ok(1), "implied folder may be listed");
    assert_eq!(m.push(file("d/empty", 0)), Ok(2));
    assert_eq!(m.push(folder("e")), Ok(3));
    assert_eq!((m.transfer(), m.total_bytes()), (3, 4));
    assert_eq!(m.entries().len(), 4);
}

#[test]
fn manifest_rejects_collisions_without_side_effects() {
    let mut m = Manifest::new(1);
    m.push(file("Dir/File", 1)).unwrap();
    m.push(folder("box")).unwrap();
    let cases = [
        (file("Dir/File", 1), ManifestError::Duplicate),
        (folder("box"), ManifestError::Duplicate),
        (file("Dir/file", 1), ManifestError::CaseCollision),
        (file("dir/other", 1), ManifestError::CaseCollision),
        (folder("BOX"), ManifestError::CaseCollision),
        (file("Dir", 1), ManifestError::FileAsFolder),
        (file("box", 1), ManifestError::FileAsFolder),
        (folder("Dir/File"), ManifestError::FileAsFolder),
        (file("Dir/File/x", 1), ManifestError::FileAsFolder),
        (file("new/big", u64::MAX), ManifestError::SizeOverflow),
    ];
    for (entry, want) in cases {
        assert_eq!(m.push(entry), Err(want));
    }
    assert_eq!((m.entries().len(), m.total_bytes()), (2, 1));
    // The rejected `new/big` must not have reserved the folder `new`.
    assert!(m.push(file("new", 1)).is_ok());
}

#[test]
fn manifest_rejects_unicode_case_folding_and_nfc_nfd_collisions() {
    let mut m = Manifest::new(1);
    m.push(file("straße.txt", 1)).unwrap();
    assert_eq!(m.push(file("STRAẞE.txt", 1)), Err(ManifestError::CaseCollision));
    assert_eq!(m.push(file("STRASSE.txt", 1)), Err(ManifestError::CaseCollision));

    m.push(file("caf\u{00E9}.txt", 1)).unwrap();
    assert_eq!(
        m.push(file("cafe\u{0301}.txt", 1)),
        Err(ManifestError::CaseCollision)
    );
    assert_eq!(
        m.push(file("CAFE\u{0301}.txt", 1)),
        Err(ManifestError::CaseCollision)
    );
}

#[test]
fn manifest_bounds_path_bytes_seen_nodes_and_hides_paths() {
    let mut m = Manifest::new(1);
    m.push(file("private-name", 1)).unwrap();
    assert!(!format!("{m:?}").contains("private"));
    let deep = vec!["d".repeat(255); 63].join("/");
    let refused = (0..2000).find_map(|i| m.push(file(&format!("r{i}/{deep}"), 0)).err());
    assert_eq!(refused, Some(ManifestError::TooManyEntries));
    assert!(m.path_bytes() <= MAX_PATH_BYTES);
    assert!(m.seen_nodes() <= MAX_SEEN_NODES);
}

#[test]
fn manifest_accounts_for_utf8_fold_expansion() {
    // U+0390 (2 UTF-8 bytes) expands under case folding; accounted bytes must exceed raw length.
    let mut m = Manifest::new(1);
    let comp = "\u{0390}".repeat(100);
    m.push(file(&comp, 0)).unwrap();
    assert!(m.path_bytes() > comp.len() * 3);
}

fn wiped_on_drop<T: ZeroizeOnDrop>() {}

#[test]
fn secrets_support_stack_free_init_ct_eq_redacted_debug_and_sas_nonce() {
    wiped_on_drop::<Secret<32>>();
    wiped_on_drop::<SasNonce>();

    let mut source = [0xAB; 32];
    let a: SasNonce = Secret::take_from(&mut source);
    assert_eq!(source, [0; 32]);
    assert_eq!(a.expose(), &[0xAB; 32]);

    let b: SasNonce = Secret::try_init(|buf| -> Result<(), ()> {
        buf.fill(0xAB);
        Ok(())
    })
    .unwrap();
    let c: SasNonce = Secret::try_init(|buf| -> Result<(), ()> {
        buf.fill(0xCD);
        Ok(())
    })
    .unwrap();

    assert!(bool::from(a.ct_eq(&b)));
    assert!(a.ct_eq_bool(&b));
    assert!(!bool::from(a.ct_eq(&c)));
    assert!(!a.ct_eq_bool(&c));

    let failed: Result<SasNonce, &'static str> = Secret::try_init(|buf| {
        buf.fill(0x42);
        Err("boom")
    });
    assert!(failed.is_err());

    let dbg = format!("{a:?}");
    assert_eq!(dbg, "Secret([REDACTED])");
    assert!(!dbg.contains("171"));
}
