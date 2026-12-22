// SPDX-License-Identifier: MPL-2.0

//! The reference receiver's cheaper forms (64-bit arithmetic up to the squares, the timing search by the centre tap's
//! weights over samples filtered once, a table of the channel's outputs in the Viterbi) decide every burst field for
//! field as the plain receiver (`support/demod_ref.rs`) does: every kind through clean channels, noise from 0 to 12 dB,
//! timing and frequency offsets, a second path and injected errors; and at every sample rate from the loudest samples
//! there are, where a sum past 64 bits would stop a debug build.

#[path = "support/air.rs"]
mod air;
#[path = "support/demod_ref.rs"]
mod demod_ref;

use ngfxe_testkit::Rng;
use ngfxe_um::fixed::Cplx;
use ngfxe_um::iq::Iq;
use ngfxe_um::modem::channel::{Channel, TwoPath};
use ngfxe_um::modem::demod;

#[test]
fn the_receiver_decides_every_burst_as_the_plain_one_does() {
    let mut rng = Rng::salted(0x0526_0006, 6);
    let mut n = 0;
    for osr in [1u8, 2, 4] {
        let fmt = air::format(osr);
        for kind in air::kinds() {
            for case in 0..6 {
                let mut b = air::random_burst(&mut rng, kind);
                let mut ch = Channel::new(rng.u64());
                match case {
                    0 => {}
                    1 => ch.ebn0_cdb = Some(i32::from(rng.u8() % 13) * 100),
                    2 => b.timing = i32::from(rng.u8() % 129) - 64,
                    3 => b.freq = i32::from(rng.u8()) * 4 - 512,
                    4 => {
                        ch.two_path = Some(TwoPath {
                            delay: 32 * (1 + i32::from(rng.u8() % 4)),
                            gain: Cplx::new(i32::from(rng.u8()) * 64 - 8000, i32::from(rng.u8()) * 64 - 8000),
                        });
                        ch.ebn0_cdb = Some(800);
                    }
                    _ => ch.flip = u32::MAX / 20,
                }
                let (iq, start, _) = air::transmit(&mut ch, &b, &fmt, 8);
                for search in [1, 4, 8] {
                    let got = demod::receive(&iq, &fmt, start, kind, search);
                    let plain = demod_ref::receive(&iq, &fmt, start, kind, search);
                    assert_eq!(got, plain, "{kind:?} at osr {osr}, case {case}, search {search}");
                    n += 1;
                }
            }
        }
    }
    assert!(n > 600, "{n} bursts compared");
}

#[test]
fn the_loudest_samples_fit_in_64_bits() {
    let mut rng = Rng::salted(0x0526_0007, 7);
    for osr in [1u8, 2, 4, 8, 16, 32, 64] {
        let fmt = air::format(osr);
        for kind in air::kinds() {
            let b = air::random_burst(&mut rng, kind);
            let (start, len) = air::window(kind, osr, 4);
            for case in 0..4 {
                let mut iq = vec![Iq::default(); len];
                let mut turn = 0;
                let mut last = i32::MIN;
                for (n, s) in iq.iter_mut().enumerate() {
                    // the bit nearest in time: the instants lie in the middle of the symbols
                    let k = (start + n as i32 * fmt.step()).div_euclid(64);
                    let sent = usize::try_from(k)
                        .ok()
                        .filter(|&k| k < kind.len())
                        .map_or(1, |k| b.bits[k]);
                    // quarter turns from the diagonal
                    match case {
                        // the same everywhere
                        0 => turn = 2,
                        // each sample its own
                        1 => turn = i32::from(rng.u8()),
                        // the burst itself, every symbol at full scale
                        2 => turn = k + 2 * i32::from(sent),
                        // any symbols
                        _ if k != last => turn = k + 2 * i32::from(rng.u8()),
                        _ => {}
                    }
                    last = k;
                    let (i, q) =
                        [(true, true), (false, true), (false, false), (true, false)][turn.rem_euclid(4) as usize];
                    let full = |plus| if plus { i16::MAX } else { i16::MIN };
                    *s = Iq { i: full(i), q: full(q) };
                }
                let got = demod::receive(&iq, &fmt, start, kind, 1);
                let plain = demod_ref::receive(&iq, &fmt, start, kind, 1);
                assert_eq!(got, plain, "{kind:?} at osr {osr}, case {case}");
            }
        }
    }
}
