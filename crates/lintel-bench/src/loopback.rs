//! Whole transfers over one, two and three unlimited lanes, and which threads
//! were busy: a thread near 100 % of a core is what holds the others back.
//! "Moving" ends with the last acknowledged byte; the rest is the flush to disk.

use std::path::Path;
use std::time::{Duration, Instant};

use lintel_core::Event;
use lintel_proto::TransportChannel::{Usb, WifiDirect, WifiLan};

use crate::lanes::{Pair, SIZE, source};
use crate::{Outcome, sys};

const RUNS: usize = 3;

pub fn run(dir: &Path) -> Outcome {
    let path = source(dir)?;
    // Interleaved, so that a slow moment of the disk does not land on one case.
    let mut speeds = [const { Vec::new() }; 3];
    let mut flushes = [const { Vec::new() }; 3];
    let mut cpu = [const { Vec::new() }; 3];
    let mut busiest = String::new();
    for _ in 0..RUNS {
        for lanes in 1..=3 {
            let mut pair = Pair::new(dir)?;
            for kind in &[WifiLan, Usb, WifiDirect][..lanes] {
                pair.join(*kind, None)?;
            }
            let (before, start) = (sys::threads(), Instant::now());
            pair.send(path.clone())?;
            let (moved, busy) = finish(&mut pair, start, &before)?;
            let took = start.elapsed();
            speeds[lanes - 1].push(SIZE as f64 / moved.as_secs_f64() / 1e6);
            flushes[lanes - 1].push((took - moved).as_secs_f64());
            cpu[lanes - 1].push(
                sys::busy_since(&before)
                    .iter()
                    .map(|t| t.1.as_secs_f64())
                    .sum(),
            );
            if lanes == 2 {
                busiest = busy
                    .iter()
                    .take(6)
                    .map(|(name, spent)| {
                        let share = spent.as_secs_f64() / moved.as_secs_f64() * 100.0;
                        format!("  {name:<4} {share:>4.0} % of a core\n")
                    })
                    .collect();
            }
            pair.close();
        }
    }
    for (n, ((speed, flush), cpu)) in speeds.into_iter().zip(flushes).zip(cpu).enumerate() {
        let (speed, flush, cpu) = (sys::spread(speed), sys::spread(flush), sys::spread(cpu));
        println!(
            "{} lane(s)  moving {speed} MB/s, then flush {flush} s, cpu {cpu} s per GiB",
            n + 1
        );
    }
    print!("threads while bytes moved, last run with 2 lanes (tx sends, rx receives):\n{busiest}");
    Ok(())
}

/// CPU time by thread name.
type Busy = Vec<(String, Duration)>;

/// Waits for the end. Returns when the last byte was acknowledged, and what
/// each thread had spent by then.
fn finish(
    pair: &mut Pair,
    start: Instant,
    before: &sys::Threads,
) -> Result<(Duration, Busy), Box<dyn std::error::Error>> {
    let wait = async {
        let mut moved = None;
        loop {
            match pair.events.recv().await {
                Some(Event::TransferComplete { .. }) => {
                    return moved.ok_or("no progress was reported".to_string());
                }
                Some(Event::Progress { done, total, .. }) if done >= total => {
                    moved.get_or_insert_with(|| (start.elapsed(), sys::busy_since(before)));
                }
                Some(Event::TransferFailed { code, .. }) => {
                    return Err(format!("transfer failed: {code}"));
                }
                Some(_) => {}
                None => return Err("the engine stopped".into()),
            }
        }
    };
    let limit = Duration::from_secs(300);
    Ok(pair
        .tx
        .block_on(async { tokio::time::timeout(limit, wait).await })??)
}
