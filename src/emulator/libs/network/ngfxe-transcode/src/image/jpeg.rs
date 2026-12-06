// SPDX-License-Identifier: MPL-2.0

//! JPEG (ITU-T T.81). Decoded by `zune-jpeg` (baseline and progressive) without its SIMD features, so the same integer
//! code runs natively and in wasm and the same octets give the same pixels. Encoded here as baseline JFIF: YCbCr
//! 4:2:0, T.81 Annex K's example quantisation and Huffman tables, the quantisation scaled by quality (the IJG
//! convention: 5000/q below 50, 200 − 2q above), and an integer 8 × 8 DCT with 12-bit cosines. The tables, quality
//! scale, Huffman codes, bit writer and block entropy coding are `ngfxe-jpeg`'s; the DCT, colour conversion and
//! segments are here.

use alloc::vec;
use alloc::vec::Vec;

use ngfxe_jpeg::{
    AC_CHROMA, AC_LUMA, BitWriter, CHROMA_QUANT, Codes, DC_CHROMA, DC_LUMA, LUMA_QUANT, Quality, ZIGZAG, put_block,
};

use super::{Error, Image};

/// The image's size, from its frame header (SOF0…SOF15 but DHT, JPG, DAC).
#[must_use]
pub fn size(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 4 || b[0] != 0xFF || b[1] != 0xD8 {
        return None;
    }
    let mut k = 2usize;
    while k + 4 <= b.len() {
        if b[k] != 0xFF {
            return None;
        }
        let m = b[k + 1];
        if m == 0xFF {
            k += 1;
            continue;
        }
        if m == 0xD8 || (0xD0..=0xD7).contains(&m) || m == 0x01 {
            k += 2;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([b[k + 2], b[k + 3]]));
        if (0xC0..=0xCF).contains(&m) && m != 0xC4 && m != 0xC8 && m != 0xCC {
            let s = b.get(k + 4..k + 9)?;
            return Some((
                u32::from(u16::from_be_bytes([s[3], s[4]])),
                u32::from(u16::from_be_bytes([s[1], s[2]])),
            ));
        }
        if m == 0xDA || m == 0xD9 {
            return None;
        }
        k += 2 + len;
    }
    None
}

/// A JPEG decoded (RGB, opaque).
///
/// # Errors
///
/// The decoder's refusal, or no pixels or more than `max_px`.
#[allow(
    clippy::large_stack_frames,
    reason = "zune-jpeg's decoder is a 29 KB value, made once a picture (the machine's stacks are MiBs)"
)]
pub fn decode(b: &[u8], max_px: u32) -> Result<Image, Error> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;

    let (w, h) = size(b).ok_or(Error::Bad("not a JPEG"))?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > u64::from(max_px) {
        return Err(Error::TooLarge);
    }
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(1 << 14)
        .set_max_height(1 << 14);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(b), options);
    let rgb = d.decode().map_err(|_| Error::Bad("JPEG data"))?;
    let info = d.info().ok_or(Error::Bad("JPEG frame"))?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    if rgb.len() < (w * h * 3) as usize {
        return Err(Error::Truncated);
    }
    let mut img = Image::new(w, h);
    for (p, c) in img.px.iter_mut().zip(rgb.chunks_exact(3)) {
        *p = [c[0], c[1], c[2], 255];
    }
    Ok(img)
}

/// `round(4096 · α(u) · cos((2x + 1)uπ/16))`, α(0) = √(1/8), else √(2/8): the DCT's basis in 12-bit fixed point.
const COS: [[i32; 8]; 8] = [
    [1448, 1448, 1448, 1448, 1448, 1448, 1448, 1448],
    [2009, 1703, 1138, 400, -400, -1138, -1703, -2009],
    [1892, 784, -784, -1892, -1892, -784, 784, 1892],
    [1703, -400, -2009, -1138, 1138, 2009, 400, -1703],
    [1448, -1448, -1448, 1448, 1448, -1448, -1448, 1448],
    [1138, -2009, 400, 1703, -1703, -400, 2009, -1138],
    [784, -1892, 1892, -784, -784, 1892, -1892, 784],
    [400, -1138, 1703, -2009, 2009, -1703, 1138, -400],
];

