//! Debug builds only: `LINTEL_MBPS=1,120,0` gives a `--state=active` window
//! these speeds, one every four seconds, to look at the pace of the light.
//! `LINTEL_FRAMES=1` writes how many frames each second had, and how many of
//! them nobody could see. `LINTEL_STILL=1` is Reduce Motion without the setting.

use std::cell::RefCell;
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

pub fn still() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LINTEL_STILL").is_some())
}

pub fn count_frame(now: Instant, seen: bool) {
    static ON: OnceLock<bool> = OnceLock::new();
    thread_local!(static SINCE: RefCell<(Option<Instant>, Vec<f64>, u32)> = const { RefCell::new((None, Vec::new(), 0)) });
    if !*ON.get_or_init(|| std::env::var_os("LINTEL_FRAMES").is_some()) {
        return;
    }
    SINCE.with_borrow_mut(|(last, gaps, unseen)| {
        *unseen += u32::from(!seen);
        if let Some(last) = last.replace(now) {
            gaps.push((now - last).as_secs_f64() * 1e3);
        }
        if gaps.iter().sum::<f64>() < 1e3 {
            return;
        }
        gaps.sort_by(f64::total_cmp);
        let at = |k: f64| gaps[((gaps.len() - 1) as f64 * k) as usize];
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() % 1e3);
        eprintln!("{secs:.1} frames {} unseen {unseen} median {:.2} p95 {:.2} max {:.2} ms", gaps.len(), at(0.5), at(0.95), at(1.0));
        (*gaps, *unseen) = (Vec::new(), 0);
    });
}
