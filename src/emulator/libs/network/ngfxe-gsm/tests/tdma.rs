// SPDX-License-Identifier: MPL-2.0

//! The PDCH's radio blocks in the 52-multiframe (45.002 §6.3.2.2) and the edges of the frame arithmetic; the
//! reference cases are `tdma.rs`'s unit tests.

use ngfxe_gsm::tdma::{self, HYPERFRAME};

/// Twelve radio blocks of four frames a 52-multiframe, none across the PTCCH (12, 38) or the idle frames (25, 51).
#[test]
fn pdch_blocks_of_the_52_multiframe() {
    let mut n = 0u8;
    for f in 52..104u32 {
        if let Some((blk, first)) = tdma::pdch_block_end(f) {
            assert_eq!(blk, n);
            n += 1;
            for k in first..=f {
                let m = k % 52;
                assert!(m != 12 && m != 25 && m != 38 && m != 51);
            }
            assert_eq!(f - first, 3);
        }
    }
    assert_eq!(n, 12);
    assert_eq!(tdma::pdch_block_end(52 * 7 + 50), Some((11, 52 * 7 + 47)));
}

#[test]
fn tdma_wraps_are_kept() {
    // T3 = 0 is not an SCH frame: (0 - 1) / 10 in u32, truncated to a byte
    assert_eq!(tdma::t3p(0), 0x99);
    assert_eq!(tdma::t3p(1), 0);
    assert_eq!(tdma::fn_add(0, -3), HYPERFRAME - 3);
    assert_eq!(tdma::fn_add(5, i64::from(HYPERFRAME) * 3 + 2), 7);
    assert_eq!(tdma::mf51_v_ccch_start(9), 0xFF);
    // SACCH/8 uplink subchannels 1..3 (5..7) run on into the next multiframe, keeping the parity they began in
    assert_eq!(
        tdma::sdcch8_ul_block_start(51 * 2 + 8),
        (tdma::DedKind::Sacch, 1 + 2 + 4)
    );
}
