//! Writing a part file in place.

use std::fs::File;
use std::io;

/// Writes all of `data` at `offset`, in one call where the system allows it.
pub(super) fn write_at(file: &File, offset: u64, data: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::write_all_at(file, data, offset)
    }
    #[cfg(windows)]
    {
        let (mut offset, mut data) = (offset, data);
        while !data.is_empty() {
            match std::os::windows::fs::FileExt::seek_write(file, data, offset) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => (offset, data) = (offset + n as u64, &data[n..]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_land_where_they_are_aimed_in_any_order() {
        let path = std::env::temp_dir().join(format!("lintel-write-at-{}", std::process::id()));
        let file = File::create(&path).unwrap();
        write_at(&file, 4, b"tail").unwrap();
        write_at(&file, 0, b"head").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"headtail");
        std::fs::remove_file(path).unwrap();
    }
}
