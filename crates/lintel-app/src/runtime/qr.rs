//! Zero-dependency QR Code Byte-Mode encoder (Versions 1..=10, ECC Level L)
//! rendering directly into `slint::Image` for the Connect and Portal QR plates.

use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

struct Spec {
    version: usize,
    data_cw: usize,
    ec_cw: usize,
    blocks: usize,
    align: &'static [usize],
}

const SPECS: &[Spec] = &[
    Spec { version: 1, data_cw: 19, ec_cw: 7, blocks: 1, align: &[] },
    Spec { version: 2, data_cw: 34, ec_cw: 10, blocks: 1, align: &[6, 18] },
    Spec { version: 3, data_cw: 55, ec_cw: 15, blocks: 1, align: &[6, 22] },
    Spec { version: 4, data_cw: 80, ec_cw: 20, blocks: 1, align: &[6, 26] },
    Spec { version: 5, data_cw: 108, ec_cw: 26, blocks: 1, align: &[6, 30] },
    Spec { version: 6, data_cw: 136, ec_cw: 18, blocks: 2, align: &[6, 34] },
    Spec { version: 7, data_cw: 156, ec_cw: 20, blocks: 2, align: &[6, 22, 38] },
    Spec { version: 8, data_cw: 194, ec_cw: 24, blocks: 2, align: &[6, 24, 42] },
    Spec { version: 9, data_cw: 232, ec_cw: 30, blocks: 2, align: &[6, 26, 46] },
    Spec { version: 10, data_cw: 274, ec_cw: 18, blocks: 4, align: &[6, 28, 50] },
];

/// Encodes arbitrary bytes in QR Byte Mode (ECC Level L). Returns `(size, dark_bits)`.
pub fn encode_matrix(data: &[u8]) -> Option<(usize, Vec<bool>)> {
    let spec = SPECS.iter().find(|s| {
        let hdr = if s.version <= 9 { 12 } else { 20 };
        (hdr + data.len() * 8).div_ceil(8) <= s.data_cw
    })?;
    let codewords = build_codewords(spec, data);
    let size = spec.version * 4 + 17;
    let mut grid = vec![false; size * size];
    let mut fixed = vec![false; size * size];
    place_patterns(spec, size, &mut grid, &mut fixed);
    place_data(size, &codewords, &mut grid, &fixed);
    for y in 0..size {
        for x in 0..size {
            if !fixed[y * size + x] && (x + y) % 2 == 0 {
                grid[y * size + x] = !grid[y * size + x];
            }
        }
    }
    place_format(size, &mut grid);
    if spec.version >= 7 {
        place_version(spec.version, size, &mut grid);
    }
    Some((size, grid))
}

/// Renders raw bytes into a crisp Slint `Image` (dark modules on `Theme.main` plate).
pub fn render_image(data: &[u8]) -> Option<Image> {
    let (size, grid) = encode_matrix(data)?;
    let scale = (448 / size).max(3);
    let px = (size * scale) as u32;
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(px, px);
    // `Theme.canvas` on `Theme.main`, the colour of the plate around it.
    let (dark, light) = (Rgb8Pixel::new(0, 0, 0), Rgb8Pixel::new(0x7F, 0xFF, 0xD4));
    let out = buf.make_mut_slice();
    for y in 0..size {
        for x in 0..size {
            let color = if grid[y * size + x] { dark } else { light };
            for dy in 0..scale {
                let row = (y * scale + dy) * (px as usize);
                for dx in 0..scale {
                    out[row + x * scale + dx] = color;
                }
            }
        }
    }
    Some(Image::from_rgb8(buf))
}

fn build_codewords(spec: &Spec, data: &[u8]) -> Vec<u8> {
    let mut bits = Vec::with_capacity(spec.data_cw * 8);
    push_bits(&mut bits, 0b0100, 4);
    push_bits(&mut bits, data.len() as u32, if spec.version <= 9 { 8 } else { 16 });
    for &b in data {
        push_bits(&mut bits, u32::from(b), 8);
    }
    let term = (spec.data_cw * 8 - bits.len()).min(4);
    push_bits(&mut bits, 0, term);
    while bits.len() % 8 != 0 { bits.push(false); }
    let mut cw: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0u8, |acc, &b| (acc << 1) | u8::from(b))).collect();
    let pad = [0xECu8, 0x11u8];
    let mut pi = 0;
    while cw.len() < spec.data_cw { cw.push(pad[pi % 2]); pi += 1; }
    let short_blocks = spec.blocks - (spec.data_cw % spec.blocks);
    let short_len = spec.data_cw / spec.blocks;
    let (mut data_blks, mut ec_blks, mut off) = (Vec::new(), Vec::new(), 0);
    for b in 0..spec.blocks {
        let len = short_len + usize::from(b >= short_blocks);
        data_blks.push(&cw[off..off + len]);
        ec_blks.push(rs_remainder(&cw[off..off + len], spec.ec_cw));
        off += len;
    }
    let mut out = Vec::with_capacity(spec.data_cw + spec.ec_cw * spec.blocks);
    for i in 0..=short_len {
        for blk in &data_blks {
            if i < blk.len() { out.push(blk[i]); }
        }
    }
    for i in 0..spec.ec_cw {
        for ec in &ec_blks { out.push(ec[i]); }
    }
    out
}

