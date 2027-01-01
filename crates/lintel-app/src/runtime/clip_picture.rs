//! PNG <-> Windows DIB conversion for bidirectional clipboard image sync.

use std::io::Cursor;

use lintel_core::clip::MAX_PICTURE;
use png::{BitDepth, ColorType, Decoder, Encoder, Limits, Transformations};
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

/// The byte that a colour mask covers, if it covers exactly one.
fn channel(mask: u32) -> Option<usize> {
    (0..4).find(|i| mask == 0xff << (8 * i))
}

/// Converts a Windows `CF_DIB` (`BITMAPINFOHEADER` + 24/32-bit `BI_RGB`/`BI_BITFIELDS`)
/// into a bounded RGBA PNG suitable for `lintel_core::clip::PNG`.
pub(crate) fn from_dib(dib: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    if dib.len() < HEADER { return None; }
    let hdr_size = u32::from_le_bytes(dib[0..4].try_into().ok()?) as usize;
    if hdr_size < HEADER || hdr_size > dib.len() { return None; }
    let width_i = i32::from_le_bytes(dib[4..8].try_into().ok()?);
    let height_i = i32::from_le_bytes(dib[8..12].try_into().ok()?);
    let planes = u16::from_le_bytes(dib[12..14].try_into().ok()?);
    let bpp = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let comp = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    let clr_used = u32::from_le_bytes(dib[32..36].try_into().ok()?) as usize;
    if planes != 1 || width_i <= 0 || height_i == 0 || !matches!(bpp, 24 | 32) { return None; }
    // BI_RGB = 0, BI_BITFIELDS = 3 (12-byte mask block follows 40-byte header).
    let masks_len = match comp {
        0 => 0,
        3 if bpp == 32 && hdr_size == HEADER => 12,
        3 if bpp == 32 => 0,
        _ => return None,
    };
    // Where blue, green and red sit in a pixel. The masks start here in every header.
    let order = if comp == 3 {
        let at = |i: usize| channel(u32::from_le_bytes(dib.get(i..i + 4)?.try_into().ok()?));
        [at(48)?, at(44)?, at(40)?]
    } else {
        [0, 1, 2]
    };
    let (width, height) = (width_i as u32, height_i.unsigned_abs());
    let pixels = u64::from(width).checked_mul(u64::from(height))?;
    if pixels == 0 || pixels > MAX_PIXELS { return None; }
    let data_offset = hdr_size.checked_add(masks_len)?.checked_add(clr_used.checked_mul(4)?)?;
    let row_bytes = (width as usize).checked_mul(bpp as usize / 8)?;
    let stride = (row_bytes + 3) & !3;
    let total_src = stride.checked_mul(height as usize)?;
    let src = dib.get(data_offset..data_offset.checked_add(total_src)?)?;
    let mut rgba = Zeroizing::new(Vec::with_capacity((pixels as usize).checked_mul(4)?));
    let top_down = height_i < 0;
    for y in 0..height as usize {
        let src_y = if top_down { y } else { height as usize - 1 - y };
        let row = &src[src_y * stride..src_y * stride + row_bytes];
        for px in row.chunks_exact(bpp as usize / 8) {
            rgba.extend_from_slice(&[px[order[2]], px[order[1]], px[order[0]], 255]);
        }
    }
    let mut out = Zeroizing::new(Vec::new());
    let mut enc = Encoder::new(&mut *out, width, height);
    enc.set_color(ColorType::Rgba);
    enc.set_depth(BitDepth::Eight);
    enc.write_header().ok()?.write_image_data(&rgba).ok()?;
    (out.len() <= MAX_PICTURE).then_some(out)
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
    fn from_dib_roundtrips_32bit_and_rejects_bad_headers() {
        let orig = png(2, 2, ColorType::Rgb, &[10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120]);
        let dib = to_dib(&orig).unwrap();
        let encoded = from_dib(&dib).unwrap();
        let dib2 = to_dib(&encoded).unwrap();
        assert_eq!(&dib[..], &dib2[..]);
        assert!(from_dib(&[0u8; 20]).is_none());
    }

    #[test]
    fn colour_masks_decide_where_each_colour_is() {
        let bitmap = |header: usize, masks: [u32; 3], pixel: [u8; 4]| {
            let mut dib = vec![0u8; header.max(HEADER + 12)];
            dib[..4].copy_from_slice(&(header as u32).to_le_bytes());
            (dib[4], dib[8], dib[12], dib[14], dib[16]) = (1, 1, 1, 32, 3);
            for (i, mask) in masks.iter().enumerate() { dib[40 + 4 * i..44 + 4 * i].copy_from_slice(&mask.to_le_bytes()); }
            dib.extend_from_slice(&pixel);
            from_dib(&dib).map(|png| to_dib(&png).unwrap()[40..].to_vec())
        };
        let usual = [0xff0000, 0xff00, 0xff];
        for header in [40, 108, 124] {
            assert_eq!(bitmap(header, usual, [3, 2, 1, 0]), Some(vec![3, 2, 1, 255]), "{header}");
            assert_eq!(bitmap(header, [0xff, 0xff00, 0xff0000], [1, 2, 3, 0]), Some(vec![3, 2, 1, 255]), "{header}");
        }
        assert_eq!(bitmap(40, [0x7c00, 0x3e0, 0x1f], [1, 2, 3, 0]), None);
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
