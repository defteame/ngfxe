// SPDX-License-Identifier: MPL-2.0

//! 45.002's bursts: each field at the bit numbers §5.2 gives it, the sequences' structure, the coded bits in and out,
//! and the SCH's reduced frame number against `tdma`'s frame arithmetic.

use ngfxe_gsm::burst::{self, ACCESS_SYNC, ACCESS_TAIL, AccessSync, BITS, DUMMY_MIXED, Rfn, SB_TRAINING, TSC};
use ngfxe_gsm::coding::{Soft, soft};
use ngfxe_gsm::tdma;

/// Coded bits in an irregular pattern, so a misplaced field shows.
fn marked<const N: usize>(salt: usize) -> [u8; N] {
    core::array::from_fn(|k| (((k * 7 + salt) % 5) % 2) as u8)
}

#[test]
fn a_normal_burst_has_its_fields_where_table_5_2_3_1_puts_them() {
    let e: [u8; 116] = marked(1);
    for tsc in 0..8u8 {
        let b = burst::normal(&e, tsc);
        assert_eq!(b[..3], [0, 0, 0], "tail bits BN0..BN2");
        assert_eq!(b[3..61], e[..58], "e0..e57 at BN3..BN60");
        assert_eq!(b[61..87], TSC[usize::from(tsc)], "the training sequence at BN61..BN86");
        assert_eq!(b[87..145], e[58..], "e58..e115 at BN87..BN144");
        assert_eq!(b[145..], [0, 0, 0], "tail bits BN145..BN147");
        // the stealing flags hl = e57, hu = e58 beside the training sequence (45.002 §5.2.3.1: BN60, BN87)
        assert_eq!((b[60], b[87]), (e[57], e[58]));
        assert_eq!(burst::normal_rx(&soft(&b)), soft(&e));
    }
}

/// Each set-1 training sequence is a 16-bit sequence extended cyclically by five bits on each side [D]: the first
/// five bits repeat bits 16..20, the last five bits 5..9. A transcription error breaks this.
#[test]
fn the_training_sequences_are_cyclic_extensions_of_sixteen_bits() {
    for (n, t) in TSC.iter().enumerate() {
        assert_eq!(t[..5], t[16..21], "TSC {n}");
        assert_eq!(t[21..], t[5..10], "TSC {n}");
    }
    for (a, x) in TSC.iter().enumerate() {
        for y in &TSC[a + 1..] {
            assert_ne!(x, y);
        }
    }
}

#[test]
fn a_synchronization_burst_has_its_fields_where_table_5_2_5_1_puts_them() {
    let e: [u8; 78] = marked(2);
    let b = burst::synchronization(&e);
    assert_eq!(b[..3], [0, 0, 0]);
    assert_eq!(b[3..42], e[..39], "e0..e38 at BN3..BN41");
    assert_eq!(b[42..106], SB_TRAINING, "the extended training sequence at BN42..BN105");
    assert_eq!(b[106..145], e[39..], "e39..e77 at BN106..BN144");
    assert_eq!(b[145..], [0, 0, 0]);
    assert_eq!(burst::synchronization_rx(&soft(&b)), soft(&e));
    assert_eq!(SB_TRAINING.len(), 64);
}

#[test]
fn the_fixed_bursts_are_as_printed() {
    assert_eq!(
        burst::frequency_correction(),
        [0; BITS],
        "all 0: 1625/24 kHz above the carrier"
    );
    let d = burst::dummy();
    assert_eq!(d[..3], [0, 0, 0]);
    assert_eq!(d[3..145], DUMMY_MIXED);
    assert_eq!(d[145..], [0, 0, 0]);
    // the printed mixed bits, counted on either side of the run-on line: 23 + 22 + 26 + 13 and 27 + 27 + 4 = 142
    assert_eq!(DUMMY_MIXED[..5], [1, 1, 1, 1, 1]);
    assert_eq!(DUMMY_MIXED[80..84], [0, 1, 0, 1]);
    assert_eq!(DUMMY_MIXED[84..88], [0, 1, 1, 1]);
    assert_eq!(DUMMY_MIXED[138..], [1, 0, 1, 0]);
}

#[test]
fn an_access_burst_has_its_fields_where_table_5_2_7_1_puts_them() {
    let e: [u8; 36] = marked(3);
    for (i, sync) in [AccessSync::Ts0, AccessSync::Ts1, AccessSync::Ts2]
        .into_iter()
        .enumerate()
    {
        let b = burst::access(&e, sync);
        assert_eq!(b[..8], ACCESS_TAIL, "the extended tail bits BN0..BN7");
        assert_eq!(b[..8], [0, 0, 1, 1, 1, 0, 1, 0]);
        assert_eq!(b[8..49], ACCESS_SYNC[i], "the synch. sequence at BN8..BN48");
        assert_eq!(b[49..85], e, "e0..e35 at BN49..BN84");
        assert_eq!(b[85..], [0, 0, 0], "tail bits BN85..BN87");
        let rx: [Soft; 88] = soft(&b);
        assert_eq!(burst::access_rx(&rx), soft(&e));
    }
    assert_ne!(ACCESS_SYNC[0], ACCESS_SYNC[1]);
    assert_ne!(ACCESS_SYNC[1], ACCESS_SYNC[2]);
}

/// Every SCH frame of the hyperframe: its reduced frame number gives the frame back by 45.010 §4 and agrees with
/// `tdma::fn_from_t`.
#[test]
fn the_reduced_frame_number_gives_every_sch_frame_back() {
    let mut n = 0u32;
    for f in 0..tdma::HYPERFRAME {
        match Rfn::of_frame(f) {
            Some(rfn) => {
                n += 1;
                assert_eq!(rfn.frame(), f);
                assert_eq!(u32::from(rfn.t1), f / 1326);
                assert_eq!((u32::from(rfn.t2), 10 * u32::from(rfn.t3p) + 1), (f % 26, f % 51));
                assert_eq!(
                    tdma::fn_from_t(u32::from(rfn.t1), u32::from(rfn.t2), 10 * u32::from(rfn.t3p) + 1),
                    f
                );
                assert!(rfn.t3p <= 4 && rfn.t1 <= 2047);
            }
            None => assert!(!matches!(f % 51, 1 | 11 | 21 | 31 | 41)),
        }
    }
    assert_eq!(n, tdma::HYPERFRAME / 51 * 5, "five SCH frames a 51-multiframe");
}
