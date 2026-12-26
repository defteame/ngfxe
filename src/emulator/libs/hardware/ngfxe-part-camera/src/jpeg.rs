// SPDX-License-Identifier: MPL-2.0 AND IJG

//! A baseline JPEG encoder: the camera accelerator's still-image engine, as the host sees its output.
//!
//! On both camera boards the accelerator, not the phone, compresses a photo. After the first capture block the firmware
//! checks that the stream starts `FF D8` and replaces that SOI with its own SOI and JFIF APP0; after the last it looks
//! for `FF D9` to cut the length (04.08 `0x0139364C`, `0x01394148`) \[C\]. So this is a minimal real JPEG encoder.
//!
//! It writes SOI, DQT (two tables), SOF0 (8-bit, three components, YCbCr), DHT (the four Annex K tables), SOS, the
//! entropy-coded scan and EOI; no APP0 (the phone writes its own). The quantisation tables are Annex K's scaled by the
//! IJG quality rule. For the accelerator these tables, colour at half width and the order of the segments
//! ([`Layout::Half`]) are what photos of a real 5140 hold \[C:hw\]. The layout of the 7610's module is \[U\]
//! ([`Layout::Quarter`], \[S\]). Either decodes with any baseline decoder. The Annex K tables, the quality scale, the
//! Huffman codes, the bit writer and the block's entropy coding are `ngfxe-jpeg`'s; the DCT, the colour conversion, the
//! quality's range and the segments are this file's.
//!
//! Integer arithmetic only (the IJG "islow" forward DCT, JFIF's integer colour conversion), so a picture gives the
//! same bytes on every host. The DCT's products are 32-bit and wrapping; for 8-bit samples they never leave 32 bits
//! (IJG `jfdctint.c`). Nothing is allocated: the tables live on the stack and the stream goes to the caller's buffer.
//!
//! **The forward DCT is the Independent JPEG Group's** (`fdct_islow`): a Rust port of libjpeg 6b's `jfdctint.c`
//! (`jpeg_fdct_islow`, Loeffler, Ligtenberg and Moschytz's algorithm in scaled fixed point — its constants, its two
//! passes and its steps), changed only to Rust's wrapping arithmetic over one block of 64 words and a descale that
//! never shifts a negative value. The rest of this file is ngfxe's own. IJG's terms, which this file keeps:
//!
//! ```text
//! This software is based in part on the work of the Independent JPEG Group.
//!
//! jfdctint.c: Copyright (C) 1991-1996, Thomas G. Lane.
//! This file is part of the Independent JPEG Group's software.
//!
//! LEGAL ISSUES (the Independent JPEG Group's README)
//!
//! In plain English:
//!
//! 1. We don't promise that this software works. (But if you find any bugs, please let us know!)
//! 2. You can use this software for whatever you want. You don't have to pay us.
//! 3. You may not pretend that you wrote this software. If you use it in a program, you must acknowledge
//!    somewhere in your documentation that you've used the IJG code.
//!
//! In legalese:
//!
//! The authors make NO WARRANTY or representation, either express or implied, with respect to this
//! software, its quality, accuracy, merchantability, or fitness for a particular purpose. This software is
//! provided "AS IS", and you, its user, assume the entire risk as to its quality and accuracy.
//!
//! This software is copyright (C) 1991-1998, Thomas G. Lane. All Rights Reserved except as specified below.
//!
//! Permission is hereby granted to use, copy, modify, and distribute this software (or portions thereof)
//! for any purpose, without fee, subject to these conditions:
//! (1) If any part of the source code for this software is distributed, then this README file must be
//! included, with this copyright and no-warranty notice unaltered; and any additions, deletions, or changes
//! to the original files must be clearly indicated in accompanying documentation.
//! (2) If only executable code is distributed, then the accompanying documentation must state that "this
//! software is based in part on the work of the Independent JPEG Group".
//! (3) Permission for use of this software is granted only if the user accepts full responsibility for any
//! undesirable consequences; the authors accept NO LIABILITY for damages of any kind.
//!
//! These conditions apply to any software derived from or based on the IJG code, not just to the unmodified
//! library. If you use our work, you ought to acknowledge us.
//!
//! Permission is NOT granted for the use of any IJG author's name or company name in advertising or
//! publicity relating to this software or products derived from it. This software may be referred to only
//! as "the Independent JPEG Group's software".
//!
//! We specifically permit and encourage the use of this software as the basis of commercial products,
//! provided that all warranty or liability claims are assumed by the product vendor.
//! ```

use ngfxe_jpeg::{
    AC_CHROMA, AC_LUMA, BitWriter, Bounded, CHROMA_QUANT, Codes, DC_CHROMA, DC_LUMA, LUMA_QUANT, Quality, Sink, ZIGZAG,
    put_block,
};

