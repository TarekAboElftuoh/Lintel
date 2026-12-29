use lintel_proto::resume::{LEAF_SIZE, MAX_EXTENTS};
use lintel_proto::{ExtentMap, FileResume, RelPath, ResumeError, ResumeKey};

const OK: [u8; 32] = [1; 32];
const BAD: [u8; 32] = [2; 32];

fn key(size: u64) -> ResumeKey {
    ResumeKey {
        peer: [7; 32],
        transfer: 1,
        path: RelPath::parse("a/b.bin").unwrap(),
        size,
        mtime_ms: 1000,
    }
}

#[test]
fn extents_merge_out_of_order_and_duplicates() {
    let mut m = ExtentMap::new(100);
    m.insert(50, 10).unwrap();
    m.insert(10, 10).unwrap();
    assert_eq!(m.ranges(), [(10, 20), (50, 60)]);
    assert_eq!(m.prefix_len(), 0);
    m.insert(50, 10).unwrap();
    m.insert(20, 30).unwrap();
    assert_eq!(m.ranges(), [(10, 60)]);
    m.insert(0, 10).unwrap();
    m.insert(5, 90).unwrap();
    assert_eq!(m.ranges(), [(0, 95)]);
    assert_eq!(m.prefix_len(), 95);
    assert!(m.covers(0, 95) && !m.covers(90, 6));
}

#[test]
fn extents_enforce_bounds() {
    let mut m = ExtentMap::new(10);
    assert!(m.insert(10, 0).is_ok());
    for (start, len) in [(10, 1), (11, 0), (0, 11), (u64::MAX, 1), (1, u64::MAX)] {
        assert_eq!(m.insert(start, len), Err(ResumeError::OutOfBounds));
        assert!(!m.covers(start, len));
    }
    assert!(m.ranges().is_empty());
}

#[test]
fn extents_cap_fragmentation_but_still_merge() {
    let max = MAX_EXTENTS as u64;
    let mut m = ExtentMap::new(4 * max);
    for i in 0..max {
        m.insert(2 * i, 1).unwrap();
    }
    assert_eq!(m.insert(3 * max, 1), Err(ResumeError::TooFragmented));
    m.insert(1, 1).unwrap();
    assert_eq!(m.ranges().len(), MAX_EXTENTS - 1);
    m.insert(3 * max, 1).unwrap();
}

#[test]
fn offset_advances_only_over_verified_leaves() {
    let size = 2 * LEAF_SIZE + 5;
    let mut f = FileResume::new(key(size));
    assert_eq!(f.leaf_range(2), Ok((2 * LEAF_SIZE, 5)));
    assert_eq!(f.leaf_range(3), Err(ResumeError::OutOfBounds));
    assert_eq!(f.leaf_range(u64::MAX), Err(ResumeError::OutOfBounds));

    f.record(0, size).unwrap();
    assert_eq!(f.verified_offset(), 0, "received is not verified");
    f.verify_leaf(1, &OK, &OK).unwrap();
    f.verify_leaf(2, &OK, &OK).unwrap();
    assert_eq!(f.verified_offset(), 0, "gap at leaf 0");
    assert_eq!(f.check_offset(1), Err(ResumeError::Unverified));
    f.verify_leaf(0, &OK, &OK).unwrap();
    assert_eq!(f.verified_offset(), size);
    assert!(f.is_complete());
    assert_eq!(f.check_offset(0), Ok(0));
    assert_eq!(f.check_offset(size), Ok(size));
    assert_eq!(f.check_offset(size + 1), Err(ResumeError::OutOfBounds));
    assert_eq!(f.check_offset(u64::MAX), Err(ResumeError::OutOfBounds));
}

#[test]
fn incomplete_or_corrupt_leaves_are_not_accepted() {
    let size = 2 * LEAF_SIZE;
    let mut f = FileResume::new(key(size));
    f.record(0, LEAF_SIZE - 1).unwrap();
    let got = f.verify_leaf(0, &OK, &OK);
    assert_eq!(got, Err(ResumeError::LeafIncomplete));

    f.record(0, size).unwrap();
    f.verify_leaf(0, &OK, &OK).unwrap();
    let got = f.verify_leaf(1, &OK, &BAD);
    assert_eq!(got, Err(ResumeError::DigestMismatch));
    assert_eq!(f.received().ranges(), [(0, LEAF_SIZE)]);
    assert_eq!(f.verified_offset(), LEAF_SIZE);
    assert!(!f.is_complete());
}

