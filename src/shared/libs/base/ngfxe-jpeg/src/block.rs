// SPDX-License-Identifier: MPL-2.0

//! A block's entropy coding (T.81 F.1.2): the DC difference, the AC coefficients after their runs of zeros, ZRL and
//! EOB.

use crate::{BitWriter, Codes, Sink};

/// Sixteen zeros before a coefficient (AC symbol `0xF0`).
const ZRL: u8 = 0xF0;
/// Only zeros to the block's end (AC symbol `0x00`).
const EOB: u8 = 0x00;

/// Codes one quantised block, `zz` in zig-zag order: its DC as the difference from `*dc_pred` (then `*dc_pred` is the
/// block's DC) under `dc`, each nonzero AC coefficient after its run of zeros under `ac` (ZRL for each 16 of a run),
/// and EOB after trailing zeros.
pub fn put_block<S: Sink>(bits: &mut BitWriter<S>, zz: &[i32; 64], dc_pred: &mut i32, dc: &Codes, ac: &Codes) {
    let Some((&first, rest)) = zz.split_first() else {
        return;
    };
    put_value(bits, dc, 0, first.wrapping_sub(*dc_pred));
    *dc_pred = first;
    let mut run = 0u32;
    for &v in rest {
        if v == 0 {
            run = run.wrapping_add(1);
            continue;
        }
        while run >= 16 {
            bits.put_code(ac, ZRL);
            run = run.wrapping_sub(16);
        }
        put_value(bits, ac, run, v);
        run = 0;
    }
    if run != 0 {
        bits.put_code(ac, EOB);
    }
}

/// The symbol of `v` after `run` zeros (the run in its high four bits, `v`'s category in its low), then `v`'s bits:
/// the value, less one when negative, in as many bits as its category (T.81 F.1.2.1).
fn put_value<S: Sink>(bits: &mut BitWriter<S>, codes: &Codes, run: u32, v: i32) {
    let category = u32::BITS.wrapping_sub(v.unsigned_abs().leading_zeros());
    // every symbol a block of 8-bit samples makes is below 256; its low byte keeps any other inside the table
    let [symbol, ..] = (run.wrapping_shl(4) | category).to_le_bytes();
    bits.put_code(codes, symbol);
    let raw = if v < 0 { v.wrapping_sub(1) } else { v };
    bits.put_bits(raw.cast_unsigned(), category);
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::{AC_LUMA, Bounded, DC_LUMA};

    fn coded(zz: &[i32; 64], pred: i32) -> (Vec<u8>, i32) {
        let (dc, ac) = (Codes::new(&DC_LUMA), Codes::new(&AC_LUMA));
        let mut bits = BitWriter::new(Vec::new());
        let mut p = pred;
        put_block(&mut bits, zz, &mut p, &dc, &ac);
        (bits.finish(), p)
    }

    /// The bits a list of (code, length) pairs make, padded with ones.
    fn expect(parts: &[(u32, u32)]) -> Vec<u8> {
        let mut bits = BitWriter::new(Vec::new());
        for &(v, n) in parts {
            bits.put_bits(v, n);
        }
        bits.finish()
    }

    /// A block of zeros but the coefficients given, by zig-zag index.
    fn block(nonzero: &[(usize, i32)]) -> [i32; 64] {
        core::array::from_fn(|k| nonzero.iter().find(|(at, _)| *at == k).map_or(0, |(_, v)| *v))
    }

    fn code(codes: &Codes, symbol: u8) -> (u32, u32) {
        let (c, n) = codes.get(symbol);
        (u32::from(c), u32::from(n))
    }

    #[test]
    fn an_all_zero_block_is_the_dc_category_0_then_eob() {
        let (dc, ac) = (Codes::new(&DC_LUMA), Codes::new(&AC_LUMA));
        let (got, pred) = coded(&[0; 64], 0);
        assert_eq!(got, expect(&[code(&dc, 0), code(&ac, EOB)]));
        assert_eq!(pred, 0);
    }

    #[test]
    fn the_dc_is_a_difference_and_the_prediction_moves() {
        let dc = Codes::new(&DC_LUMA);
        let ac = Codes::new(&AC_LUMA);
        let zz = block(&[(0, 5)]);
        let (got, pred) = coded(&zz, 8);
        // -3: category 2, its bits 00 (one's complement of 11)
        assert_eq!(got, expect(&[code(&dc, 2), (0b00, 2), code(&ac, EOB)]));
        assert_eq!(pred, 5);
    }

    #[test]
    fn seventeen_zeros_are_zrl_then_a_run_of_one() {
        let (dc, ac) = (Codes::new(&DC_LUMA), Codes::new(&AC_LUMA));
        let (got, _) = coded(&block(&[(18, -1)]), 0);
        // a negative coefficient's bits: -1 - 1 = ...10, its low bit 0
        assert_eq!(
            got,
            expect(&[code(&dc, 0), code(&ac, ZRL), code(&ac, 0x11), (0, 1), code(&ac, EOB)])
        );
    }

    #[test]
    fn a_last_coefficient_ends_the_block_without_eob() {
        let (dc, ac) = (Codes::new(&DC_LUMA), Codes::new(&AC_LUMA));
        let (got, _) = coded(&block(&[(63, 3)]), 0);
        // 62 zeros: three ZRLs, then a run of 14
        assert_eq!(
            got,
            expect(&[
                code(&dc, 0),
                code(&ac, ZRL),
                code(&ac, ZRL),
                code(&ac, ZRL),
                code(&ac, 0xE2),
                (0b11, 2)
            ])
        );
    }

    #[test]
    fn a_vector_and_a_bounded_buffer_get_the_same_bytes() {
        let (dc, ac) = (Codes::new(&DC_LUMA), Codes::new(&AC_LUMA));
        let zz = block(&[(0, 40), (1, -3), (2, 1), (9, 255), (30, -1023), (47, 7)]);
        let (want, _) = coded(&zz, -100);
        let mut buf = [0u8; 256];
        let mut sink = Bounded::new(&mut buf);
        let mut bits = BitWriter::new(&mut sink);
        let mut p = -100;
        put_block(&mut bits, &zz, &mut p, &dc, &ac);
        let _ = bits.finish();
        let n = sink.written().unwrap_or(0);
        assert_eq!(buf.get(..n), Some(want.as_slice()));
    }
}