/// The scan's bits, into the caller's buffer.
type Bits<'a> = BitWriter<Bounded<'a>>;

/// How a stream carries its colour and its tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Colour at half the width and the full height (4:2:2); the two quantisation tables in one segment and the four
    /// code tables in another.
    Half,
    /// Colour at half the width and half the height (4:2:0); each table in a segment of its own.
    Quarter,
}

impl Layout {
    /// The rows of 8×8 blocks in an MCU, which is two blocks wide.
    fn rows(self) -> usize {
        match self {
            Self::Half => 1,
            Self::Quarter => 2,
        }
    }

    /// Opens a segment of `marker` before its table `at`, where one starts: `lengths` are its tables' bytes.
    fn open(self, s: &mut Bounded<'_>, marker: u16, lengths: &[u16], at: usize) {
        let length = match self {
            Self::Half if at == 0 => lengths.iter().sum(),
            Self::Half => return,
            Self::Quarter => lengths[at],
        };
        s.put16(marker);
        s.put16(2 + length);
    }
}

/// The code tables' segments (DHT).
fn put_code_tables(s: &mut Bounded<'_>, layout: Layout) {
    let tables = [
        (0x00, &DC_LUMA),
        (0x10, &AC_LUMA),
        (0x01, &DC_CHROMA),
        (0x11, &AC_CHROMA),
    ];
    let lengths = tables.map(|(_, t)| 1 + 16 + t.bits.iter().map(|&b| u16::from(b)).sum::<u16>());
    for (at, (cls_id, t)) in tables.into_iter().enumerate() {
        layout.open(s, 0xFFC4, &lengths, at);
        s.put(cls_id);
        for &b in &t.bits {
            s.put(b);
        }
        for &v in t.values {
            s.put(v);
        }
    }
}

// The forward DCT: IJG jfdctint ("islow"), integer, output scaled by 8.
const CONST_BITS: u32 = 13;
const PASS1_BITS: u32 = 2;
const FIX_0_298631336: i32 = 2446;
const FIX_0_390180644: i32 = 3196;
const FIX_0_541196100: i32 = 4433;
const FIX_0_765366865: i32 = 6270;
const FIX_0_899976223: i32 = 7373;
const FIX_1_175875602: i32 = 9633;
const FIX_1_501321110: i32 = 12299;
const FIX_1_847759065: i32 = 15137;
const FIX_1_961570560: i32 = 16069;
const FIX_2_053119869: i32 = 16819;
const FIX_2_562915447: i32 = 20995;
const FIX_3_072711026: i32 = 25172;

/// `floor((x + 2^(n-1)) / 2^n)`, without shifting a negative value.
fn descale(x: i32, n: u32) -> i32 {
    let v = x.wrapping_add(1 << (n - 1));
    if v >= 0 {
        v >> n
    } else {
        -((v.unsigned_abs().wrapping_add((1u32 << n) - 1) >> n) as i32)
    }
}

