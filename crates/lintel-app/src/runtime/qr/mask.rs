//! The last step of a code: of the eight ways to mix its squares, the one that a
//! camera tells apart best, by the standard's own rules.

fn flips(mask: u16, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (x + y).is_multiple_of(3),
        4 => (x / 3 + y / 2).is_multiple_of(2),
        5 => x * y % 2 + x * y % 3 == 0,
        6 => (x * y % 2 + x * y % 3).is_multiple_of(2),
        _ => ((x + y) % 2 + x * y % 3).is_multiple_of(2),
    }
}

pub(super) fn clearest(size: usize, grid: &[bool], fixed: &[bool]) -> Vec<bool> {
    let masked = |mask| {
        let mut out = grid.to_vec();
        for y in 0..size {
            for x in 0..size {
                if !fixed[y * size + x] { out[y * size + x] ^= flips(mask, x, y); }
            }
        }
        place_format(size, format_bits(mask), &mut out);
        out
    };
    (0..8).map(masked).min_by_key(|g| penalty(size, g)).unwrap_or_else(|| grid.to_vec())
}

/// Level L and the mask, with their error correction.
fn format_bits(mask: u16) -> u16 {
    let data = 0b01 << 3 | mask;
    let mut rem = data;
    for _ in 0..10 { rem = (rem << 1) ^ ((rem >> 9) * 0x537); }
    (data << 10 | rem) ^ 0x5412
}

fn penalty(size: usize, grid: &[bool]) -> usize {
    let at = |x: usize, y: usize| grid[y * size + x];
    let mut sum = 0;
    // Runs of one colour, and what looks like a corner of the code.
    for a in 0..size {
        for line in [(0..size).map(|b| at(b, a)).collect::<Vec<_>>(), (0..size).map(|b| at(a, b)).collect()] {
            let runs = line.chunk_by(|p, q| p == q).map(<[bool]>::len);
            sum += runs.filter(|n| *n >= 5).map(|n| n - 2).sum::<usize>();
            const CORNER: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
            let like = |w: &[bool]| w == CORNER || w.iter().rev().eq(CORNER.iter());
            sum += 40 * line.windows(11).filter(|w| like(w)).count();
        }
    }
    for y in 1..size {
        for x in 1..size {
            let c = at(x, y);
            if c == at(x - 1, y) && c == at(x, y - 1) && c == at(x - 1, y - 1) { sum += 3; }
        }
    }
    let dark = grid.iter().filter(|d| **d).count() * 20;
    sum + dark.abs_diff(size * size * 10) / (size * size) * 10
}

fn place_format(size: usize, bits: u16, grid: &mut [bool]) {
    for i in 0..=5 { grid[i * size + 8] = ((bits >> i) & 1) != 0; }
    grid[7 * size + 8] = ((bits >> 6) & 1) != 0;
    grid[8 * size + 8] = ((bits >> 7) & 1) != 0;
    grid[8 * size + 7] = ((bits >> 8) & 1) != 0;
    for i in 9..15 { grid[8 * size + (14 - i)] = ((bits >> i) & 1) != 0; }
    for i in 0..8 { grid[8 * size + (size - 1 - i)] = ((bits >> i) & 1) != 0; }
    for i in 8..15 { grid[(size - 15 + i) * size + 8] = ((bits >> i) & 1) != 0; }
    grid[(size - 8) * size + 8] = true;
}

#[test]
fn format_bits_match_the_standard() {
    assert_eq!([0, 1, 7].map(format_bits), [0x77C4, 0x72F3, 0x6976]);
}
