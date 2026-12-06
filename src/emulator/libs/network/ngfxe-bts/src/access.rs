// SPDX-License-Identifier: MPL-2.0

//! Access bursts on the uplink (45.002 §5.2.7; 45.003 §4.6.1, §5.3): a burst's synch. sequence and its 8 or 11
//! information bits, taken only when their parity's colour names the cell's BSIC.
//!
//! **Which form.** 44.018 and 44.060 allow the 11-bit form only where the cell announces it (SI 13's
//! ACCESS_BURST_TYPE; this network's says 8-bit) or with the EGPRS synch. sequences TS1 and TS2. This network takes
//! either \[S\]: a burst with TS1 or TS2 is 11-bit; one with TS0 is decoded as 8-bit, and also as 11-bit when the
//! 8-bit decoding is not exact, the form whose colour check passes at the smaller distance winning (8-bit on a tie). A
//! burst with none of the three sequences is not an access burst.

use ngfxe_gsm::burst::{ACCESS_BITS, ACCESS_SYNC, AccessSync};
use ngfxe_gsm::coding::{Failed, Soft, rach};

/// The most errors an access burst's synch. sequence may carry: TS0–TS2 are at least 21 bits apart (a test holds
/// it), so ten errors cannot turn one into another \[D\].
pub const MAX_SYNC_ERRORS: u32 = 10;

/// An access burst's content.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Access {
    /// An 8-bit random access (the RACH's CHANNEL REQUEST, a one-phase PACKET CHANNEL REQUEST): its RA.
    Eight(u8),
    /// An 11-bit access burst (an 11-bit PACKET CHANNEL REQUEST, an EGPRS PACKET CHANNEL REQUEST): its value, the
    /// message's first bit its most significant (`ngfxe_gsm::coding::rach::ext_value`).
    Eleven(u16),
}

/// Why an access burst was not taken.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Refused {
    /// Its synch. sequence is more than [`MAX_SYNC_ERRORS`] bits from the nearest of TS0–TS2.
    NotAccess {
        /// The nearest synch. sequence.
        nearest: AccessSync,
        /// The bits that differ from it.
        errors: u32,
    },
    /// Its colour names another BSIC than the cell's (another cell's burst, or noise).
    Colour {
        /// The BSIC named (by the 8-bit decoding for a TS0 burst).
        bsic: u8,
    },
}

/// A decoded access burst.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Decoded {
    /// Its content.
    pub access: Access,
    /// The synch. sequence it carried.
    pub sync: AccessSync,
    /// The Hamming distance corrected: received coded bits that disagreed with the codeword taken.
    pub distance: u16,
}

/// The synch. sequence in an access burst's bits BN8..BN48 (45.002 Table 5.2.7-3): the nearest of TS0–TS2 and the
/// bits that differ from it.
#[must_use]
fn sync_of(bits: &[u8]) -> (AccessSync, u32) {
    let seq = &bits[8..49];
    let mut best = (AccessSync::Ts0, u32::MAX);
    for (sync, s) in [AccessSync::Ts0, AccessSync::Ts1, AccessSync::Ts2]
        .into_iter()
        .zip(ACCESS_SYNC.iter())
    {
        let d = seq.iter().zip(s).filter(|&(&a, &b)| a & 1 != b).count() as u32;
        if d < best.1 {
            best = (sync, d);
        }
    }
    best
}

