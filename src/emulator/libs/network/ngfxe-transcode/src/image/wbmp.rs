// SPDX-License-Identifier: MPL-2.0

//! WBMP type 0 (WAP-237 WAE §6) written: one bit a pixel, 1 white, rows padded to an octet, the width and height as
//! multi-byte integers after the type and the fixed header octet. It is read by `ngfxe-media-image`.

use alloc::vec::Vec;

pub use ngfxe_media_image::wbmp::{decode, size};

use super::Image;

fn put_mbi(o: &mut Vec<u8>, v: u32) {
    let mut n = 1;
    while n < 5 && v >> (7 * n) != 0 {
        n += 1;
    }
    for i in (0..n).rev() {
        o.push(((v >> (7 * i)) & 0x7F) as u8 | if i != 0 { 0x80 } else { 0 });
    }
}

/// A pixel's luminance over white.
pub(super) fn tone(p: [u8; 4]) -> u8 {
    let a = u32::from(p[3]);
    let y = (77 * u32::from(p[0]) + 150 * u32::from(p[1]) + 29 * u32::from(p[2])) >> 8;
    ((y * a + 255 * (255 - a)) / 255) as u8
}

/// An image as WBMP: a pixel white where its (alpha-over-white) luminance is at least half, after Floyd–Steinberg
/// error diffusion \[S\].
#[must_use]
pub fn encode(img: &Image) -> Vec<u8> {
    let (w, h) = (img.w as usize, img.h as usize);
    let mut lum: Vec<i32> = img.px.iter().map(|&p| i32::from(tone(p))).collect();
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