/// One 8 × 8 block (level-shifted samples, row order): transformed, quantised by `q`, coded after `dc` (updated).
fn block(bits: &mut BitWriter<Vec<u8>>, s: &[i32; 64], q: &[u8; 64], dc: &mut i32, dct: &Codes, act: &Codes) {
    // rows then columns, 64-bit sums, the product's 2^24 scale taken off with rounding
    let mut tmp = [0i64; 64];
    for y in 0..8 {
        for u in 0..8 {
            let mut a = 0i64;
            for x in 0..8 {
                a += i64::from(COS[u][x]) * i64::from(s[y * 8 + x]);
            }
            tmp[y * 8 + u] = a;
        }
    }
    let mut coef = [0i32; 64];
    for v in 0..8 {
        for u in 0..8 {
            let mut a = 0i64;
            for y in 0..8 {
                a += i64::from(COS[v][y]) * tmp[y * 8 + u];
            }
            let f = (a + (1 << 23)) >> 24;
            let qq = i64::from(q[v * 8 + u]);
            let r = if f >= 0 {
                (f + qq / 2) / qq
            } else {
                -((-f + qq / 2) / qq)
            };
            coef[v * 8 + u] = r as i32;
        }
    }
    let zz: [i32; 64] = core::array::from_fn(|k| coef[usize::from(ZIGZAG[k])]);
    put_block(bits, &zz, dc, dct, act);
}

fn segment(o: &mut Vec<u8>, marker: u8, data: &[u8]) {
    o.extend_from_slice(&[0xFF, marker]);
    o.extend_from_slice(&((data.len() + 2) as u16).to_be_bytes());
    o.extend_from_slice(data);
}

