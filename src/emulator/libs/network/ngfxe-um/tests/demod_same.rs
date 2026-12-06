// SPDX-License-Identifier: MPL-2.0

//! The reference receiver's cheaper forms (a table of the channel's outputs in the Viterbi, 64-bit products and
//! quotients where the operands fit, the timing search's centre tap alone) decide every burst field for field as the
//! plain receiver (`support/demod_ref.rs`) does: every kind at every sample rate, through clean channels, noise from 0
//! to 12 dB, timing and frequency offsets, a second path and injected errors.

#[path = "support/air.rs"]
mod air;
#[path = "support/demod_ref.rs"]
mod demod_ref;

use ngfxe_testkit::Rng;
use ngfxe_um::fixed::Cplx;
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
