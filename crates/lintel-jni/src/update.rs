//! `UpdateVerifier.kt`: may this release be installed over this app? The same
//! crate decides on Windows. Only the answer crosses; Kotlin hashes the APK.

use jni::EnvUnowned;
use jni::objects::{JByteArray, JClass};
use jni::sys::{jbyteArray, jlong};
use lintel_update::{Artifact, Keyring, MAX_MANIFEST, Manifest, Refused, SIGNATURE_LEN, TARGET_ANDROID, open};

use crate::ffi::guard;

/// `0 | build u64 | size u64 | sha256 | version length u8 | version | name`,
/// or the one byte of [`Refused`]. Big-endian, as everywhere.
fn answer(raw: &[u8], signature: &[u8], installed: u64, highest: u64, keys: &Keyring) -> Vec<u8> {
    let judge = || -> Result<(Manifest, Artifact), Refused> {
        let manifest = open(raw, signature, keys)?;
        manifest.newer(installed, highest)?;
        let file = manifest.file(TARGET_ANDROID, "apk")?.clone();
        Ok((manifest, file))
    };
    let (manifest, file) = match judge() {
        Ok(found) => found,
        Err(why) => return vec![why as u8],
    };
    let Ok(length) = u8::try_from(manifest.version().len()) else { return vec![Refused::BadManifest as u8] };
    let mut out = vec![0];
    out.extend_from_slice(&manifest.build().to_be_bytes());
    out.extend_from_slice(&file.size.to_be_bytes());
    out.extend_from_slice(&file.sha256);
    out.push(length);
    out.extend_from_slice(manifest.version().as_bytes());
    out.extend_from_slice(file.name.as_bytes());
    out
}

/// Null for anything but two arrays of a possible size.
#[unsafe(no_mangle)]
pub extern "system" fn Java_online_ta13_lintel_update_UpdateVerifier_nativeVerify<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    manifest: JByteArray<'l>,
    signature: JByteArray<'l>,
    installed: jlong,
    highest: jlong,
) -> jbyteArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        // Measured before they are copied.
        let fits = manifest.len(env).ok()? <= MAX_MANIFEST && signature.len(env).ok()? <= SIGNATURE_LEN;
        if !fits {
            return None;
        }
        let (raw, signature) = (env.convert_byte_array(&manifest).ok()?, env.convert_byte_array(&signature).ok()?);
        let (installed, highest) = (u64::try_from(installed).ok()?, u64::try_from(highest).ok()?);
        let answer = answer(&raw, &signature, installed, highest, &Keyring::pinned());
        Some(env.byte_array_from_slice(&answer).ok()?.into_raw())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_good_release_crosses_whole_and_a_bad_one_as_its_reason() {
        let sha = "ab".repeat(32);
        let row = |target: &str, kind: &str| {
            format!(r#"{{"schema":1,"app":"online.ta13.lintel","version":"2.0.0","build":2000000,
            "files":[{{"target":"{target}","kind":"{kind}","name":"Lintel.apk","size":513,"sha256":"{sha}"}}]}}"#)
        };
        let raw = row("android-arm64", "apk");
        let (public, signature) = lintel_update::sign(&[6; 32], raw.as_bytes());
        let keys = Keyring::of(&[public]);
        let good = answer(raw.as_bytes(), &signature, 1_000, 0, &keys);
        // UpdateVerifierTest.kt reads these same bytes.
        let want = [&[0][..], &2_000_000u64.to_be_bytes(), &513u64.to_be_bytes(), &[0xab; 32], &[5], b"2.0.0", b"Lintel.apk"].concat();
        assert_eq!(good, want);
        assert_eq!(answer(raw.as_bytes(), &signature, 2_000_000, 0, &keys), [Refused::UpToDate as u8]);
        assert_eq!(answer(raw.as_bytes(), &signature, 1_000, 3_000_000, &keys), [Refused::Downgrade as u8]);
        assert_eq!(answer(raw.as_bytes(), &[0; 64], 1_000, 0, &keys), [Refused::BadSignature as u8]);
        assert_eq!(answer(raw.as_bytes(), &signature, 1_000, 0, &Keyring::default()), [Refused::NoKey as u8]);
        let other = row("windows-x64", "exe");
        let signature = lintel_update::sign(&[6; 32], other.as_bytes()).1;
        assert_eq!(answer(other.as_bytes(), &signature, 1_000, 0, &keys), [Refused::WrongTarget as u8]);
    }
}
