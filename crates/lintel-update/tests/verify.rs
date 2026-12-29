//! Every way a release must be refused, and the one way it is taken.

use lintel_update::{
    Hasher, Keyring, MAX_MANIFEST, Refused, TARGET_ANDROID, TARGET_WINDOWS, build_number, hex, open, sign,
};

const SEED: [u8; 32] = [7; 32];
const PAYLOAD: &[u8] = b"a new Lintel.exe";

fn sha(bytes: &[u8]) -> ([u8; 32], String) {
    let mut hasher = Hasher::default();
    hasher.update(bytes);
    let (_, sha) = hasher.finish();
    (sha, hex(&sha))
}

/// The layout that `.github/workflows/release.yml` writes.
fn manifest(version: &str, build: u64) -> String {
    let (size, sha) = (PAYLOAD.len(), sha(PAYLOAD).1);
    format!(
        r#"{{
  "schema": 1, "app": "online.ta13.lintel", "version": "{version}", "build": {build},
  "released": "2027-02-01",
  "files": [
    {{"target": "windows-x64", "kind": "exe", "name": "Lintel-v{version}-windows-x64.exe", "size": {size}, "sha256": "{sha}"}}
  ]
}}
"#
    )
}

fn signed(text: &str) -> (Keyring, [u8; 64]) {
    let (public, signature) = sign(&SEED, text.as_bytes());
    (Keyring::of(&[public]), signature)
}

fn opened(text: &str) -> Result<lintel_update::Manifest, Refused> {
    let (keys, signature) = signed(text);
    open(text.as_bytes(), &signature, &keys)
}

#[test]
fn a_signed_newer_release_is_taken() {
    let release = opened(&manifest("2.0.0", 2_000_000)).unwrap();
    assert_eq!((release.version(), release.build()), ("2.0.0", 2_000_000));
    assert_eq!(release.newer(1_000, 0), Ok(()));
    let file = release.file(TARGET_WINDOWS, "exe").unwrap();
    let mut hasher = Hasher::default();
    PAYLOAD.chunks(3).for_each(|part| hasher.update(part));
    assert_eq!(hasher.check(file), Ok(()));
}

#[test]
fn any_changed_byte_breaks_the_signature() {
    let text = manifest("2.0.0", 2_000_000);
    let (keys, signature) = signed(&text);
    for at in 0..text.len() {
        let mut bytes = text.clone().into_bytes();
        bytes[at] ^= 1;
        assert_eq!(open(&bytes, &signature, &keys), Err(Refused::BadSignature), "byte {at}");
    }
    for at in 0..signature.len() {
        let mut broken = signature;
        broken[at] ^= 1;
        assert_eq!(open(text.as_bytes(), &broken, &keys), Err(Refused::BadSignature), "byte {at}");
    }
}

#[test]
fn unsigned_or_signed_by_another_key_is_refused() {
    let text = manifest("2.0.0", 2_000_000);
    let (keys, _) = signed(&text);
    let (_, stranger) = sign(&[8; 32], text.as_bytes());
    for signature in [&stranger[..], &[][..], &[0; 64][..], &[0; 63][..], &[0; 65][..]] {
        assert_eq!(open(text.as_bytes(), signature, &keys), Err(Refused::BadSignature));
    }
}

#[test]
fn without_a_key_nothing_is_trusted() {
    let text = manifest("2.0.0", 2_000_000);
    let (_, signature) = signed(&text);
    assert_eq!(open(text.as_bytes(), &signature, &Keyring::default()), Err(Refused::NoKey));
}

#[test]
fn the_spare_key_works_too() {
    let text = manifest("2.0.0", 2_000_000);
    let ((current, _), (spare, signature)) = (sign(&[9; 32], b""), sign(&SEED, text.as_bytes()));
    assert!(open(text.as_bytes(), &signature, &Keyring::of(&[current, spare])).is_ok());
}

