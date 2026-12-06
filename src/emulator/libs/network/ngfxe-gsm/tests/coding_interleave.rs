// SPDX-License-Identifier: MPL-2.0

//! 45.003's interleavers as permutations (§3.1.3, §4.1.4), a burst's coded bits with its stealing flags (§3.1.4,
//! §4.1.5), and the halves of the block-diagonal stream.

use ngfxe_gsm::coding::interleave::{
    self, BURST, CODED, DATA, DiagonalRx, DiagonalTx, diagonal, diagonal_rx, position, rectangular, rectangular_rx,
};
use ngfxe_gsm::coding::{Soft, soft};

/// Coded bits that number themselves: bit k's value is k's bit `b`.
fn numbered(b: u32) -> [u8; CODED] {
    core::array::from_fn(|k| ((k >> b) & 1) as u8)
}

#[test]
fn the_rectangular_interleaving_is_a_permutation_onto_four_bursts() {
    let mut hit = [[false; DATA]; 4];
    for k in 0..CODED {
        let (b, j) = (k % 4, position(k));
        assert!(!hit[b][j], "k = {k}");
        hit[b][j] = true;
    }
    assert!(hit.iter().all(|h| h.iter().all(|&x| x)));
    // the interleaver and its inverse follow the rule for every k (nine bit planes name each k)
    for b in 0..9 {
        let c = numbered(b);
        let i = rectangular(&c);
        for k in 0..CODED {
            assert_eq!(i[k % 4][position(k)], c[k]);
        }
        assert_eq!(rectangular_rx(&i.map(|x| soft(&x))), soft(&c));
    }
}

#[test]
fn the_diagonal_interleaving_is_a_permutation_onto_eight_half_bursts() {
    let mut hit = [[false; DATA]; 8];
    for k in 0..CODED {
        let (b, j) = (k % 8, position(k));
        assert_eq!(j % 2, usize::from(b >= 4), "even bits in sub-blocks 0..3, odd in 4..7");
        assert!(!hit[b][j], "k = {k}");
        hit[b][j] = true;
    }
    for (b, h) in hit.iter().enumerate() {
        assert_eq!(h.iter().filter(|&&x| x).count(), 57, "sub-block {b}");
    }
    for b in 0..9 {
        let c = numbered(b);
        let mut i = [[0u8; DATA]; 8];
        diagonal(&c, &mut i);
        assert_eq!(diagonal_rx(&i.map(|x| soft(&x))), soft(&c));
    }
}

#[test]
fn a_burst_carries_its_stealing_flags_between_its_halves() {
    let i: [u8; DATA] = core::array::from_fn(|j| (j % 3 == 0) as u8);
    for (hl, hu) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let e = interleave::to_burst(&i, hl, hu);
        assert_eq!(e[..57], i[..57]);
        assert_eq!((e[57], e[58]), (hl, hu), "e(B,57) = hl(B), e(B,58) = hu(B)");
        assert_eq!(e[59..], i[57..]);
        let (d, l, u) = interleave::from_burst(&soft(&e));
        assert_eq!((d, l, u), (soft(&i), Soft::from_bit(hl), Soft::from_bit(hu)));
    }
    assert_eq!(BURST, 116);
}

/// A burst of the diagonal stream holds 57 bits of block n in its even positions and 57 of block n−1 in its odd
/// ones: with blocks alternately all 1 and all 0, the halves show it, and so do the flags of a stolen block.
#[test]
fn each_burst_of_the_diagonal_stream_holds_two_blocks_halves() {
    let mut tx = DiagonalTx::new();
    let mut rx = DiagonalRx::new();
    for n in 0..8u8 {
        let fill = n % 2;
        let stolen = n == 5;
        let out = tx.push(&[fill; CODED], stolen);
        for e in &out {
            let (d, hl, hu) = interleave::from_burst(&soft(e));
            for (j, s) in d.iter().enumerate() {
                let want = if j % 2 == 0 {
                    fill
                } else if n == 0 {
                    0
                } else {
                    1 - fill
                };
                assert_eq!(s.hard(), Some(want), "block {n}, j {j}");
            }
            assert_eq!(hu.hard(), Some(u8::from(stolen)), "hu flags the block of the even bits");
            assert_eq!(
                hl.hard(),
                Some(u8::from(n == 6)),
                "hl flags the block of the odd bits: n − 1"
            );
        }
        let (block, flags) = rx.push(&out.map(|e| soft(&e)));
        if n > 0 {
            assert!(
                block.iter().all(|s| s.hard() == Some(1 - fill)),
                "block {} whole",
                n - 1
            );
            assert!(flags.iter().all(|f| f.hard() == Some(u8::from(n == 6))));
        }
    }
}

#[test]
fn stolen_is_the_majority_of_the_flags_that_were_received() {
    let f = |bits: [i8; 8]| interleave::stolen(&bits.map(Soft));
    assert!(f([-1; 8]));
    assert!(!f([1; 8]));
    assert!(f([-1, -1, -1, -1, -1, 1, 1, 1]));
    assert!(!f([-1, -1, -1, -1, 1, 1, 1, 1]), "a tie is not stolen");
    assert!(f([-1, 0, 0, 0, 0, 0, 0, 0]), "erasures do not vote");
    assert!(!f([0; 8]));
}
