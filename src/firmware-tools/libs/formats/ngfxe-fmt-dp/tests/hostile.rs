// SPDX-License-Identifier: MPL-2.0

//! Hostile input never panics: synthetic `.dpc` archives and INI text are mutated and cut at random, and the formats
//! probe, open, list and decode the result under the fuzzing limits; the resolver runs on whatever the INI reader makes
//! of random text. Errors are fine; a panic, a hang or an unbounded allocation is not.

use ngfxe_bytes::Memory;
use ngfxe_fmt_dp::dpc::{DpcContainer, DpcFormat};
use ngfxe_fmt_dp::ini::Ini;
use ngfxe_fmt_dp::manifest::{ProductCodeIni, ProductCodeIniFormat, ProductTypeIni, ProductTypeIniFormat};
use ngfxe_fmt_dp::resolve::{Folder, VariantSelector, resolve};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::{Container, Format};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::dpc::{Member, build};
use proptest::prelude::*;

fn sample(seed: u64) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    build(
        &[
            Member {
                name: "a.ini".into(),
                data: r.text(2_000),
            },
            Member {
                name: "b.bin".into(),
                data: r.bytes(40_000),
            },
        ],
        1 << 20,
    )
    .bytes
}

fn walk(b: &[u8]) {
    let p = fw::head_only(b, Some("0510966.ini"));
    let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
    let ctx = d.ctx();
    for f in [&DpcFormat as &dyn Format, &ProductTypeIniFormat, &ProductCodeIniFormat] {
        for c in fw::probe(f, &p) {
            let _ = f.open(&Memory::source(b.to_vec()), &c, &ctx).map(|c| c.entries().len());
        }
    }
    if let Ok(c) = DpcContainer::open(&Memory::source(b.to_vec()), &ctx)
        && let Ok(EntrySource::Stream(mut spec)) = c.shared_stream(0, &ctx)
        && spec.len <= 8 << 20
    {
        fw::produce_some(&mut spec, 32);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn mutated_dpc_never_panics(seed in 0u64..1000, edits in proptest::collection::vec((0usize..50_000, any::<u8>()), 1..12), keep in 0usize..50_000) {
        let mut b = sample(seed);
        for (at, v) in edits {
            let n = b.len();
            if let Some(x) = b.get_mut(at % n) {
                *x = v;
            }
        }
        walk(&b[..keep.min(b.len()).max(1)]);
        walk(&b);
    }

    #[test]
    fn random_text_never_panics_the_ini_reader_or_the_resolver(text in "[\\[\\]=;#a-zA-Z0-9?_.\\-\\r\\n ]{0,600}", bytes in proptest::collection::vec(any::<u8>(), 0..600)) {
        walk(text.as_bytes());
        walk(&bytes);
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend_from_slice(&bytes);
        let _ = Ini::parse(&utf16);
        let ini = Ini::parse(text.as_bytes());
        if let (Some(t), c) = (ProductTypeIni::from_ini(&ini), ProductCodeIni::from_ini(&ini)) {
            let f = Folder::new(vec!["a", "b/c", "rh2040_04.08g"]);
            let _ = resolve(&t, c.as_ref(), &VariantSelector::Code("0510966".into()), &f);
            let _ = resolve(&t, None, &VariantSelector::Letter("g".into()), &f);
        }
    }
}
