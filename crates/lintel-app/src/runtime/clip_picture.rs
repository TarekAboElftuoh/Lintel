//! A screenshot from the phone, on its way to this PC's clipboard. Comes in only:
//! pictures that are copied here stay here.

use std::io::Cursor;

use lintel_core::clip::MAX_PICTURE;
use png::{BitDepth, ColorType, Decoder, Limits, Transformations};
use zeroize::Zeroizing;

/// As on the phone: a long scrolled screenshot is about 25 million.
const MAX_PIXELS: u64 = 40_000_000;
/// `BITMAPINFOHEADER`.
const HEADER: usize = 40;

/// The picture as a device-independent bitmap, which every Windows program can
/// paste: a header, then BGRA rows from the bottom up. `None` for anything that
/// is not a whole PNG of a sane size; the size is checked before any is unpacked.
pub(crate) fn to_dib(png: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    if png.len() > MAX_PICTURE { return None; }
    let limits = Limits { bytes: 4 * MAX_PIXELS as usize };
    let mut decoder = Decoder::new_with_limits(Cursor::new(png), limits);
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16 | Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = reader.info().size();
    if u64::from(width) * u64::from(height) > MAX_PIXELS { return None; }
    let mut raw = Zeroizing::new(vec![0; reader.output_buffer_size()?]);
    let frame = reader.next_frame(&mut raw).ok()?;
    let samples = match (frame.color_type, frame.bit_depth) {
        (ColorType::Rgba, BitDepth::Eight) => 4,
        (ColorType::GrayscaleAlpha, BitDepth::Eight) => 2,
        _ => return None,
    };
    let size = width as usize * height as usize * 4;
    let mut dib = Zeroizing::new(Vec::with_capacity(HEADER + size));
    dib.extend_from_slice(&(HEADER as u32).to_le_bytes());
    dib.extend_from_slice(&i32::try_from(width).ok()?.to_le_bytes());
    dib.extend_from_slice(&i32::try_from(height).ok()?.to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes()); // planes
    dib.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&u32::try_from(size).ok()?.to_le_bytes());
    dib.extend_from_slice(&[0; 16]); // resolution and palette: none
    for row in raw.get(..frame.buffer_size())?.chunks_exact(frame.line_size).rev() {
        for pixel in row.chunks_exact(samples) {
            let (r, g, b, a) = if samples == 4 { (pixel[0], pixel[1], pixel[2], pixel[3]) } else { (pixel[0], pixel[0], pixel[0], pixel[1]) };
            dib.extend_from_slice(&[b, g, r, a]);
        }
    }
    (dib.len() == HEADER + size).then_some(dib)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, color: ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(data).unwrap();
        out
    }

    #[test]
    fn rows_turn_over_and_red_and_blue_change_places() {
        let two = png(2, 2, ColorType::Rgb, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        let dib = to_dib(&two).unwrap();
        assert_eq!((dib.len(), dib[0], dib[4], dib[8], dib[14]), (40 + 16, 40, 2, 2, 32));
        assert_eq!(dib[40..], [9, 8, 7, 255, 12, 11, 10, 255, 3, 2, 1, 255, 6, 5, 4, 255]);
        assert_eq!(to_dib(&png(1, 1, ColorType::Grayscale, &[7])).unwrap()[40..], [7, 7, 7, 255]);
    }

    #[test]
    fn what_is_no_sane_picture_is_left_alone() {
        let good = png(3, 3, ColorType::Rgba, &[9; 36]);
        for cut in [0, 7, 20, 40, good.len() - 20] { assert!(to_dib(&good[..cut]).is_none(), "{cut}"); }
        // A few bytes that claim to be 60000 x 60000.
        let mut bomb = good.clone();
        bomb[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        bomb[20..24].copy_from_slice(&60_000u32.to_be_bytes());
        assert!(to_dib(&bomb).is_none());
        assert!(to_dib(b"GIF89a").is_none());
    }
}
