// SPDX-License-Identifier: MPL-2.0

//! GIF (the GIF89a specification, CompuServe 1990) written: a paletted image as GIF89a with LZW (variable-length codes
//! from the minimum code size + 1 up to 12 bits, a clear code when the table is full). Its first frame is read by
//! `ngfxe-media-image`.

use alloc::vec;
use alloc::vec::Vec;

pub use ngfxe_media_image::gif::{decode, size};

/// LZW's encoder: `idx` at minimum code size `min`, as data sub-blocks with the terminator.
fn lzw_encode(idx: &[u8], min: u8) -> Vec<u8> {
    const HSIZE: usize = 5003; // a prime above 4096 × 1.2 (compress's table)
    let clear = 1u32 << min;
    let eoi = clear + 1;
    let mut keys = vec![u32::MAX; HSIZE];
    let mut vals = vec![0u16; HSIZE];
    let mut out = Vec::with_capacity(idx.len() / 2 + 16);
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut size = u32::from(min) + 1;
    let mut next = eoi + 1;
    let emit = |out: &mut Vec<u8>, acc: &mut u32, bits: &mut u32, code: u32, size: u32| {
        *acc |= code << *bits;
        *bits += size;
        while *bits >= 8 {
            out.push(*acc as u8);
            *acc >>= 8;
            *bits -= 8;
        }
    };
    emit(&mut out, &mut acc, &mut bits, clear, size);
    let Some((&f, rest)) = idx.split_first() else {
        emit(&mut out, &mut acc, &mut bits, eoi, size);
        if bits > 0 {
            out.push(acc as u8);
        }
        return sub_blocks(&out);
    };
    let mut cur = u32::from(f);
    for &c in rest {
        let key = (cur << 8) | u32::from(c);
        let mut h = (key as usize * 2_654_435_761usize) % HSIZE;
        let found = loop {
            if keys[h] == u32::MAX {
                break None;
            }
            if keys[h] == key {
                break Some(u32::from(vals[h]));
            }
            h = (h + 1) % HSIZE;
        };
        if let Some(code) = found {
            cur = code;
            continue;
        }
        emit(&mut out, &mut acc, &mut bits, cur, size);
        if next < 4096 {
            keys[h] = key;
            vals[h] = next as u16;
            next += 1;
            if next > 1 << size && size < 12 {
                size += 1;
            }
        } else {
            emit(&mut out, &mut acc, &mut bits, clear, size);
            keys.iter_mut().for_each(|k| *k = u32::MAX);
            size = u32::from(min) + 1;
            next = eoi + 1;
        }
        cur = u32::from(c);
    }
    emit(&mut out, &mut acc, &mut bits, cur, size);
    if next == 1 << size && size < 12 {
        size += 1;
    }
    emit(&mut out, &mut acc, &mut bits, eoi, size);
    if bits > 0 {
        out.push(acc as u8);
    }
    sub_blocks(&out)
}

fn sub_blocks(d: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(d.len() + d.len() / 255 + 2);
    for c in d.chunks(255) {
        o.push(c.len() as u8);
        o.extend_from_slice(c);
    }
    o.push(0);
    o
}

/// A paletted image as GIF89a: `w` × `h` indices into `palette` (at most 256 colours), `transparent` an index shown
/// as the page behind.
#[must_use]
pub fn encode(w: u16, h: u16, idx: &[u8], palette: &[[u8; 3]], transparent: Option<u8>) -> Vec<u8> {
    let n = palette.len().clamp(2, 256);
    let mut bits = 1u8;
    while (1usize << bits) < n {
        bits += 1;
    }
    let mut o = Vec::with_capacity(idx.len() / 2 + 64);
    o.extend_from_slice(b"GIF89a");
    o.extend_from_slice(&w.to_le_bytes());
    o.extend_from_slice(&h.to_le_bytes());
    o.push(0x80 | ((bits - 1) << 4) | (bits - 1));
    o.push(0);
    o.push(0);
    for k in 0..1usize << bits {
        o.extend_from_slice(&palette.get(k).copied().unwrap_or([0, 0, 0]));
    }
    if let Some(t) = transparent {
        o.extend_from_slice(&[0x21, 0xF9, 4, 0x01, 0, 0, t, 0]);
    }
    o.push(0x2C);
    o.extend_from_slice(&[0, 0, 0, 0]);
    o.extend_from_slice(&w.to_le_bytes());
    o.extend_from_slice(&h.to_le_bytes());
    o.push(0);
    let min = bits.max(2);
    o.push(min);
    o.extend_from_slice(&lzw_encode(idx, min));
    o.push(0x3B);
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_specifications_sample_decodes() {
        // the classic 10 x 10 sample (GIF89a, four colours, the well-known LZW worked example)
        let g: &[u8] = &[
            0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x0A, 0x00, 0x0A, 0x00, 0x91, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x00,
            0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x21, 0xF9, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00,
            0x00, 0x00, 0x0A, 0x00, 0x0A, 0x00, 0x00, 0x02, 0x16, 0x8C, 0x2D, 0x99, 0x87, 0x2A, 0x1C, 0xDC, 0x33, 0xA0,
            0x02, 0x75, 0xEC, 0x95, 0xFA, 0xA8, 0xDE, 0x60, 0x8C, 0x04, 0x91, 0x4C, 0x01, 0x00, 0x3B,
        ];
        let img = decode(g, 1 << 20).unwrap();
        assert_eq!((img.w, img.h), (10, 10));
        // row 0: 1 1 1 1 1 2 2 2 2 2 (red then blue), row 3: 1 1 1 0 0 0 0 2 2 2
        let row = |y: u32| -> Vec<[u8; 4]> { (0..10).map(|x| img.px[(y * 10 + x) as usize]).collect() };
        let (r, b, wh) = ([255, 0, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]);
        assert_eq!(row(0), [r, r, r, r, r, b, b, b, b, b]);
        assert_eq!(row(3), [r, r, r, wh, wh, wh, wh, b, b, b]);
        assert_eq!(row(9), [b, b, b, b, b, r, r, r, r, r]);
    }

    #[test]
    fn what_is_encoded_decodes_the_same() {
        let (w, h) = (37u16, 23u16);
        let pal: Vec<[u8; 3]> = (0..=255u8).map(|i| [i, 255 - i, i / 2]).collect();
        let idx: Vec<u8> = (0..u32::from(w) * u32::from(h))
            .map(|i| ((i * 7 + i / 37) % 251) as u8)
            .collect();
        let g = encode(w, h, &idx, &pal, None);
        let img = decode(&g, 1 << 20).unwrap();
        for (k, &i) in idx.iter().enumerate() {
            let c = pal[usize::from(i)];
            assert_eq!(img.px[k], [c[0], c[1], c[2], 255], "pixel {k}");
        }
        // a large flat image fills the table and clears it
        let big = vec![3u8; 300 * 300];
        let small: Vec<[u8; 3]> = alloc::vec![[0; 3], [1; 3], [2; 3], [9; 3]];
        let g = encode(300, 300, &big, &small, Some(0));
        let img = decode(&g, 1 << 20).unwrap();
        assert!(img.px.iter().all(|&p| p == [9, 9, 9, 255]));
        let noise: Vec<u8> = (0..200u32 * 200)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let g = encode(200, 200, &noise, &pal, None);
        let img = decode(&g, 1 << 20).unwrap();
        assert!(noise.iter().zip(&img.px).all(|(&i, p)| p[0] == pal[usize::from(i)][0]));
    }
}
