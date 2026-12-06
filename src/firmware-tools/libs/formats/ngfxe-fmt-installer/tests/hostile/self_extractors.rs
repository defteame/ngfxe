// SPDX-License-Identifier: MPL-2.0

//! NE stubs, zip self-extractors and Freeman and Wise installers, truncated and mutated at random, then probed (head
//! and tail), opened, listed and read under the fuzzing limits, views followed; a Freeman layout read straight too.

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_installer::freeman::{Flavour, FreemanContainer, detect};
use ngfxe_fw_core::OpCtx;
use ngfxe_fw_core::format::Container;
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::dct3::{
    FreemanBuild, FreemanFile, FreemanSpec, fiasco, freeman, ne, ne_zip_sfx, winzip_overlay_pe, winzip_section_pe,
    wise_pe,
};
use ngfxe_testkit::synth::zip::{Entry, Method};
use proptest::prelude::*;

use super::{READ_MAX, chunks, fuzz_ctx, mutate};

fn walk(b: &[u8], ctx: &OpCtx<'_>, depth: u32) {
    if depth > 2 {
        return;
    }
    let src: Source = Memory::source(b.to_vec());
    let p = fw::both_ends(b, None);
    for f in ngfxe_fmt_installer::formats() {
        let mut cands = Vec::new();
        f.probe(&p, &mut cands);
        for c in cands {
            if let Ok(container) = f.open(&src, &c, ctx) {
                walk_container(container.as_ref(), ctx, depth);
            }
        }
    }
    // the Freeman layout straight, and every member read whole
    let head = &b[..b.len().min(64 * 1024)];
    let len = b.len() as u64;
    let stub = match ngfxe_fmt_installer::ne::parse(head, len) {
        Ok(ne) => detect(head, len, ne.image_end, Flavour::Ne16),
        Err(_) => ngfxe_fmt_installer::pe::parse(head, len)
            .ok()
            .and_then(|pe| detect(head, len, pe.image_end, Flavour::Pe32)),
    };
    if let Some(stub) = stub
        && let Ok(fc) = FreemanContainer::open(&src, stub, ctx)
    {
        let r = fw::Reader::new(&fc);
        for i in 0..fc.entries().len() {
            if fc.entries()[i].len.unwrap_or(0) <= READ_MAX {
                let _ = r.entry(i, ctx);
            }
        }
    }
}

fn walk_container(c: &dyn Container, ctx: &OpCtx<'_>, depth: u32) {
    let _ = (c.outcome(), c.checks().len(), c.diagnostics().len());
    for i in 0..c.views().len() {
        if let Ok(v) = c.open_view(i, None, ctx)
            && let Some(ngfxe_fw_core::entry::EntrySource::Bytes(s)) = v.source
            && let Ok(bytes) = fw::read_all(&s)
        {
            walk(&bytes, ctx, depth + 1);
        }
    }
    let r = chunks::reader(c);
    for i in 0..c.entries().len() {
        if c.entries()[i].len.unwrap_or(0) <= READ_MAX {
            let _ = r.entry(i, ctx);
        }
    }
}

fn freeman_sample(seed: u64, pe: bool) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    freeman(&FreemanSpec {
        build: if pe { FreemanBuild::Pe32 } else { FreemanBuild::Ne16 },
        title: "NSE-91 Product Support".into(),
        files: vec![
            FreemanFile {
                name: "a.230".into(),
                path: "q:\\a.230".into(),
                data: fiasco(&r.bytes(0x1800), 0x20_0000, 0x800),
            },
            FreemanFile {
                name: "b.pp".into(),
                path: "q:\\b.pp".into(),
                data: r.text(40),
            },
        ],
        gap_after_header: usize::try_from(seed % 3).unwrap_or(0) * 7,
        cut: 0,
    })
}

fn zip_sample(seed: u64, kind: usize) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    let entries = vec![
        Entry {
            name: "a.910".into(),
            data: fiasco(&r.bytes(0x1000), 0x20_0000, 0x800),
            method: Method::Deflate,
        },
        Entry {
            name: "a.pp".into(),
            data: r.text(12),
            method: Method::Stored,
        },
    ];
    match kind % 3 {
        0 => ne_zip_sfx(&entries, "c:\\wintesla\\nse-91"),
        1 => winzip_overlay_pe(&entries, "c:\\x"),
        _ => winzip_section_pe(&entries, "c:\\wintesla\\nse-91"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    #[test]
    fn freeman_installers_mutated_never_panic(
        seed in 0u64..4,
        pe in any::<bool>(),
        cut in any::<usize>(),
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..12),
    ) {
        let b = mutate(freeman_sample(seed, pe), cut, &flips);
        walk(&b, &fuzz_ctx().ctx(), 0);
    }

    #[test]
    fn wise_installers_mutated_never_panic(
        seed in 0u64..4,
        cut in any::<usize>(),
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..12),
    ) {
        let mut r = Rng::seeded(seed);
        let b = wise_pe(&[r.text(3_000), r.bytes(700), Vec::new()]);
        let b = mutate(b, cut, &flips);
        walk(&b, &fuzz_ctx().ctx(), 0);
    }

    #[test]
    fn zip_self_extractors_mutated_never_panic(
        seed in 0u64..4,
        kind in 0usize..3,
        cut in any::<usize>(),
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..12),
    ) {
        let b = mutate(zip_sample(seed, kind), cut, &flips);
        walk(&b, &fuzz_ctx().ctx(), 0);
    }

    #[test]
    fn ne_headers_mutated_never_panic(
        relocs in 0u16..4,
        flips in prop::collection::vec((0usize..0x84, any::<u8>()), 1..16),
        tail in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut b = ne(0x600, relocs);
        for (at, x) in flips {
            // `e_lfanew`, then the NE header and the segment table after it
            let at = if at < 4 { 0x3C + at } else { 0x80 + at % 0x80 };
            b[at] ^= x.max(1);
        }
        b.extend(tail);
        if let Ok(img) = ngfxe_fmt_installer::ne::parse(&b, b.len() as u64) {
            prop_assert!(img.image_end <= b.len() as u64);
            prop_assert_eq!(img.overlay.end, b.len() as u64);
        }
        walk(&b, &fuzz_ctx().ctx(), 0);
    }
}
