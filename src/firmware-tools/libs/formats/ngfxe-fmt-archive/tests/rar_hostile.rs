// SPDX-License-Identifier: MPL-2.0

//! Hostile input never panics: the testkit's synthetic RAR 4 and RAR 5 archives (stored members, literal-only streams,
//! a solid run) are truncated and mutated at random, and `archive.rar` probes, opens, lists and reads the result under
//! the fuzzing limits, each member whole. Errors are fine; a panic, a hang or an unbounded allocation is not. (The fuzz
//! target `archive` walks the same reader, seeded with these archives.)

use ngfxe_bytes::Memory;
use ngfxe_fmt_archive::rar::{RarContainer, RarFormat};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::Container;
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::rar::{Archive, Lay, Member, rar4, rar5};
use proptest::prelude::*;

fn sample(seed: u64) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    let mut m = vec![
        Member::file("a.bin", &r.bytes(2_000), Lay::Stored),
        Member::file("b/c.txt", &r.text(6_000), Lay::Literal),
        Member::file("b/d.txt", &r.text(3_000), Lay::Literal),
        Member::dir("b"),
    ];
    m[2].solid = seed.is_multiple_of(3);
    if seed.is_multiple_of(2) {
        rar4(&m, Archive::default())
    } else {
        rar5(&m, Archive::default())
    }
}

fn walk(b: &[u8]) {
    let _ = fw::probe(&RarFormat, &fw::both_ends(b, None));
    let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
    let ctx = d.ctx();
    let Ok(c) = RarContainer::open(&Memory::source(b.to_vec()), &ctx) else {
        return;
    };
    let _ = (c.outcome(), c.diagnostics().len());
    let r = fw::Reader::new(&c).bounded(fw::Bound::Max(8 << 20));
    for i in 0..c.entries().len() {
        if c.listing().members.get(i).is_some_and(|m| m.size > 8 << 20) {
            continue;
        }
        let _ = r.entry(i, &ctx);
        if let Ok((EntrySource::Shared { stream, .. }, _)) = c.open_entry(i, &ctx)
            && let Ok(EntrySource::Stream(mut spec)) = c.shared_stream(stream, &ctx)
            && spec.len <= 8 << 20
        {
            fw::produce_some(&mut spec, 64);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn mutated_rars_never_panic(seed in 0u64..1000, cuts in proptest::collection::vec((0usize..20_000, any::<u8>()), 1..16), keep in 0usize..20_000) {
        let mut b = sample(seed);
        for (at, v) in cuts {
            let n = b.len();
            if let Some(x) = b.get_mut(at % n) {
                *x = v;
            }
        }
        let keep = keep % (b.len() + 1);
        walk(&b[..keep.max(8)]);
        walk(&b);
    }

    #[test]
    fn a_mutated_stream_under_a_valid_header_never_panics(seed in 0u64..1000, flips in proptest::collection::vec((0usize..8_000, any::<u8>()), 1..24)) {
        // the headers' CRCs recomputed by the builder: the damage reaches the decoders
        let mut r = Rng::seeded(seed);
        let data = r.text(6_000);
        let mut packed = if seed.is_multiple_of(2) {
            ngfxe_testkit::synth::rar::rar29_literals(&data, true, true)
        } else {
            ngfxe_testkit::synth::rar::rar5_literals(&data, true)
        };
        for (at, v) in flips {
            let n = packed.len();
            if let Some(x) = packed.get_mut(at % n) {
                *x ^= v;
            }
        }
        // the damaged stream as a member's packed data, under valid headers: the damage reaches the decoders
        let mut m = Member::file("x", &data, Lay::Literal);
        m.raw = Some(packed);
        let b = if seed.is_multiple_of(2) { rar4(&[m], Archive::default()) } else { rar5(&[m], Archive::default()) };
        walk(&b);
    }
}
