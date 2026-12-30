//! Reed-Solomon error correction over GF(256), as QR codes use it.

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

pub(super) fn rs_remainder(data: &[u8], degree: usize) -> Vec<u8> {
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
