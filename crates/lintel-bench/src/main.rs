//! `lintel-bench crypto|disk|loopback|failover|idle [DIR]`
//! `lintel-bench keygen FILE`, then `recv FILE ADDR KIND DIR` on one device and
//! `send FILE ADDR KIND PATH` on the other, to time one real lane.
//! `bond FILE DIR KIND@ADDR...` receives over several lanes at once.
//! Run one command at a time: they compete for the same cores and disk.

mod bond;
mod crypto;
mod disk;
mod failover;
mod idle;
mod lanes;
mod loopback;
mod remote;
mod sys;

use std::path::PathBuf;
use std::process::ExitCode;

pub type Outcome = Result<(), Box<dyn std::error::Error>>;

fn run(args: &[String]) -> Outcome {
    let arg = |n: usize| args.get(n).map(String::as_str);
    let dir = || arg(1).map_or_else(|| std::env::temp_dir().join("lintel-bench"), PathBuf::from);
    match (arg(0), arg(1), arg(2), arg(3), arg(4)) {
        (Some("crypto"), ..) => crypto::run(),
        (Some("disk"), ..) => disk::run(&dir()),
        (Some("loopback"), ..) => loopback::run(&dir()),
        (Some("failover"), ..) => failover::run(&dir()),
        (Some("idle"), ..) => idle::run(&dir()),
        (Some("keygen"), Some(file), ..) => remote::keygen(file.as_ref()),
        (Some("recv"), Some(keys), Some(addr), Some(kind), Some(dir)) => {
            remote::recv(keys.as_ref(), addr, kind, dir.as_ref())
        }
        (Some("send"), Some(keys), Some(addr), Some(kind), Some(path)) => {
            remote::send(keys.as_ref(), addr, kind, path.as_ref())
        }
        (Some("bond"), Some(keys), Some(dir), Some(_), _) => {
            bond::recv(keys.as_ref(), dir.as_ref(), &args[3..])
        }
        _ => Err(
            "usage: lintel-bench crypto|disk|loopback|failover|idle [DIR], or keygen|recv|send|bond"
                .into(),
        ),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lintel-bench: {error}");
            ExitCode::FAILURE
        }
    }
}