/// The IJG integer forward DCT ("islow"): rows, then columns.
fn fdct_islow(d: &mut [i32; 64]) {
    for pass in 0..2 {
        let stride = if pass == 1 { 8 } else { 1 }; // element step inside a line
        let step = if pass == 1 { 1 } else { 8 }; // line to line
        let sh = if pass == 1 {
            CONST_BITS + PASS1_BITS
        } else {
            CONST_BITS - PASS1_BITS
        };
        for line in 0..8 {
            let at = |k: usize| line * step + k * stride;
            let p = |k: usize| d[at(k)];
            let (t0, t7) = (p(0).wrapping_add(p(7)), p(0).wrapping_sub(p(7)));
            let (t1, t6) = (p(1).wrapping_add(p(6)), p(1).wrapping_sub(p(6)));
            let (t2, t5) = (p(2).wrapping_add(p(5)), p(2).wrapping_sub(p(5)));
            let (t3, t4) = (p(3).wrapping_add(p(4)), p(3).wrapping_sub(p(4)));
            let (t10, t13) = (t0.wrapping_add(t3), t0.wrapping_sub(t3));
            let (t11, t12) = (t1.wrapping_add(t2), t1.wrapping_sub(t2));

            if pass == 0 {
                d[at(0)] = t10.wrapping_add(t11).wrapping_mul(1 << PASS1_BITS);
                d[at(4)] = t10.wrapping_sub(t11).wrapping_mul(1 << PASS1_BITS);
            } else {
                d[at(0)] = descale(t10.wrapping_add(t11), PASS1_BITS);
                d[at(4)] = descale(t10.wrapping_sub(t11), PASS1_BITS);
            }
            let z1 = t12.wrapping_add(t13).wrapping_mul(FIX_0_541196100);
            d[at(2)] = descale(z1.wrapping_add(t13.wrapping_mul(FIX_0_765366865)), sh);
            d[at(6)] = descale(z1.wrapping_sub(t12.wrapping_mul(FIX_1_847759065)), sh);

            let z1 = t4.wrapping_add(t7);
            let z2 = t5.wrapping_add(t6);
            let z3 = t4.wrapping_add(t6);
            let z4 = t5.wrapping_add(t7);
            let z5 = z3.wrapping_add(z4).wrapping_mul(FIX_1_175875602);
            let a4 = t4.wrapping_mul(FIX_0_298631336);
            let a5 = t5.wrapping_mul(FIX_2_053119869);
            let a6 = t6.wrapping_mul(FIX_3_072711026);
            let a7 = t7.wrapping_mul(FIX_1_501321110);
            let z1 = z1.wrapping_neg().wrapping_mul(FIX_0_899976223);
            let z2 = z2.wrapping_neg().wrapping_mul(FIX_2_562915447);
            let z3 = z3.wrapping_neg().wrapping_mul(FIX_1_961570560).wrapping_add(z5);
            let z4 = z4.wrapping_neg().wrapping_mul(FIX_0_390180644).wrapping_add(z5);
            d[at(7)] = descale(a4.wrapping_add(z1).wrapping_add(z3), sh);
            d[at(5)] = descale(a5.wrapping_add(z2).wrapping_add(z4), sh);
            d[at(3)] = descale(a6.wrapping_add(z2).wrapping_add(z3), sh);
            d[at(1)] = descale(a7.wrapping_add(z1).wrapping_add(z4), sh);
        }
    }
}

/// The encoder's tables and DC predictors (the sink apart).
struct Enc {
    dc: [Codes; 2],
    ac: [Codes; 2],
    /// The divisor per natural index: the quantiser × 8.
    q8: [[u16; 64]; 2],
    last_dc: [i32; 3],
}

/// One 8×8 block of level-shifted samples (natural order) for component `c` (0 = Y, 1 = Cb, 2 = Cr).
fn encode_block(e: &mut Enc, s: &mut Bits<'_>, d: &mut [i32; 64], c: usize) {
    let t = usize::from(c != 0);
    fdct_islow(d);
    let mut zz = [0i32; 64];
    for (k, z) in zz.iter_mut().enumerate() {
        let n = usize::from(ZIGZAG[k]);
        let q = i32::from(e.q8[t][n]);
        let v = d[n];
        *z = if v < 0 {
            -(v.wrapping_neg().wrapping_add(q >> 1) / q)
        } else {
            v.wrapping_add(q >> 1) / q
        };
    }
    put_block(s, &zz, &mut e.last_dc[c], &e.dc[t], &e.ac[t]);
}

/// JFIF YCbCr, integer (IJG jccolor constants); every sum is non-negative before it is shifted.
fn ycc(px: &[u8]) -> (i32, i32, i32) {
    let (r, g, b) = (i32::from(px[0]), i32::from(px[1]), i32::from(px[2]));
    let y = (19595 * r + 38470 * g + 7471 * b + 32768) >> 16;
    let cb = (-11059 * r - 21709 * g + 32768 * b + (128 << 16) + 32767) >> 16;
    let cr = (32768 * r - 27439 * g - 5329 * b + (128 << 16) + 32767) >> 16;
    (y, cb, cr)
}

/// One MCU of `rows` rows of two blocks at `(mx, my)`: the Y blocks, then Cb and Cr, each sample the mean of the two or
/// four it stands for; past the picture's edge the last row and column repeat.
fn encode_mcu(
    e: &mut Enc,
    s: &mut Bits<'_>,
    rgb: &[u8],
    (wu, hu): (usize, usize),
    (mx, my): (usize, usize),
    rows: usize,
) {
    let mut y = [[0i32; 64]; 4];
    let mut cbs = [[0i32; 16]; 16];
    let mut crs = [[0i32; 16]; 16];
    for yy in 0..8 * rows {
        let sy = if my + yy < hu { my + yy } else { hu - 1 };
        for xx in 0..16 {
            let sx = if mx + xx < wu { mx + xx } else { wu - 1 };
            let at = (sy * wu + sx) * 3;
            let (vy, vcb, vcr) = ycc(&rgb[at..at + 3]);
            y[(yy >> 3) * 2 + (xx >> 3)][(yy & 7) * 8 + (xx & 7)] = vy - 128;
            cbs[yy][xx] = vcb;
            crs[yy][xx] = vcr;
        }
    }
    let mut cb = [0i32; 64];
    let mut cr = [0i32; 64];
    for yy in 0..8 {
        for xx in 0..8 {
            let mean = |c: &[[i32; 16]; 16]| {
                let lines = &c[rows * yy..rows * (yy + 1)];
                let sum: i32 = lines.iter().map(|l| l[2 * xx] + l[2 * xx + 1]).sum();
                (sum + rows as i32) / (2 * rows as i32) - 128
            };
            cb[yy * 8 + xx] = mean(&cbs);
            cr[yy * 8 + xx] = mean(&crs);
        }
    }
    for block in &mut y[..2 * rows] {
        encode_block(e, s, block, 0);
    }
    encode_block(e, s, &mut cb, 1);
    encode_block(e, s, &mut cr, 2);
}

