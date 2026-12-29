//! `lintel-sign keygen --out FILE` makes the release key, once.
//! `lintel-sign sign --key FILE --dir DIR` signs `DIR\manifest.json`.
//! `lintel-sign verify --dir DIR [--pub HEX]` checks a signed folder.
//!
//! The private key exists only in FILE, sealed with a passphrase (D4). It is
//! never printed, never taken as an argument, and no network code is here.
#![deny(unsafe_code)]

mod key;
#[allow(unsafe_code)]
mod prompt;
mod release;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lintel_update::{Keyring, hex, unhex};

const USAGE: &str = "usage:
  lintel-sign keygen --out FILE
  lintel-sign sign   --key FILE --dir DIR
  lintel-sign verify --dir DIR [--pub HEX]";

type Outcome = Result<(), String>;

/// The value after `name`; every option may be given once.
fn option(args: &[String], name: &str) -> Option<String> {
    let at = args.iter().position(|arg| arg == name)?;
    args.get(at + 1).cloned()
}

fn path(args: &[String], name: &str) -> Result<PathBuf, String> {
    option(args, name).map(PathBuf::from).ok_or_else(|| format!("{name} is missing\n{USAGE}"))
}

fn keygen(args: &[String]) -> Outcome {
    let out = path(args, "--out")?;
    key::may_write(&out)?;
    let first = prompt::passphrase("New passphrase (12 characters or more): ")?;
    if *first != *prompt::passphrase("The same again: ")? {
        return Err("the two passphrases differ".into());
    }
    let public = key::create(&out, &first)?;
    println!("Private key: {} (back it up twice, offline)", out.display());
    println!("Public key:  {}", hex(&public));
    println!("Put the public key in crates/lintel-update/keys/current.pub and commit that file.");
    Ok(())
}

fn sign(args: &[String]) -> Outcome {
    let (key_file, dir) = (path(args, "--key")?, path(args, "--dir")?);
    // The files are checked before the passphrase is asked for.
    let manifest = release::load(&dir)?;
    let shown = release::describe(&dir, &manifest)?;
    println!("{shown}");
    let phrase = prompt::passphrase("Passphrase: ")?;
    let seed = key::open(&key_file, &phrase)?;
    let public = release::sign(&dir, &manifest, &seed)?;
    if Keyring::pinned().holds(&public) {
        println!("Signed: {}", dir.join(lintel_update::SIGNATURE_NAME).display());
        return Ok(());
    }
    // Installed copies would refuse it, so it must not be published.
    let _ = std::fs::remove_file(dir.join(lintel_update::SIGNATURE_NAME));
    Err(format!("this key is not built into Lintel: {}\nNothing was signed.", hex(&public)))
}

fn verify(args: &[String]) -> Outcome {
    let dir = path(args, "--dir")?;
    let keys = match option(args, "--pub") {
        Some(text) => Keyring::of(&[unhex(text.trim()).ok_or("--pub is not 64 hex digits")?]),
        None => Keyring::pinned(),
    };
    println!("{}", release::verify(Path::new(&dir), &keys)?);
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or_default();
    let done = match args.first().map(String::as_str) {
        Some("keygen") => keygen(rest),
        Some("sign") => sign(rest),
        Some("verify") => verify(rest),
        _ => Err(USAGE.into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
