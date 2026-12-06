// SPDX-License-Identifier: MPL-2.0

//! WBMP type 0 (WAP-237 WAE §6): one bit a pixel, 1 white, rows padded to an octet, the width and height as
//! multi-byte integers after the type and the fixed header octet.

use alloc::vec::Vec;

use super::{Error, Image};

fn mbi(b: &[u8], k: &mut usize) -> Option<u32> {
    let mut v = 0u32;
    for _ in 0..4 {
        let c = *b.get(*k)?;
        *k += 1;
        v = (v << 7) | u32::from(c & 0x7F);
        if c & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

fn put_mbi(o: &mut Vec<u8>, v: u32) {
    let mut n = 1;
    while n < 5 && v >> (7 * n) != 0 {
        n += 1;
    }
    for i in (0..n).rev() {
        o.push(((v >> (7 * i)) & 0x7F) as u8 | if i != 0 { 0x80 } else { 0 });
    }
}

/// The image's size, from its header.
#[must_use]
pub fn size(b: &[u8]) -> Option<(u32, u32)> {
    if b.first() != Some(&0) || b.get(1) != Some(&0) {
        return None;
    }
    let mut k = 2;
    Some((mbi(b, &mut k)?, mbi(b, &mut k)?))
}

/// A WBMP decoded (black and white, opaque).
///
/// # Errors
///
/// Not a type 0 WBMP, cut short, or no pixels or more than `max_px`.
pub fn decode(b: &[u8], max_px: u32) -> Result<Image, Error> {
    let (w, h) = size(b).ok_or(Error::Bad("not a WBMP"))?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > u64::from(max_px) {
        return Err(Error::TooLarge);
    }
    let mut k = 2;
    mbi(b, &mut k);
    mbi(b, &mut k);
    let stride = w.div_ceil(8) as usize;
    let mut img = Image::new(w, h);
    for y in 0..h as usize {
        let row = b.get(k + y * stride..k + (y + 1) * stride).ok_or(Error::Truncated)?;
        for x in 0..w as usize {
            let v = if row[x / 8] & (0x80 >> (x % 8)) != 0 { 255 } else { 0 };
            img.px[y * w as usize + x] = [v, v, v, 255];
        }
    }
    Ok(img)
}

/// An image as WBMP: a pixel white where its (alpha-over-white) luminance is at least half, after Floyd–Steinberg
/// error diffusion \[S\].
#[must_use]
pub fn encode(img: &Image) -> Vec<u8> {
    let (w, h) = (img.w as usize, img.h as usize);
    let mut lum: Vec<i32> = img
        .px
        .iter()
        .map(|p| {
            let a = i32::from(p[3]);
            let y = (77 * i32::from(p[0]) + 150 * i32::from(p[1]) + 29 * i32::from(p[2])) >> 8;
            (y * a + 255 * (255 - a)) / 255
        })
        .collect();
    let mut o = alloc::vec![0u8, 0u8];
    put_mbi(&mut o, img.w);
    put_mbi(&mut o, img.h);
    let stride = w.div_ceil(8);
    for y in 0..h {
        let mut row = alloc::vec![0u8; stride];
        for x in 0..w {
            let v = lum[y * w + x];
            let white = v >= 128;
            if white {
                row[x / 8] |= 0x80 >> (x % 8);
            }
            let e = v - if white { 255 } else { 0 };
            let mut spread = |dx: isize, dy: usize, k: i32| {
                let (nx, ny) = (x as isize + dx, y + dy);
                if nx >= 0 && (nx as usize) < w && ny < h {
                    lum[ny * w + nx as usize] += e * k / 16;
                }
            };
            spread(1, 0, 7);
            spread(-1, 1, 3);
            spread(0, 1, 5);
            spread(1, 1, 1);
        }
        o.extend_from_slice(&row);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wbmp_round_trips() {
        let mut img = Image::new(130, 3);
        for (k, p) in img.px.iter_mut().enumerate() {
            let v = if k % 3 == 0 { 255 } else { 0 };
            *p = [v, v, v, 255];
        }
        let b = encode(&img);
        assert_eq!(&b[..5], &[0, 0, 0x81, 0x02, 0x03], "130 as a multi-byte integer");
        assert_eq!(size(&b), Some((130, 3)));
        assert_eq!(decode(&b, 1 << 20).unwrap().px, img.px);
    }
}