/// The two quantisation tables at `quality` (Annex K.1 and K.2 scaled): the stored values, and the divisors by natural
/// index (the quantiser × 8).
fn quant_tables(quality: Quality) -> ([[u8; 64]; 2], [[u16; 64]; 2]) {
    let q = [quality.scale(&LUMA_QUANT), quality.scale(&CHROMA_QUANT)];
    let mut q8 = [[0u16; 64]; 2];
    for (d8, t) in q8.iter_mut().zip(&q) {
        for (d, &v) in d8.iter_mut().zip(t) {
            *d = u16::from(v) * 8;
        }
    }
    (q, q8)
}

/// The encoder's Huffman codes (Annex K.3), the divisors and zero DC predictors.
fn new_enc(q8: [[u16; 64]; 2]) -> Enc {
    Enc {
        dc: [Codes::new(&DC_LUMA), Codes::new(&DC_CHROMA)],
        ac: [Codes::new(&AC_LUMA), Codes::new(&AC_CHROMA)],
        q8,
        last_dc: [0; 3],
    }
}

/// Encodes `rgb` (`w` × `h`, RGB888 row-major, `w` and `h` 1..=4095) at `quality` (1..=100, IJG scaling of the Annex K
/// tables) and in `layout` into `out` (its capacity `out.len()`). Returns the stream's length, or 0 when it does not
/// fit or an argument is out of range (`rgb` shorter than `w × h × 3` included).
#[must_use]
pub fn encode(rgb: &[u8], w: u32, h: u32, quality: u32, layout: Layout, out: &mut [u8]) -> usize {
    if w == 0 || h == 0 || w > 4095 || h > 4095 {
        return 0;
    }
    // 0 and above 100 are refused
    let Some(quality) = Quality::new(quality) else {
        return 0;
    };
    if rgb.len() < w as usize * h as usize * 3 {
        return 0;
    }
    let (q, q8) = quant_tables(quality);
    let mut e = new_enc(q8);
    let mut s = Bounded::new(out);
    s.put16(0xFFD8); // SOI
    for (t, qt) in q.iter().enumerate() {
        layout.open(&mut s, 0xFFDB, &[1 + 64; 2], t); // DQT
        s.put(t as u8);
        for &z in &ZIGZAG {
            s.put(qt[usize::from(z)]);
        }
    }
    s.put16(0xFFC0); // SOF0
    s.put16(17);
    s.put(8);
    s.put16(h as u16); // 1..=4095
    s.put16(w as u16);
    s.put(3);
    let rows = layout.rows();
    for (id, samp, tq) in [(1, 0x20 | rows as u8, 0), (2, 0x11, 1), (3, 0x11, 1)] {
        s.put(id); // Y 2x1 or 2x2 table 0; Cb, Cr 1x1 table 1
        s.put(samp);
        s.put(tq);
    }
    put_code_tables(&mut s, layout);
    s.put16(0xFFDA); // SOS
    s.put16(12);
    s.put(3);
    for (id, tables) in [(1, 0x00), (2, 0x11), (3, 0x11)] {
        s.put(id);
        s.put(tables);
    }
    s.put(0);
    s.put(63);
    s.put(0);

    let mut bits = BitWriter::new(s);
    let (wu, hu) = (w as usize, h as usize);
    for my in (0..hu).step_by(8 * rows) {
        for mx in (0..wu).step_by(16) {
            encode_mcu(&mut e, &mut bits, rgb, (wu, hu), (mx, my), rows);
        }
    }
    let mut s = bits.finish();
    s.put16(0xFFD9); // EOI
    s.written().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descale_floors_both_signs() {
        assert_eq!(descale(5, 2), 1); // (5 + 2) / 4 = 1.75
        assert_eq!(descale(6, 2), 2);
        assert_eq!(descale(-6, 2), -1); // floor(-4 / 4)
        assert_eq!(descale(-7, 2), -2); // floor(-5 / 4)
    }
}
