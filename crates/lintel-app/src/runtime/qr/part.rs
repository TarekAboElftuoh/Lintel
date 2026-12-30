//! What a code holds, as bits.

/// A run of characters that are written the same way.
pub(super) enum Part<'a> {
    Bytes(&'a [u8]),
    /// Capital letters and digits only: two of them in 11 bits instead of 16.
    Plain(&'a [u8]),
}

impl Part<'_> {
    pub(super) fn bits(&self, version: usize) -> usize {
        let long = version > 9;
        match self {
            Self::Bytes(d) => 4 + if long { 16 } else { 8 } + d.len() * 8,
            Self::Plain(d) => 4 + if long { 11 } else { 9 } + d.len() / 2 * 11 + d.len() % 2 * 6,
        }
    }

    pub(super) fn write(&self, version: usize, bits: &mut Vec<bool>) {
        let long = version > 9;
        match self {
            Self::Bytes(data) => {
                push_bits(bits, 0b0100, 4);
                push_bits(bits, data.len() as u32, if long { 16 } else { 8 });
                for &b in *data { push_bits(bits, u32::from(b), 8); }
            }
            Self::Plain(data) => {
                let value = |b: u8| u32::from(if b.is_ascii_digit() { b - b'0' } else { b - b'A' + 10 });
                push_bits(bits, 0b0010, 4);
                push_bits(bits, data.len() as u32, if long { 11 } else { 9 });
                for pair in data.chunks(2) {
                    match pair {
                        [a, b] => push_bits(bits, value(*a) * 45 + value(*b), 11),
                        rest => push_bits(bits, value(rest[0]), 6),
                    }
                }
            }
        }
    }
}

pub(super) fn push_bits(bits: &mut Vec<bool>, val: u32, len: usize) {
    for i in (0..len).rev() {
        bits.push(((val >> i) & 1) != 0);
    }
}