/// Decodes an access burst's 88 bits BN0..BN87 for the cell of BSIC `bsic`, choosing the form as the module says.
///
/// # Errors
///
/// [`Refused`]: not an access burst, or coloured for another BSIC.
pub fn decode(bits: &[u8], bsic: u8) -> Result<Decoded, Refused> {
    let bits = &bits[..ACCESS_BITS];
    let (sync, errors) = sync_of(bits);
    if errors > MAX_SYNC_ERRORS {
        return Err(Refused::NotAccess { nearest: sync, errors });
    }
    let mut e = [Soft::ERASED; rach::CODED];
    for (s, &b) in e.iter_mut().zip(&bits[49..85]) {
        *s = Soft::from_bit(b);
    }
    let colour = |check: Result<(), Failed>, own: u8| match check {
        Ok(()) => own,
        Err(Failed::Colour { bsic }) => bsic,
        Err(_) => own,
    };
    let eleven = || {
        let (block, distance, check) = rach::decode_ext(&e, bsic).into_parts();
        (rach::ext_value(&block), distance, check)
    };
    if sync != AccessSync::Ts0 {
        let (value, distance, check) = eleven();
        return match check {
            Ok(()) => Ok(Decoded {
                access: Access::Eleven(value),
                sync,
                distance,
            }),
            Err(_) => Err(Refused::Colour {
                bsic: colour(check, bsic),
            }),
        };
    }
    let (ra, d8, c8) = rach::decode(&e, bsic).into_parts();
    let eight = Decoded {
        access: Access::Eight(ra),
        sync,
        distance: d8,
    };
    if c8.is_ok() && d8 == 0 {
        return Ok(eight);
    }
    let (value, d11, c11) = eleven();
    match (c8.is_ok(), c11.is_ok()) {
        (true, true) if d11 < d8 => Ok(Decoded {
            access: Access::Eleven(value),
            sync,
            distance: d11,
        }),
        (true, _) => Ok(eight),
        (false, true) => Ok(Decoded {
            access: Access::Eleven(value),
            sync,
            distance: d11,
        }),
        (false, false) => Err(Refused::Colour { bsic: colour(c8, bsic) }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_gsm::burst::access;
    use ngfxe_testkit::Rng;

    /// Flips `n` distinct positions of `bits` among `from..to`, drawn from a fixed generator.
    fn flip(bits: &mut [u8; ACCESS_BITS], rng: &mut Rng, from: usize, to: usize, n: usize) {
        let mut done = 0;
        let mut seen = [false; ACCESS_BITS];
        while done < n {
            let i = from + rng.below((to - from) as u64) as usize;
            if !seen[i] {
                seen[i] = true;
                bits[i] ^= 1;
                done += 1;
            }
        }
    }

    #[test]
    fn every_ra_decodes_and_errors_up_to_the_codes_are_corrected() {
        let mut rng = Rng::seeded(0xACCE55);
        for bsic in [0u8, 13, 63] {
            for ra in 0..=255u8 {
                let clean = access(&rach::encode(ra, bsic), AccessSync::Ts0);
                let want = Decoded {
                    access: Access::Eight(ra),
                    sync: AccessSync::Ts0,
                    distance: 0,
                };
                assert_eq!(decode(&clean, bsic), Ok(want), "RA 0x{ra:02X}, BSIC {bsic}");
                // up to three errors in the coded bits (the code's minimum distance is 7) and up to ten in the synch.
                // sequence
                for n in 1..=3 {
                    let mut b = clean;
                    flip(&mut b, &mut rng, 49, 85, n);
                    flip(&mut b, &mut rng, 8, 49, 10);
                    assert_eq!(
                        decode(&b, bsic),
                        Ok(Decoded {
                            distance: n as u16,
                            ..want
                        }),
                        "RA 0x{ra:02X}, BSIC {bsic}, {n} errors"
                    );
                }
            }
        }
    }

    #[test]
    fn eleven_bits_decode_and_the_colour_and_the_sequence_are_checked() {
        let mut rng = Rng::seeded(0xE1E7);
        for sync in [AccessSync::Ts0, AccessSync::Ts1, AccessSync::Ts2] {
            for _ in 0..200 {
                let value = rng.below(2048) as u16;
                let mut b = access(&rach::encode_ext(&rach::ext_block(value), 13), sync);
                // the 11-bit code's minimum distance is 5: two errors are corrected
                flip(&mut b, &mut rng, 49, 85, 2);
                let d = decode(&b, 13).expect("an 11-bit burst in the cell's colour");
                assert_eq!(
                    (d.access, d.sync, d.distance),
                    (Access::Eleven(value), sync, 2),
                    "{sync:?}"
                );
            }
        }
        // coloured for BSIC 21: refused, naming it
        let b = access(&rach::encode(0x05, 21), AccessSync::Ts0);
        assert_eq!(decode(&b, 13), Err(Refused::Colour { bsic: 21 }));
        // eleven errors from TS0 that also move the burst away from TS1 and TS2: every position where the three
        // agree, then where TS0 and TS1 agree against TS2; eleven from TS0, 32 from TS1, and from TS2 its 22 plus
        // the first set less the second (at least 13)
        let (s0, s1, s2) = (&ACCESS_SYNC[0], &ACCESS_SYNC[1], &ACCESS_SYNC[2]);
        let agree = (0..41).filter(|&i| s0[i] == s1[i] && s1[i] == s2[i]);
        let two = (0..41).filter(|&i| s0[i] == s1[i] && s1[i] != s2[i]);
        let flips: alloc::vec::Vec<usize> = agree.chain(two).take(11).collect();
        assert_eq!(flips.len(), 11);
        let mut b = access(&rach::encode(0x05, 13), AccessSync::Ts0);
        for &i in &flips {
            b[8 + i] ^= 1;
        }
        assert_eq!(
            decode(&b, 13),
            Err(Refused::NotAccess {
                nearest: AccessSync::Ts0,
                errors: 11
            })
        );
    }
}