#[test]
fn a_signature_without_the_context_is_refused() {
    use ed25519_dalek::{Signer, SigningKey};
    let text = manifest("2.0.0", 2_000_000);
    let bare = SigningKey::from_bytes(&SEED).sign(text.as_bytes()).to_bytes();
    assert_eq!(open(text.as_bytes(), &bare, &signed(&text).0), Err(Refused::BadSignature));
}

#[test]
fn older_and_equal_builds_are_refused() {
    let release = opened(&manifest("1.4.2", 1_004_002)).unwrap();
    assert_eq!(release.newer(1_004_002, 0), Err(Refused::UpToDate));
    assert_eq!(release.newer(1_005_000, 0), Err(Refused::Downgrade));
    // Replayed after a newer one ran here and the exe was put back by hand.
    assert_eq!(release.newer(1_000_000, 1_005_000), Err(Refused::Downgrade));
    assert_eq!(release.newer(1_000_000, 1_004_002), Ok(()), "a second try after a rollback");
}

#[test]
fn a_release_may_need_a_step_before_it() {
    let text = manifest("3.0.0", 3_000_000).replace("\"schema\": 1,", "\"schema\": 1, \"min_from_build\": 2000000,");
    let release = opened(&text).unwrap();
    assert_eq!(release.newer(1_000_000, 0), Err(Refused::NeedsStep));
    assert_eq!(release.newer(2_000_000, 0), Ok(()));
}

#[test]
fn another_platform_or_kind_is_refused() {
    let release = opened(&manifest("2.0.0", 2_000_000)).unwrap();
    assert_eq!(release.file(TARGET_ANDROID, "apk"), Err(Refused::WrongTarget));
    assert_eq!(release.file(TARGET_WINDOWS, "portable-zip"), Err(Refused::WrongTarget));
}

#[test]
fn a_swapped_short_or_long_file_is_damaged() {
    let release = opened(&manifest("2.0.0", 2_000_000)).unwrap();
    let file = release.file(TARGET_WINDOWS, "exe").unwrap();
    let longer = [PAYLOAD, b"!"].concat();
    for bytes in [&b"A new Lintel.exe"[..], &PAYLOAD[1..], &longer, b""] {
        let mut hasher = Hasher::default();
        hasher.update(bytes);
        assert_eq!(hasher.check(file), Err(Refused::Damaged));
    }
}

#[test]
fn a_signed_but_unsound_manifest_is_refused() {
    let good = manifest("2.0.0", 2_000_000);
    let sha = sha(PAYLOAD).1;
    let row = good.lines().find(|l| l.contains("\"exe\"")).unwrap().to_string();
    let bad = [
        good.replace("\"schema\": 1", "\"schema\": 2"),
        good.replace("online.ta13.lintel", "com.example"),
        good.replace("2000000", "2000001"),
        good.replace("\"2.0.0\"", "\"2.0\""),
        good.replace("Lintel-v2.0.0-windows-x64.exe", "../Lintel.exe"),
        good.replace("Lintel-v2.0.0-windows-x64.exe", "C:evil.exe"),
        good.replace("\"size\": 16", "\"size\": 0"),
        good.replace("\"size\": 16", "\"size\": 99999999999"),
        good.replace(&sha, &sha.to_uppercase()),
        good.replace(&sha, "00"),
        good.replace(&row, &format!("{row},\n{row}")),
        "[]".into(),
        String::new(),
    ];
    for text in bad {
        assert_eq!(opened(&text), Err(Refused::BadManifest), "{text}");
    }
    let huge = good + &" ".repeat(MAX_MANIFEST);
    assert_eq!(opened(&huge), Err(Refused::BadManifest));
}

#[test]
fn build_numbers_only_grow_with_the_version() {
    assert_eq!(build_number("0.1.0"), Some(1_000));
    assert_eq!(build_number("2.10.3"), Some(2_010_003));
    for bad in ["", "1", "1.2", "1.2.3.4", "1.1000.0", "1.0.1000", "01.0.0", "1.0.0-rc1", "+1.0.0", "2100.0.0", "1..0"] {
        assert_eq!(build_number(bad), None, "{bad}");
    }
}
