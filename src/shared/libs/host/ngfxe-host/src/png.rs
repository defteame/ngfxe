// SPDX-License-Identifier: MPL-2.0

//! The PNG writer: an RGB888 picture as a PNG that opens in anything, with no compression library. Its bytes are
//! pinned exactly: one `IHDR` (8-bit truecolour, not interlaced), one `IDAT` whose zlib stream is `78 01` then STORED
//! deflate blocks of at most 65,535 bytes (every decoder must accept them) and the Adler-32 of the raw rows, one
//! `IEND`; every row filter 0; each pixel repeated `scale × scale` (nearest neighbour, which makes a 128-pixel screen
//! readable). The CRC-32 is ISO 3309's and the Adler-32 RFC 1950's (`ngfxe_digest::crc32` and `::sum::adler32`).
//!
//! What `--screenshot`, `--shot-every` and `--scenario-shots` write.

/// The largest pixel scale the encoder takes.
pub const MAX_SCALE: u32 = 16;

fn put32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_be_bytes());
}

/// One chunk: its length, its type, its data, the CRC over type and data.
fn chunk(o: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    put32(o, data.len() as u32);
    let at = o.len();
    o.extend_from_slice(ty);
    o.extend_from_slice(data);
    let crc = ngfxe_digest::crc32(&o[at..]);
    put32(o, crc);
}

/// `w × h` pixels of packed RGB888 (row-major, 3 bytes a pixel) as the PNG; `None` for what the
/// encoder refuses: an empty picture, a scale of 0 or past [`MAX_SCALE`], or `rgb` shorter than the picture.
#[must_use]
pub fn encode_rgb(rgb: &[u8], w: u32, h: u32, scale: u32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || scale == 0 || scale > MAX_SCALE {
        return None;
    }
    if rgb.len() < (w as usize).checked_mul(h as usize)?.checked_mul(3)? {
        return None;
    }
    let big_w = w.checked_mul(scale)?;
    let big_h = h.checked_mul(scale)?;
    let row = (big_w as usize).checked_mul(3)?.checked_add(1)?; // the filter byte, then the pixels
    let raw_len = row.checked_mul(big_h as usize)?;
    let mut raw = Vec::with_capacity(raw_len);
    for y in 0..big_h {
        let src = &rgb[(y / scale) as usize * w as usize * 3..];
        raw.push(0); // filter: None
        for x in 0..big_w {
            let p = (x / scale) as usize * 3;
            raw.extend_from_slice(&src[p..p + 3]);
        }
    }
    // the zlib stream: a 2-byte header, stored blocks of at most 65,535 bytes each with its 5-byte header, the
    // Adler-32 of the raw data (`ngfxe_digest::sum::adler32`)
    let nblk = raw_len.div_ceil(65_535);
    let mut z = Vec::with_capacity(2 + raw_len + nblk * 5 + 4);
    z.extend_from_slice(&[0x78, 0x01]); // deflate, a 32 K window
    let mut off = 0usize;
    while off < raw_len {
        let n = (raw_len - off).min(65_535);
        z.push(u8::from(off + n == raw_len)); // BFINAL, BTYPE = 00
        z.extend_from_slice(&(n as u16).to_le_bytes());
        z.extend_from_slice(&(!(n as u16)).to_le_bytes());
        z.extend_from_slice(&raw[off..off + n]);
        off += n;
    }
    put32(&mut z, ngfxe_digest::sum::adler32(&raw));
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&big_w.to_be_bytes());
    ihdr[4..8].copy_from_slice(&big_h.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 2; // colour type: truecolour
    let mut out = Vec::with_capacity(8 + 25 + 12 + z.len() + 12);
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_has_the_pinned_layout() {
        let rgb: Vec<u8> = (0..7 * 5 * 3).map(|i| (i * 37 + 5) as u8).collect();
        let png = encode_rgb(&rgb, 7, 5, 1).unwrap();
        // signature, IHDR (25), IDAT (12 + 2 + (5 * 22) + 5 + 4), IEND (12)
        let raw = 5 * (7 * 3 + 1);
        assert_eq!(png.len(), 8 + 25 + 12 + 2 + raw + 5 + 4 + 12);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[16..24], &[0, 0, 0, 7, 0, 0, 0, 5]);
        assert_eq!(&png[24..29], &[8, 2, 0, 0, 0]);
        assert_eq!(
            &png[png.len() - 12..],
            &[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]
        );
        assert_eq!(&png[41..43], &[0x78, 0x01]);
        assert_eq!(png[43], 1, "one final stored block");
        // the stream's Adler-32 over the 110 raw bytes, as zlib computes it
        assert_eq!(&png[41 + 2 + 5 + raw..41 + 2 + 5 + raw + 4], &[0xE1, 0xAD, 0x33, 0x32]);
    }

    #[test]
    fn scale_repeats_pixels_and_large_pictures_split_into_blocks() {
        let rgb = [1u8, 2, 3, 4, 5, 6];
        let png = encode_rgb(&rgb, 2, 1, 3).unwrap();
        // 6 x 3 pixels: each row the filter byte and 1,2,3 x3 then 4,5,6 x3
        let data = &png[41 + 2 + 5..];
        assert_eq!(&data[..19], &[0, 1, 2, 3, 1, 2, 3, 1, 2, 3, 4, 5, 6, 4, 5, 6, 4, 5, 6]);
        // 128 x 128 at scale 3: 442,752 raw bytes in seven stored blocks
        let screen = vec![0x55u8; 128 * 128 * 3];
        let png = encode_rgb(&screen, 128, 128, 3).unwrap();
        let raw: usize = 384 * (384 * 3 + 1);
        assert_eq!(raw.div_ceil(65_535), 7);
        assert_eq!(png.len(), 8 + 25 + 12 + 2 + raw + 7 * 5 + 4 + 12);
        assert_eq!(
            &png[43..48],
            &[0, 0xFF, 0xFF, 0x00, 0x00],
            "a full first block, not final"
        );
    }

    #[test]
    fn what_the_encoder_refuses() {
        assert!(encode_rgb(&[0; 3], 0, 1, 1).is_none());
        assert!(encode_rgb(&[0; 3], 1, 1, 0).is_none());
        assert!(encode_rgb(&[0; 3], 1, 1, 17).is_none());
        assert!(encode_rgb(&[0; 3], 1, 1, 16).is_some());
        assert!(encode_rgb(&[0; 2], 1, 1, 1).is_none(), "short pixels");
    }
}