#[test]
fn rewriting_a_verified_leaf_unverifies_it() {
    let size = 2 * LEAF_SIZE;
    let mut f = FileResume::new(key(size));
    f.record(0, size).unwrap();
    f.verify_leaf(0, &OK, &OK).unwrap();
    f.verify_leaf(1, &OK, &OK).unwrap();
    f.record(0, 0).unwrap();
    assert!(f.is_complete(), "nothing was written");
    f.record(LEAF_SIZE, 1).unwrap();
    assert_eq!(f.verified_offset(), LEAF_SIZE);
    f.record(LEAF_SIZE - 1, 1).unwrap();
    assert_eq!(f.verified_offset(), 0);
    f.verify_leaf(0, &OK, &OK).unwrap();
    f.verify_leaf(1, &OK, &OK).unwrap();
    assert!(f.is_complete());
}

#[test]
fn empty_file_is_complete_at_zero() {
    let f = FileResume::new(key(0));
    assert!(f.is_complete());
    assert_eq!(f.check_offset(0), Ok(0));
    assert_eq!(f.check_offset(1), Err(ResumeError::OutOfBounds));
    assert_eq!(f.leaf_range(0), Err(ResumeError::OutOfBounds));
}

#[test]
fn any_source_change_restarts() {
    let f = FileResume::new(key(10));
    assert!(f.matches(&key(10)));
    let changes: [fn(&mut ResumeKey); 5] = [
        |k| k.peer = [8; 32],
        |k| k.transfer = 2,
        |k| k.path = RelPath::parse("a/c.bin").unwrap(),
        |k| k.size = 11,
        |k| k.mtime_ms = 1001,
    ];
    for change in changes {
        let mut other = key(10);
        change(&mut other);
        assert!(!f.matches(&other));
    }
}

#[test]
fn alternating_corrupt_leaves_cannot_bypass_max_extents() {
    let leaves = (MAX_EXTENTS as u64) * 2 + 4;
    let mut f = FileResume::new(key(leaves * LEAF_SIZE));
    f.record(0, leaves * LEAF_SIZE).unwrap();
    let mut hit_cap = false;
    for i in 1..leaves {
        if i % 2 == 1 {
            if f.verify_leaf(i, &OK, &BAD) == Err(ResumeError::TooFragmented) {
                hit_cap = true;
                break;
            }
        } else if f.verify_leaf(i, &OK, &OK) == Err(ResumeError::TooFragmented) {
            hit_cap = true;
            break;
        }
    }
    assert!(hit_cap);
    assert!(f.received().ranges().len() <= MAX_EXTENTS);
    assert!(f.verified().ranges().len() <= MAX_EXTENTS);
}

#[test]
fn rewrite_splits_cannot_bypass_verified_max_extents() {
    let leaves = (MAX_EXTENTS as u64) * 2 + 4;
    let mut f = FileResume::new(key(leaves * LEAF_SIZE));
    f.record(0, leaves * LEAF_SIZE).unwrap();
    for i in 0..leaves {
        f.verify_leaf(i, &OK, &OK).unwrap();
    }
    assert_eq!(f.verified().ranges().len(), 1);
    let mut hit_cap = false;
    for i in (1..leaves).step_by(2) {
        if f.record(i * LEAF_SIZE, 1) == Err(ResumeError::TooFragmented) {
            hit_cap = true;
            break;
        }
    }
    assert!(hit_cap);
    assert!(f.verified().ranges().len() <= MAX_EXTENTS);
}

#[test]
fn record_if_new_skips_duplicates_without_unverifying() {
    let size = 2 * LEAF_SIZE;
    let mut f = FileResume::new(key(size));
    assert_eq!(f.record_if_new(0, size), Ok(true));
    f.verify_leaf(0, &OK, &OK).unwrap();
    f.verify_leaf(1, &OK, &OK).unwrap();
    assert_eq!(f.record_if_new(LEAF_SIZE, 1), Ok(false));
    assert_eq!(f.verified_offset(), size);
    assert!(f.is_complete());
}