fn push_bits(bits: &mut Vec<bool>, val: u32, len: usize) {
    for i in (0..len).rev() {
        bits.push(((val >> i) & 1) != 0);
    }
}

fn gf_mul(mut x: u8, mut y: u8) -> u8 {
    let mut z = 0u8;
    for _ in 0..8 {
        if (y & 1) != 0 { z ^= x; }
        let hi = (x & 0x80) != 0;
        x <<= 1;
        if hi { x ^= 0x1D; }
        y >>= 1;
    }
    z
}

fn rs_remainder(data: &[u8], degree: usize) -> Vec<u8> {
    let mut poly = vec![0u8; degree];
    poly[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            poly[j] = gf_mul(poly[j], root);
            if j + 1 < degree { poly[j] ^= poly[j + 1]; }
        }
        root = gf_mul(root, 0x02);
    }
    let mut rem = vec![0u8; degree];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        rem[degree - 1] = 0;
        for j in 0..degree { rem[j] ^= gf_mul(poly[j], factor); }
    }
    rem
}

fn set(grid: &mut [bool], fixed: &mut [bool], size: usize, x: usize, y: usize, dark: bool) {
    grid[y * size + x] = dark;
    fixed[y * size + x] = true;
}

fn place_patterns(spec: &Spec, size: usize, grid: &mut [bool], fixed: &mut [bool]) {
    for i in 0..size {
        set(grid, fixed, size, 6, i, i % 2 == 0);
        set(grid, fixed, size, i, 6, i % 2 == 0);
    }
    for (fx, fy) in [(0, 0), (size - 7, 0), (0, size - 7)] {
        for dy in -1isize..=7 {
            for dx in -1isize..=7 {
                let (x, y) = (fx as isize + dx, fy as isize + dy);
                if x >= 0 && y >= 0 && (x as usize) < size && (y as usize) < size {
                    let dist = (dx - 3).abs().max((dy - 3).abs());
                    set(grid, fixed, size, x as usize, y as usize, dist != 2 && dist != 4);
                }
            }
        }
    }
    for &ay in spec.align {
        for &ax in spec.align {
            if fixed[ay * size + ax] { continue; }
            for dy in -2isize..=2 {
                for dx in -2isize..=2 {
                    let dark = dx.abs().max(dy.abs()) != 1;
                    set(grid, fixed, size, (ax as isize + dx) as usize, (ay as isize + dy) as usize, dark);
                }
            }
        }
    }
    for i in 0..9 { fixed[8 * size + i] = true; fixed[i * size + 8] = true; }
    for i in 0..8 { fixed[8 * size + (size - 1 - i)] = true; fixed[(size - 1 - i) * size + 8] = true; }
    set(grid, fixed, size, 8, size - 8, true);
    if spec.version >= 7 {
        for i in 0..6 {
            for j in 0..3 {
                fixed[i * size + (size - 11 + j)] = true;
                fixed[(size - 11 + j) * size + i] = true;
            }
        }
    }
}

fn place_data(size: usize, cw: &[u8], grid: &mut [bool], fixed: &[bool]) {
    let (mut bit_idx, total, mut right, mut up) = (0usize, cw.len() * 8, (size - 1) as isize, true);
    while right >= 1 {
        if right == 6 { right -= 1; }
        for vert in 0..size {
            let y = if up { size - 1 - vert } else { vert };
            for dx in 0..2 {
                let x = (right - dx) as usize;
                if !fixed[y * size + x] {
                    grid[y * size + x] = bit_idx < total && ((cw[bit_idx / 8] >> (7 - bit_idx % 8)) & 1) != 0;
                    bit_idx += 1;
                }
            }
        }
        up = !up;
        right -= 2;
    }
}

fn place_format(size: usize, grid: &mut [bool]) {
    const FMT: u16 = 0x77C4; // ECC L (01), Mask 0 (000)
    for i in 0..=5 { grid[i * size + 8] = ((FMT >> i) & 1) != 0; }
    grid[7 * size + 8] = ((FMT >> 6) & 1) != 0;
    grid[8 * size + 8] = ((FMT >> 7) & 1) != 0;
    grid[8 * size + 7] = ((FMT >> 8) & 1) != 0;
    for i in 9..15 { grid[8 * size + (14 - i)] = ((FMT >> i) & 1) != 0; }
    for i in 0..8 { grid[8 * size + (size - 1 - i)] = ((FMT >> i) & 1) != 0; }
    for i in 8..15 { grid[(size - 15 + i) * size + 8] = ((FMT >> i) & 1) != 0; }
    grid[(size - 8) * size + 8] = true;
}

fn place_version(version: usize, size: usize, grid: &mut [bool]) {
    let mut rem = version as u32;
    for _ in 0..12 { rem = (rem << 1) ^ ((rem >> 11) * 0x1F25); }
    let bits = ((version as u32) << 12) | rem;
    for i in 0..18 {
        let dark = ((bits >> i) & 1) != 0;
        let (a, b) = (size - 11 + i % 3, i / 3);
        grid[b * size + a] = dark;
        grid[a * size + b] = dark;
    }
}
