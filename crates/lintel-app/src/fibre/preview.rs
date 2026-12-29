//! Debug builds only: `LINTEL_MBPS=1,120,0` gives a `--state=active` window
//! these speeds, one every four seconds, to look at the pace of the light.

use std::sync::OnceLock;
use std::time::Instant;

pub fn bytes_per_sec() -> Option<u64> {
    static START: OnceLock<Option<(Instant, Vec<f64>)>> = OnceLock::new();
    let (start, steps) = START
        .get_or_init(|| {
            let steps: Vec<f64> =
                std::env::var("LINTEL_MBPS").ok()?.split(',').filter_map(|n| n.parse().ok()).collect();
            Some((Instant::now(), steps))
        })
        .as_ref()?;
    let at = start.elapsed().as_secs() as usize / 4;
    steps.get(at).or(steps.last()).map(|mbps| (mbps * 1e6) as u64)
}
