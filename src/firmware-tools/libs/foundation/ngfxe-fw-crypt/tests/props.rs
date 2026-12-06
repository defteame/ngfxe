// SPDX-License-Identifier: MPL-2.0

//! Property tests: the product's fast forms against the testkit's slow reference, and the round trip
//! `decrypt(encrypt(x, k), k) == x` for all 65,536 halfwords at random addresses and keys. Case counts stay small on
//! the fast tier; the reference is written bit by bit and shares no code with this crate.

use ngfxe_fw_crypt::dct4crypt::SPEC;
use ngfxe_fw_crypt::lqc::Engine;
use ngfxe_testkit::synth::crypt as refc;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn the_engine_equals_the_reference(key in any::<u16>(), addr in (0x0080_0000u32..0x0200_0000).prop_map(|a| a & !1),
                                        data in proptest::collection::vec(any::<u8>(), 0..600)) {
        let mut data = data;
        if data.len() % 2 == 1 {
            data.pop();
        }
        let mut ours = data.clone();
        let mut theirs = data.clone();
        Engine::new(&SPEC).encrypt(&mut ours, addr, key);
        refc::encrypt(&mut theirs, addr, key, 0, &[]);
        prop_assert_eq!(&ours, &theirs);
        Engine::new(&SPEC).decrypt(&mut ours, addr, key);
        prop_assert_eq!(ours, data);
    }

    #[test]
    fn a_matches_the_reference_everywhere(addr in any::<u32>()) {
        let addr = addr & !1;
        prop_assert_eq!(SPEC.a(addr), refc::a(addr));
        prop_assert_eq!(Engine::new(&SPEC).a(addr), refc::a(addr));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(6))]

    /// The round trip, exhaustive over the halfword at each sampled address and key.
    #[test]
    fn every_halfword_round_trips(key in any::<u16>(), addr in any::<u32>()) {
        let addr = addr & !1;
        for x in 0..=u16::MAX {
            prop_assert_eq!(SPEC.de((SPEC.en(x ^ key) ^ SPEC.a(addr)) ^ SPEC.a(addr)) ^ key, x);
        }
    }
}
