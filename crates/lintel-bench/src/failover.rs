//! A fast lane goes silent mid-transfer: how long until bytes move again on
//! what is left, and how long until the engine calls the lane dead.

use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

use lintel_core::Event;
use lintel_proto::TransportChannel::{self, BluetoothRfcomm, Usb, WifiLan};

use crate::lanes::{Limits, Pair, source};
use crate::{Outcome, sys};

const RUNS: usize = 3;
const WARM_UP: Duration = Duration::from_millis(1_500);
/// Longer than a silent lane is kept open.
const WATCH: Duration = Duration::from_secs(7);

pub fn run(dir: &Path) -> Outcome {
    let path = source(dir)?;
    for (name, kind, rate) in [
        ("usb 20 MB/s", Usb, 20_000_000),
        ("bluetooth 150 kB/s", BluetoothRfcomm, 150_000),
    ] {
        let (mut gaps, mut deaths, mut requeued) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..RUNS {
            let seen = freeze(dir, &path, kind, rate)?;
            gaps.push(seen.gap.as_secs_f64() * 1e3);
            deaths.extend(seen.dead.map(|d| d.as_secs_f64() * 1e3));
            requeued.push(seen.requeued as f64 / 1024.0);
        }
        println!("wifi 40 MB/s frozen, {name} left:");
        println!("  longest gap        {} ms", sys::spread(gaps));
        println!(
            "  called dead after  {} ms ({} of {RUNS} runs)",
            sys::spread(deaths.clone()),
            deaths.len()
        );
        println!("  moved to the rest  {} KiB", sys::spread(requeued));
    }
    Ok(())
}

struct Seen {
    gap: Duration,
    dead: Option<Duration>,
    requeued: u64,
}

fn freeze(
    dir: &Path,
    path: &Path,
    kind: TransportChannel,
    rate: u64,
) -> Result<Seen, Box<dyn std::error::Error>> {
    let mut pair = Pair::new(dir)?;
    let wifi = Limits {
        rate: Some(40_000_000),
        ..Limits::default()
    };
    pair.join(WifiLan, Some(wifi.clone()))?;
    pair.join(
        kind,
        Some(Limits {
            rate: Some(rate),
            ..Limits::default()
        }),
    )?;
    pair.send(path.to_owned())?;
    std::thread::sleep(WARM_UP);
    while pair.events.try_recv().is_ok() {}

    wifi.frozen.store(true, SeqCst);
    let start = Instant::now();
    let (mut last, mut seen) = (
        start,
        Seen {
            gap: Duration::ZERO,
            dead: None,
            requeued: 0,
        },
    );
    let events = &mut pair.events;
    pair.tx.block_on(async {
        while let Ok(Some(event)) =
            tokio::time::timeout_at((start + WATCH).into(), events.recv()).await
        {
            match event {
                Event::Progress { .. } => {
                    seen.gap = seen.gap.max(last.elapsed());
                    last = Instant::now();
                }
                Event::LinkDown {
                    channel: WifiLan,
                    requeued,
                    ..
                } => {
                    (seen.dead, seen.requeued) = (Some(start.elapsed()), requeued);
                    break;
                }
                _ => {}
            }
        }
    });
    // Also a stall that had not ended when we stopped looking.
    seen.gap = seen.gap.max(last.elapsed());
    pair.close();
    Ok(seen)
}