/// An image as a baseline JFIF JPEG at `quality` (1…100, a value outside taken to the nearer end); transparent pixels
/// become white.
#[must_use]
pub fn encode(img: &Image, quality: u8) -> Vec<u8> {
    let (w, h) = (img.w as usize, img.h as usize);
    let quality = Quality::clamped(u32::from(quality));
    let (ql, qc) = (quality.scale(&LUMA_QUANT), quality.scale(&CHROMA_QUANT));
    let mut o = Vec::with_capacity(w * h / 4 + 700);
    o.extend_from_slice(&[0xFF, 0xD8]);
    segment(&mut o, 0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    let mut dqt = vec![0u8];
    dqt.extend(ZIGZAG.iter().map(|&z| ql[usize::from(z)]));
    dqt.push(1);
    dqt.extend(ZIGZAG.iter().map(|&z| qc[usize::from(z)]));
    segment(&mut o, 0xDB, &dqt);
    let mut sof = vec![8u8];
    sof.extend_from_slice(&(h as u16).to_be_bytes());
    sof.extend_from_slice(&(w as u16).to_be_bytes());
    sof.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    segment(&mut o, 0xC0, &sof);
    let mut dht = Vec::new();
    for (class_id, t) in [
        (0x00u8, &DC_LUMA),
        (0x10, &AC_LUMA),
        (0x01, &DC_CHROMA),
        (0x11, &AC_CHROMA),
    ] {
        dht.push(class_id);
        dht.extend_from_slice(&t.bits);
        dht.extend_from_slice(t.values);
    }
    segment(&mut o, 0xC4, &dht);
    segment(&mut o, 0xDA, &[3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0]);
    let (dl, al) = (Codes::new(&DC_LUMA), Codes::new(&AC_LUMA));
    let (dc_, ac_) = (Codes::new(&DC_CHROMA), Codes::new(&AC_CHROMA));
    // YCbCr (JFIF, integer ×256), composited over white
    let px = |x: usize, y: usize| -> (i32, i32, i32) {
        let p = img.px[y.min(h - 1) * w + x.min(w - 1)];
        let a = i32::from(p[3]);
        let m = |c: u8| (i32::from(c) * a + 255 * (255 - a) + 127) / 255;
        let (r, g, b) = (m(p[0]), m(p[1]), m(p[2]));
        (
            (77 * r + 150 * g + 29 * b + 128) >> 8,
            ((-43 * r - 85 * g + 128 * b + 128) >> 8) + 128,
            ((128 * r - 107 * g - 21 * b + 128) >> 8) + 128,
        )
    };
    let mut bits = BitWriter::new(o);
    let (mut dy, mut dcb, mut dcr) = (0i32, 0i32, 0i32);
    let mut s = [0i32; 64];
    for my in (0..h).step_by(16) {
        for mx in (0..w).step_by(16) {
            for (by, bx) in [(0, 0), (0, 8), (8, 0), (8, 8)] {
                for y in 0..8 {
                    for x in 0..8 {
                        s[y * 8 + x] = px(mx + bx + x, my + by + y).0 - 128;
                    }
                }
                block(&mut bits, &s, &ql, &mut dy, &dl, &al);
            }
            for (k, dc) in [(1usize, &mut dcb), (2, &mut dcr)] {
                for y in 0..8 {
                    for x in 0..8 {
                        let mut sum = 0;
                        for (ox, oy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let c = px(mx + 2 * x + ox, my + 2 * y + oy);
                            sum += if k == 1 { c.1 } else { c.2 };
                        }
                        s[y * 8 + x] = (sum + 2) / 4 - 128;
                    }
                }
                block(&mut bits, &s, &qc, dc, &dc_, &ac_);
            }
        }
    }
    let mut o = bits.finish();
    o.extend_from_slice(&[0xFF, 0xD9]);
    o
}

#[cfg(test)]
mod tests {
    use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};

    use super::*;

    #[test]
    fn what_is_encoded_decodes_close_to_it() {
        let (w, h) = (45u32, 30u32);
        let mut img = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                img.px[(y * w + x) as usize] = [(x * 5) as u8, (y * 8) as u8, 128, 255];
            }
        }
        let j = encode(&img, 90);
        assert_eq!(size(&j), Some((w, h)));
        let d = decode(&j, 1 << 20).unwrap();
        assert_eq!((d.w, d.h), (w, h));
        let err: u64 = img
            .px
            .iter()
            .zip(&d.px)
            .map(|(a, b)| (0..3).map(|c| u64::from(a[c].abs_diff(b[c]))).sum::<u64>())
            .sum();
        let mean = err / u64::from(w * h * 3);
        assert!(mean <= 3, "mean error {mean}");
        // pins the decoded pixels' FNV-1a: zune-jpeg runs without SIMD, so a wasm build decodes the same (no tier runs
        // these tests in wasm)
        let hsh = d.px.iter().fold(FNV1A64_OFFSET, |h, p| fnv1a64(h, p));
        assert_eq!(hsh, 0x1927_3079_C2FB_6D23, "the decoded pixels moved");
    }

    /// A picture that reaches every encoder path: a gradient in the left third; noise in the middle (long codes,
    /// stuffed `FF` bytes), its lower half fading to white; black with sparse white points on the right (long zero
    /// runs, large DC steps).
    fn busy_picture(w: u32, h: u32) -> Image {
        let mut img = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let n = fnv1a64(FNV1A64_OFFSET, &[x as u8, (x >> 8) as u8, y as u8, (y >> 8) as u8]);
                img.px[(y * w + x) as usize] = if x < w / 3 {
                    [(x * 7) as u8, (y * 5) as u8, ((x + y) * 3) as u8, 255]
                } else if x < 2 * w / 3 {
                    let a = if 2 * y < h { 255 } else { (n >> 24) as u8 };
                    [n as u8, (n >> 8) as u8, (n >> 16) as u8, a]
                } else if (x + 3 * y) % 23 == 0 {
                    [255, 255, 255, 255]
                } else {
                    [0, 0, 0, 255]
                };
            }
        }
        img
    }

    /// Pins the encoder's output (length and FNV-1a) for three sizes (smaller than one MCU, edges cutting an MCU both
    /// ways, QCIF) at qualities outside the range, at its ends and between.
    #[test]
    fn the_encoders_bytes_are_pinned() {
        let mut got = Vec::new();
        for (w, h) in [(17u32, 9u32), (33, 47), (176, 144)] {
            let img = busy_picture(w, h);
            for q in [0u8, 1, 49, 50, 75, 100, 101, 255] {
                let j = encode(&img, q);
                got.push((j.len(), fnv1a64(FNV1A64_OFFSET, &j)));
            }
        }
        assert_eq!(
            got,
            [
                (631, 0x092A_1B44_C904_56ED),
                (631, 0x092A_1B44_C904_56ED),
                (692, 0xA5C6_142F_0CFD_E8CB),
                (693, 0x0B8D_B75D_4799_1212),
                (725, 0x628B_6BE0_A1CC_6433),
                (960, 0xA8FF_C1A6_6329_1E1F),
                (960, 0xA8FF_C1A6_6329_1E1F),
                (960, 0xA8FF_C1A6_6329_1E1F),
                (707, 0xFF97_41D0_CD10_8427),
                (707, 0xFF97_41D0_CD10_8427),
                (1141, 0x9741_A07C_6EE6_1263),
                (1145, 0x95DD_5BE8_D4B9_45BE),
                (1363, 0x3E13_4880_C53A_A505),
                (3173, 0x089F_4C5C_A828_4742),
                (3173, 0x089F_4C5C_A828_4742),
                (3173, 0x089F_4C5C_A828_4742),
                (1645, 0x2AC9_8BA0_83A9_81FD),
                (1645, 0x2AC9_8BA0_83A9_81FD),
                (7939, 0x0784_D4D9_140A_139C),
                (8006, 0xB8A8_377A_0F90_8F56),
                (11_165, 0xFB54_37FF_D76D_0B83),
                (35_468, 0x95DE_3A28_B094_F52B),
                (35_468, 0x95DE_3A28_B094_F52B),
                (35_468, 0x95DE_3A28_B094_F52B),
            ],
            "the encoder's bytes moved"
        );
    }
}
