//! BLAKE3 leaves and file root exactly as protocol §6 `DONE` defines them.

use lintel_proto::resume::LEAF_SIZE;

/// Domain tag of the file root.
const ROOT_DOMAIN: &[u8] = b"Lintel-FileRoot-v2";
/// Resends of one leaf before `ERROR(9)`.
pub const MAX_LEAF_RETRIES: u8 = 3;

/// Leaves in a file of `size` bytes; a 0-byte file has none.
pub fn leaf_count(size: u64) -> u64 {
    size.div_ceil(LEAF_SIZE)
}

/// `(start, len)` of leaf `index`, if it exists.
pub fn leaf_range(size: u64, index: u64) -> Option<(u64, u64)> {
    let start = index.checked_mul(LEAF_SIZE).filter(|s| *s < size)?;
    Some((start, LEAF_SIZE.min(size - start)))
}

pub fn leaf_hash(leaf: &[u8]) -> [u8; 32] {
    *blake3::hash(leaf).as_bytes()
}

/// `BLAKE3("Lintel-FileRoot-v2" || leaf_0 || ... || leaf_{n-1})`.
pub fn file_root<'a>(leaves: impl IntoIterator<Item = &'a [u8; 32]>) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(ROOT_DOMAIN);
    for leaf in leaves {
        hasher.update(leaf);
    }
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_and_root() {
        assert_eq!(leaf_count(0), 0);
        assert_eq!(leaf_count(LEAF_SIZE), 1);
        assert_eq!(leaf_count(LEAF_SIZE + 1), 2);
        assert_eq!(leaf_range(LEAF_SIZE + 1, 1), Some((LEAF_SIZE, 1)));
        assert_eq!(leaf_range(LEAF_SIZE, 1), None);
        assert_eq!(file_root([]), *blake3::hash(ROOT_DOMAIN).as_bytes());
        let leaf = leaf_hash(b"abc");
        let joined = [ROOT_DOMAIN, &leaf].concat();
        assert_eq!(file_root([&leaf]), *blake3::hash(&joined).as_bytes());
    }
}
