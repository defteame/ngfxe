// SPDX-License-Identifier: MPL-2.0

//! The picture of a picture message (Smart Messaging's bitmap): a zero, the width, the height, one bit a pixel, then the rows
//! from the top, each padded to an octet, 1 black \[C:fw: the four a Series 60 phone comes with, 72 × 28\].

use crate::{Error, Image};

/// A picture decoded (black and white, opaque).
///
/// # Errors
///
/// Not such a picture, cut short, or no pixels or more than `max_px`.
pub fn decode(b: &[u8], max_px: u32) -> Result<Image, Error> {
    let [0, w, h, 1, rows @ ..] = b else {
        return Err(Error::Bad("not a picture message's picture"));
    };
    let (w, h) = (u32::from(*w), u32::from(*h));
    if w == 0 || h == 0 || w * h > max_px {
        return Err(Error::TooLarge);
    }
    let stride = w.div_ceil(8) as usize;
    if rows.len() / stride < h as usize {
        return Err(Error::Truncated);
    }
    let mut img = Image::new(w, h);
    for (row, out) in rows.chunks_exact(stride).zip(img.px.chunks_exact_mut(w as usize)) {
        let black = row.iter().flat_map(|&o| (0..8).map(move |k| o & (0x80 >> k) != 0));
        for (p, black) in out.iter_mut().zip(black) {
            let v = if black { 0 } else { 255 };
            *p = [v, v, v, 255];
        }
    }
    Ok(img)
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::decode;
    use crate::Error;

    #[test]
    fn a_row_is_padded_to_an_octet_and_a_one_is_black() {
        let img = decode(&[0, 9, 2, 1, 0b1010_0000, 0x80, 0x00, 0x00], 1 << 20).unwrap();
        assert_eq!((img.w, img.h), (9, 2));
        let black: Vec<usize> = (0..18).filter(|&i| img.px[i] == [0, 0, 0, 255]).collect();
        assert_eq!(black, [0, 2, 8], "the ninth pixel is the next octet's first bit");
        assert_eq!(img.px.iter().filter(|p| **p == [255; 4]).count(), 15);
    }

    #[test]
    fn what_is_no_such_picture_or_not_whole_is_refused() {
        for b in [&[0, 8, 1][..], &[1, 8, 1, 1, 0], &[0, 8, 1, 2, 0]] {
            assert_eq!(decode(b, 100), Err(Error::Bad("not a picture message's picture")));
        }
        assert_eq!(decode(&[0, 9, 2, 1, 0, 0, 0], 100), Err(Error::Truncated));
        assert_eq!(decode(&[0, 0, 2, 1], 100), Err(Error::TooLarge));
        assert_eq!(decode(&[0, 100, 2, 1], 100), Err(Error::TooLarge));
    }
}
