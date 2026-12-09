// SPDX-License-Identifier: MPL-2.0

//! WBMP type 0 (WAP-237 WAE §6): one bit a pixel, 1 white, rows padded to an octet, the width and height as
//! multi-byte integers after the type and the fixed header octet.

use crate::{Error, Image};

/// A multi-byte integer at `k`, which moves past it: seven bits an octet, the high bit on all but the last, at most four.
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

/// The image's size and where its pixels start, from its header.
fn header(b: &[u8]) -> Option<(u32, u32, usize)> {
    if !b.starts_with(&[0, 0]) {
        return None;
    }
    let mut k = 2;
    let w = mbi(b, &mut k)?;
    let h = mbi(b, &mut k)?;
    Some((w, h, k))
}

/// The image's size, from its header.
#[must_use]
pub fn size(b: &[u8]) -> Option<(u32, u32)> {
    header(b).map(|(w, h, _)| (w, h))
}

/// A WBMP decoded (black and white, opaque).
///
/// # Errors
///
/// Not a type 0 WBMP, cut short, or no pixels or more than `max_px`.
pub fn decode(b: &[u8], max_px: u32) -> Result<Image, Error> {
    let (w, h, at) = header(b).ok_or(Error::Bad("not a WBMP"))?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > u64::from(max_px) {
        return Err(Error::TooLarge);
    }
    let stride = w.div_ceil(8) as usize;
    let bits = b.get(at..).unwrap_or_default();
    if bits.len() / stride < h as usize {
        return Err(Error::Truncated);
    }
    let mut img = Image::new(w, h);
    for (row, out) in bits.chunks_exact(stride).zip(img.px.chunks_exact_mut(w as usize)) {
        let white = row.iter().flat_map(|&o| (0..8).map(move |k| o & (0x80 >> k) != 0));
        for (p, white) in out.iter_mut().zip(white) {
            let v = if white { 255 } else { 0 };
            *p = [v, v, v, 255];
        }
    }
    Ok(img)
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{decode, size};
    use crate::Error;

    #[test]
    fn a_row_is_padded_to_an_octet_and_a_one_is_white() {
        let b = [0, 0, 9, 2, 0b1010_0000, 0x80, 0x00, 0x00];
        let img = decode(&b, 1 << 20).unwrap();
        assert_eq!((img.w, img.h), (9, 2));
        let white: Vec<bool> = img.px.iter().map(|p| p[0] == 255).collect();
        assert_eq!(white.iter().filter(|&&x| x).count(), 3);
        assert!(
            white[0] && white[2] && white[8],
            "the ninth pixel is the next octet's first bit"
        );
        assert!(img.px.iter().all(|p| p[3] == 255));
    }

    #[test]
    fn a_size_is_a_multi_byte_integer_of_four_octets_at_most() {
        assert_eq!(size(&[0, 0, 0x81, 0x02, 0x03]), Some((130, 3)));
        assert_eq!(size(&[0, 0, 0x81, 0x81, 0x81, 0x81, 1, 1]), None);
    }

    #[test]
    fn what_is_no_wbmp_or_not_whole_is_refused() {
        assert_eq!(decode(&[1, 0, 1, 1, 0], 100), Err(Error::Bad("not a WBMP")));
        assert_eq!(decode(&[0, 0, 9, 2, 0, 0, 0], 100), Err(Error::Truncated));
        assert_eq!(decode(&[0, 0, 0, 2], 100), Err(Error::TooLarge));
        assert_eq!(decode(&[0, 0, 100, 2], 100), Err(Error::TooLarge));
    }
}
