//! Two connected engines with nothing to do. Both ends run here, so one
//! device pays about half.

use std::path::Path;
use std::time::{Duration, Instant};

use lintel_proto::TransportChannel::{Usb, WifiLan};

use crate::lanes::Pair;
use crate::{Outcome, sys};

const WATCH: Duration = Duration::from_secs(15);

pub fn run(dir: &Path) -> Outcome {
    std::fs::create_dir_all(dir)?;
    let pair = Pair::new(dir)?;
    pair.join(WifiLan, None)?;
    pair.join(Usb, None)?;
    // Past the linger, so that what is measured is rest.
    std::thread::sleep(Duration::from_secs(5));
    let (before, wakes, start) = (sys::threads(), sys::wakeups(), Instant::now());
    std::thread::sleep(WATCH);
    let took = start.elapsed().as_secs_f64();
    let spent: f64 = sys::busy_since(&before)
        .iter()
        .map(|t| t.1.as_secs_f64())
        .sum();
    println!(
        "idle, 2 engines, 2 lanes: {:.2} % of a core",
        spent / took * 100.0
    );
    match (wakes, sys::wakeups()) {
        (Some(from), Some(to)) => println!(
            "wakeups              {:.0} a second",
            (to - from) as f64 / took
        ),
        _ => println!("wakeups              not counted on this system"),
    }
    pair.close();
    Ok(())
}
