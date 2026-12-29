//! Directory leases: two transfers never write the same top-level subtree of
//! an inbox at once. Disjoint subtrees run concurrently.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use lintel_proto::{Entry, EntryKind, Manifest, RelPath};

/// A lease not renewed for this long is free again.
pub const LEASE_TTL: Duration = Duration::from_secs(600);

struct Lease {
    root: PathBuf,
    name: String,
    owner: u64,
    expires: Instant,
}

/// Shared by every engine writing to this process's inboxes.
#[derive(Default)]
pub struct LeaseTable(Mutex<Vec<Lease>>);

impl LeaseTable {
    /// Takes or renews the lease on `root/name`. `false` if another owner has it.
    pub fn acquire(&self, root: &Path, name: &str, owner: u64, now: Instant) -> bool {
        let Ok(mut leases) = self.0.lock() else {
            return false;
        };
        leases.retain(|l| l.expires > now);
        let expires = now + LEASE_TTL;
        if let Some(l) = leases.iter_mut().find(|l| {
            // An owner's own names match exactly; only others can clash.
            l.root == root && (l.name == name || (l.owner != owner && same_name(&l.name, name)))
        }) {
            if l.owner != owner {
                return false;
            }
            l.expires = expires;
        } else {
            leases.push(Lease {
                root: root.to_owned(),
                name: name.to_owned(),
                owner,
                expires,
            });
        }
        true
    }

    /// Extends every lease of a transfer that is still running.
    pub fn renew(&self, owner: u64, now: Instant) {
        if let Ok(mut leases) = self.0.lock() {
            for l in leases.iter_mut().filter(|l| l.owner == owner) {
                l.expires = now + LEASE_TTL;
            }
        }
    }

    pub fn release(&self, owner: u64) {
        if let Ok(mut leases) = self.0.lock() {
            leases.retain(|l| l.owner != owner);
        }
    }
}

/// Whether two folder names are one on a case- or form-folding disk. Asks
/// the manifest, so the two can never disagree.
fn same_name(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    let mut seen = Manifest::new(0);
    let mut push = |name: &str| {
        let kind = EntryKind::Folder;
        RelPath::parse(name).map(|path| seen.push(Entry { path, kind }).is_ok())
    };
    matches!(push(a), Ok(true)) && matches!(push(b), Ok(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_subtree_is_exclusive() {
        let (table, now, root) = (LeaseTable::default(), Instant::now(), Path::new("in"));
        assert!(table.acquire(root, "a", 1, now));
        assert!(table.acquire(root, "b", 2, now));
        assert!(!table.acquire(root, "A", 2, now));
        assert!(table.acquire(root, "a", 2, now + LEASE_TTL));
        for (held, clash) in [("caf\u{e9}", "CAFE\u{301}"), ("stra\u{df}e", "STRASSE")] {
            assert!(table.acquire(root, held, 4, now));
            assert!(!table.acquire(root, clash, 5, now), "{held}");
        }
        assert!(table.acquire(root, "Photo", 6, now));
        assert!(!table.acquire(root, "pHOTO", 7, now));
        table.release(2);
        assert!(table.acquire(root, "a", 3, now));
    }
}
