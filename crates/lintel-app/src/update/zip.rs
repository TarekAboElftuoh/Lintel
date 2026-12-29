//! Takes one named file out of a zip held in memory. The zip's signed hash is
//! checked before this runs, and the hash of the result after it.

const END: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const ENTRY: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const LOCAL: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];
const END_LEN: usize = 22;
const ENTRY_LEN: usize = 46;
const LOCAL_LEN: usize = 30;
const MAX_COMMENT: usize = 0xffff;

fn part(bytes: &[u8], at: usize, len: usize) -> Option<&[u8]> {
    bytes.get(at..at.checked_add(len)?)
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(part(bytes, at, 2)?.try_into().ok()?)))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(part(bytes, at, 4)?.try_into().ok()?)).ok()
}

/// `size` is the exact length the file must have.
pub fn extract(zip: &[u8], name: &str, size: u64) -> Option<Vec<u8>> {
    let size = usize::try_from(size).ok()?;
    let last = zip.len().checked_sub(END_LEN)?;
    let end = (last.saturating_sub(MAX_COMMENT)..=last).rev().find(|at| part(zip, *at, 4) == Some(&END[..]))?;
    let tail = part(zip, end, END_LEN)?;
    let mut at = u32_at(tail, 16)?;
    for _ in 0..u16_at(tail, 10)? {
        // Offsets come from the file: inside a fixed-size header they cannot overflow.
        let entry = part(zip, at, ENTRY_LEN)?;
        if entry[..4] != ENTRY {
            return None;
        }
        let [method, packed, full] = [u16_at(entry, 10)?, u32_at(entry, 20)?, u32_at(entry, 24)?];
        let [names, extra, comment] = [u16_at(entry, 28)?, u16_at(entry, 30)?, u16_at(entry, 32)?];
        if part(zip, at.checked_add(ENTRY_LEN)?, names)? == name.as_bytes() {
            if full != size {
                return None;
            }
            let local = u32_at(entry, 42)?;
            let head = part(zip, local, LOCAL_LEN)?;
            if head[..4] != LOCAL {
                return None;
            }
            let data = local.checked_add(LOCAL_LEN)?.checked_add(u16_at(head, 26)?)?.checked_add(u16_at(head, 28)?)?;
            let data = part(zip, data, packed)?;
            return match method {
                0 => Some(data.to_vec()),
                8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, size).ok(),
                _ => None,
            }
            .filter(|out| out.len() == size);
        }
        at = at.checked_add(ENTRY_LEN + names + extra + comment)?;
    }
    None
}

/// A zip with one file, as small as the format allows.
#[cfg(test)]
pub(super) fn pack(name: &str, data: &[u8], deflate: bool) -> Vec<u8> {
    let body = if deflate { miniz_oxide::deflate::compress_to_vec(data, 6) } else { data.to_vec() };
    let method = if deflate { 8u16 } else { 0 };
    let sizes = [(body.len() as u32).to_le_bytes(), (data.len() as u32).to_le_bytes()].concat();
    let names = (name.len() as u16).to_le_bytes();
    let head = [&[20, 0, 0, 0][..], &method.to_le_bytes(), &[0; 8], &sizes, &names, &[0, 0]].concat();
    let local = [&LOCAL[..], &head, name.as_bytes(), &body].concat();
    let entry = [&ENTRY[..], &[20, 0], &head, &[0; 14], name.as_bytes()].concat();
    let counts = [&[0, 0, 0, 0, 1, 0, 1, 0][..], &(entry.len() as u32).to_le_bytes(), &(local.len() as u32).to_le_bytes(), &[0, 0]].concat();
    [&local[..], &entry, &END, &counts].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_and_deflated_files_come_out_whole() {
        let data: Vec<u8> = (0..5000u32).map(|n| (n % 7) as u8).collect();
        for deflate in [false, true] {
            let zip = pack("Lintel.exe", &data, deflate);
            assert_eq!(extract(&zip, "Lintel.exe", 5000).as_deref(), Some(&data[..]));
            assert_eq!(extract(&zip, "lintel.exe", 5000), None);
            assert_eq!(extract(&zip, "Lintel.exe", 4999), None);
        }
    }

    #[test]
    fn a_broken_zip_is_refused_and_never_panics() {
        let zip = pack("Lintel.exe", b"some bytes of a program", true);
        for cut in 0..zip.len() {
            assert_eq!(extract(&zip[..cut], "Lintel.exe", 23), None, "cut at {cut}");
        }
        for at in 0..zip.len() {
            let mut bad = zip.clone();
            bad[at] = 0xff;
            let _ = extract(&bad, "Lintel.exe", 23);
        }
    }
}
