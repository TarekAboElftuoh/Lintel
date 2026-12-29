//! CPU time per thread and wakeups, from the operating system.

use std::collections::HashMap;
use std::time::Duration;

/// Thread id to name and CPU time so far.
pub type Threads = HashMap<u32, (String, Duration)>;

/// `median (lowest-highest)`.
pub fn spread(mut values: Vec<f64>) -> String {
    values.sort_by(f64::total_cmp);
    match (values.first(), values.get(values.len() / 2), values.last()) {
        (Some(low), Some(mid), Some(high)) if *high < 100.0 => {
            format!("{mid:.1} ({low:.1}-{high:.1})")
        }
        (Some(low), Some(mid), Some(high)) => format!("{mid:.0} ({low:.0}-{high:.0})"),
        _ => "none".into(),
    }
}

/// CPU time spent since `before`, busiest thread first.
pub fn busy_since(before: &Threads) -> Vec<(String, Duration)> {
    let spent = |(id, (name, now)): (u32, (String, Duration))| {
        let then = before.get(&id).map_or(Duration::ZERO, |t| t.1);
        (name, now.saturating_sub(then))
    };
    let mut out: Vec<_> = threads().into_iter().map(spent).collect();
    out.sort_by_key(|t| std::cmp::Reverse(t.1));
    out
}

#[cfg(windows)]
pub fn wakeups() -> Option<u64> {
    None
}

#[cfg(windows)]
pub fn threads() -> Threads {
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HLOCAL, LocalFree};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, GetThreadDescription, GetThreadTimes, OpenThread,
        THREAD_QUERY_LIMITED_INFORMATION,
    };

    let mut out = Threads::new();
    // SAFETY: every pointer is to a live local of the documented type and size;
    // each handle and the name are released exactly once, after their last use.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else {
            return out;
        };
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut more = Thread32First(snapshot, &mut entry).is_ok();
        while more {
            if entry.th32OwnerProcessID == GetCurrentProcessId()
                && let Ok(thread) =
                    OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, entry.th32ThreadID)
            {
                let mut t = [FILETIME::default(); 4];
                let [made, ended, kernel, user] = &mut t;
                if GetThreadTimes(thread, made, ended, kernel, user).is_ok() {
                    let ticks = |f: FILETIME| {
                        u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime)
                    };
                    let mut name = String::new();
                    if let Ok(text) = GetThreadDescription(thread) {
                        name = text.to_string().unwrap_or_default();
                        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
                    }
                    let spent = Duration::from_nanos((ticks(t[2]) + ticks(t[3])) * 100);
                    out.insert(entry.th32ThreadID, (name, spent));
                }
                let _ = CloseHandle(thread);
            }
            more = Thread32Next(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    out
}

/// Files called `name` of every thread of this process, by thread id.
#[cfg(unix)]
fn tasks(name: &'static str) -> impl Iterator<Item = (u32, String)> {
    let tasks = std::fs::read_dir("/proc/self/task")
        .into_iter()
        .flatten()
        .flatten();
    tasks.filter_map(move |task| {
        let id = task.file_name().to_str()?.parse().ok()?;
        Some((id, std::fs::read_to_string(task.path().join(name)).ok()?))
    })
}

/// Times that threads went to sleep by themselves, which is as often as they woke.
#[cfg(unix)]
pub fn wakeups() -> Option<u64> {
    let count = |text: String| -> Option<u64> {
        let line = text
            .lines()
            .find(|l| l.starts_with("voluntary_ctxt_switches"))?;
        line.split_whitespace().last()?.parse().ok()
    };
    tasks("status").map(|(_, text)| count(text)).sum()
}

#[cfg(unix)]
pub fn threads() -> Threads {
    /// `USER_HZ`, which Linux fixes at 100 for programs.
    const TICK: Duration = Duration::from_millis(10);
    let parse = |(id, text): (u32, String)| {
        // `pid (name) state ...`: a name may itself hold spaces and brackets.
        let (head, rest) = text.rsplit_once(')')?;
        let name = head.split_once('(')?.1.to_owned();
        let mut fields = rest.split_whitespace().skip(11);
        let user: u32 = fields.next()?.parse().ok()?;
        let system: u32 = fields.next()?.parse().ok()?;
        Some((id, (name, TICK * (user + system))))
    };
    tasks("stat").filter_map(parse).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_is_median_and_range() {
        assert_eq!(spread(vec![300.0, 100.0, 200.0]), "200 (100-300)");
        assert_eq!(spread(vec![1.0]), "1.0 (1.0-1.0)");
        assert_eq!(spread(Vec::new()), "none");
    }

    #[test]
    fn a_busy_thread_is_seen() {
        let before = threads();
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(200) {
            std::hint::spin_loop();
        }
        let busiest = busy_since(&before).first().map(|t| t.1);
        assert!(busiest > Some(Duration::from_millis(50)), "{busiest:?}");
    }
}
