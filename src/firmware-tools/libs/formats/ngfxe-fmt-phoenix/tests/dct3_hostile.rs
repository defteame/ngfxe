// SPDX-License-Identifier: MPL-2.0

//! Hostile input never panics for the DCT-3 formats: synthetic FIASCO streams and `crypted V` images are truncated
//! and mutated at random, then probed, walked, opened and assembled under the fuzzing limits. Errors are fine; a panic,
//! a hang or an unbounded allocation is not.

use ngfxe_bytes::Memory;
use ngfxe_fmt_phoenix::crypted::header;
use ngfxe_fmt_phoenix::fiasco::{Fiasco, FiascoContainer};
use ngfxe_fmt_phoenix::formats;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::Container;
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::dct3::{fiasco, fiasco_block};
use proptest::prelude::*;

/// The largest view read back (a hostile address stretches the flash to 16 MiB at most: u24 addresses).
const VIEW_MAX: u64 = 32 << 20;

fn walk(b: &[u8]) {
    let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
    let ctx = d.ctx();
    let src = Memory::source(b.to_vec());
    let p = fw::head_only(b, None);
    for f in formats() {
        for c in fw::probe(f.as_ref(), &p) {
            if let Ok(container) = f.open(&src, &c, &ctx) {
                let _ = (
                    container.outcome(),
                    container.checks().len(),
                    container.diagnostics().len(),
                );
            }
        }
    }
    if let Ok(w) = Fiasco::parse(b) {
        assert!(w.end <= b.len() as u64);
        assert_eq!(w.stop.is_none(), w.end == b.len() as u64);
        assert_eq!(w.streams.iter().map(|s| s.blocks).sum::<usize>(), w.blocks.len());
    }
    if let Ok(c) = FiascoContainer::open(&src, &ctx) {
        for i in 0..c.views().len() {
            if let Ok(v) = c.open_view(i, None, &ctx)
                && let Some(EntrySource::Bytes(s)) = v.source
                && s.len() <= VIEW_MAX
            {
                let mut buf = vec![0u8; usize::try_from(s.len()).unwrap()];
                let _ = s.read_exact_at(0, &mut buf);
            }
        }
    }
    let _ = header(b);
}

fn mutate(mut b: Vec<u8>, cut: usize, flips: &[(usize, u8)]) -> Vec<u8> {
    for &(at, x) in flips {
        if !b.is_empty() {
            let at = at % b.len();
            b[at] ^= x.max(1);
        }
    }
    let keep = if b.is_empty() { 0 } else { cut % (b.len() + 1) };
    b.truncate(keep);
    b
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn fiasco_streams_mutated_never_panic(
        seed in 0u64..8,
        cut in any::<usize>(),
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..16),
    ) {
        let mut r = Rng::seeded(seed);
        let mut f = fiasco(&r.bytes(0x1800), 0x20_0000, 0x800);
        f.extend(fiasco(&r.bytes(0x300), 0x34_0000, 0x100));
        walk(&mutate(f, cut, &flips));
    }

    #[test]
    fn fiasco_headers_of_any_field_never_panic(
        address in 0u32..0x100_0000,
        len in prop_oneof![Just(0usize), 1usize..64, Just(0x2000)],
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut r = Rng::seeded(u64::from(address));
        let mut f = fiasco_block(address, &r.bytes(len));
        f.extend(fiasco_block(address.wrapping_add(0x10_0000) & 0xFF_FFFF, &r.bytes(len / 2)));
        f.extend(tail);
        walk(&f);
    }

    #[test]
    fn crypted_headers_mutated_never_panic(
        cut in any::<usize>(),
        flips in prop::collection::vec((0usize..24, any::<u8>()), 0..6),
    ) {
        let mut b = b"crypted V 0.02 -b \x84\n".to_vec();
        b.extend_from_slice(&[0x5A; 40]);
        walk(&mutate(b, cut, &flips));
    }
}
