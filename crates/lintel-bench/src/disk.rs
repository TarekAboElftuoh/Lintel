//! What the disk alone allows, in the engine's own pattern: 64 KiB writes,
//! then each 1 MiB leaf read back.

use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Instant;

use crate::{Outcome, lanes, sys};

const RUNS: usize = 3;
const UNIT: usize = 64 << 10;

pub fn run(dir: &Path) -> Outcome {
    let source = lanes::source(dir)?;
    let mut leaf = vec![0u8; 1 << 20];
    let mbps = |start: Instant| lanes::SIZE as f64 / start.elapsed().as_secs_f64() / 1e6;
    let (mut reads, mut writes) = (Vec::new(), Vec::new());
    for _ in 0..RUNS {
        let (mut file, start) = (std::fs::File::open(&source)?, Instant::now());
        while file.read(&mut leaf)? > 0 {}
        reads.push(mbps(start));

        let path = dir.join("disk.bin");
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)?;
        let start = Instant::now();
        for at in (0..lanes::SIZE).step_by(leaf.len()) {
            file.seek(SeekFrom::Start(at))?;
            for unit in leaf.chunks(UNIT) {
                file.write_all(unit)?;
            }
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut leaf)?;
        }
        writes.push(mbps(start));
        drop(file);
        std::fs::remove_file(path)?;
    }
    println!("read, cached         {} MB/s", sys::spread(reads));
    println!("write + read back    {} MB/s", sys::spread(writes));
    Ok(())
}
