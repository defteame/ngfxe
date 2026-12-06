// SPDX-License-Identifier: MPL-2.0

//! Hostile input never panics: synthetic zips, gzip chains, NFP packages and upload databases are truncated and
//! mutated at random, then probed, opened, listed and read under the fuzzing limits, each zip member whole. Errors are
//! fine; a panic, a hang or an unbounded allocation is not.

use ngfxe_bytes::Memory;
use ngfxe_fmt_archive::gzip::{GzipContainer, GzipFormat};
use ngfxe_fmt_archive::ia_meta::{IaMeta, IaMetaFormat, item};
use ngfxe_fmt_archive::nfp::{NfpContainer, NfpFormat};
use ngfxe_fmt_archive::zip::{ZipContainer, ZipFormat};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::{Container, Format};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::dct3::{IaRow, NfpClass, NfpMember, gzip_member, ia_sqlite, nfp};
use ngfxe_testkit::synth::zip::{Entry, Method, build};
use proptest::prelude::*;

// ---- zip ------------------------------------------------------------------------------------------------------------

fn zip_sample(seed: u64) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    build(
        &[
            Entry {
                name: "a.bin".into(),
                data: r.bytes(3_000),
                method: Method::Stored,
            },
            Entry {
                name: "b/c.txt".into(),
                data: r.text(20_000),
                method: Method::Deflate,
            },
        ],
        &[],
    )
}

fn walk_zip(b: &[u8]) {
    let _ = fw::probe(&ZipFormat, &fw::both_ends(b, None));
    let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
    let ctx = d.ctx();
    let Ok(c) = ZipContainer::open(&Memory::source(b.to_vec()), &ctx) else {
        return;
    };
    let r = fw::Reader::new(&c).bounded(fw::Bound::Max(8 << 20));
    for i in 0..c.entries().len() {
        let _ = r.entry(i, &ctx);
        if let Ok((EntrySource::Stream(mut spec), _)) = c.open_entry(i, &ctx) {
            if spec.len > 8 << 20 {
                continue;
            }
            fw::produce_some(&mut spec, 64);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn mutated_zips_never_panic(seed in 0u64..1000, cuts in proptest::collection::vec((0usize..30_000, any::<u8>()), 1..16), keep in 0usize..30_000) {
        let mut b = zip_sample(seed);
        for (at, v) in cuts {
            let n = b.len();
            if let Some(x) = b.get_mut(at % n) {
                *x = v;
            }
        }
        let keep = keep.min(b.len());
        walk_zip(&b[..keep.max(1)]);
        walk_zip(&b);
    }

    #[test]
    fn random_bytes_behind_the_signatures_never_panic(body in proptest::collection::vec(any::<u8>(), 0..4096)) {
        let mut a = b"PK\x03\x04".to_vec();
        a.extend_from_slice(&body);
        walk_zip(&a);
        let mut e = body.clone();
        e.extend_from_slice(b"PK\x05\x06");
        e.extend_from_slice(&body[..body.len().min(18)]);
        walk_zip(&e);
    }
}

// ---- gzip, NFP, IA metadata -----------------------------------------------------------------------------------------

fn probe_all(b: &[u8]) {
    let p = fw::both_ends(b, None);
    let mut out = Vec::new();
    GzipFormat.probe(&p, &mut out);
    NfpFormat::new().probe(&p, &mut out);
    IaMetaFormat.probe(&p, &mut out);
}

fn drain(c: &dyn Container) {
    let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
    let ctx = d.ctx();
    for i in 0..c.entries().len() {
        if let Ok((EntrySource::Stream(mut spec), _)) = c.open_entry(i, &ctx) {
            if spec.len > 8 << 20 {
                continue;
            }
            fw::produce_some(&mut spec, 64);
        }
    }
}

fn walk_gzip_nfp_ia(b: &[u8]) {
    probe_all(b);
    let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
    let ctx = d.ctx();
    let src = Memory::source(b.to_vec());
    if let Ok(c) = GzipContainer::open(&src, &ctx) {
        drain(&c);
    }
    if let Ok(c) = NfpContainer::open(&src, &ctx, &[0; 32]) {
        let r = fw::Reader::new(&c).bounded(fw::Bound::Max(8 << 20));
        for i in 0..c.entries().len() {
            let _ = r.entry(i, &ctx);
        }
        drain(&c);
    }
    let _ = IaMeta::parse(b);
    let _ = item(b);
}

fn gzip_sample(seed: u64) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    let mut out = gzip_member(&r.text(8_000), Some("a"), 0);
    out.extend(gzip_member(&r.bytes(3_000), None, 11));
    out
}

fn nfp_sample(seed: u64) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    let m = |name: &str, data: Vec<u8>, encrypted: bool| NfpMember {
        name: name.into(),
        data,
        encrypted,
        own_password: None,
    };
    nfp(
        &[
            m("Header.txt", r.text(200), true),
            m("S1.nep", r.bytes(5_000), true),
            m("r.cer", r.bytes(300), false),
        ],
        b"synthetic-12",
        NfpClass::B,
        seed,
    )
}

fn ia_sample(seed: u64) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    let rows: Vec<IaRow> = (0..2)
        .map(|i| IaRow {
            key: format!("k{i}"),
            size: 10 + i,
            md5: r.bytes(16).try_into().unwrap_or([0; 16]),
            secret: "SYNTHETIC".into(),
        })
        .collect();
    ia_sqlite(&rows)
}

fn mutate(mut b: Vec<u8>, cuts: &[(usize, u8)], keep: usize) -> (Vec<u8>, Vec<u8>) {
    for &(at, v) in cuts {
        let n = b.len();
        if let Some(x) = b.get_mut(at % n) {
            *x = v;
        }
    }
    let keep = keep.min(b.len()).max(1);
    (b[..keep].to_vec(), b)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn mutated_gzip_chains_never_panic(seed in 0u64..500, cuts in proptest::collection::vec((0usize..20_000, any::<u8>()), 1..12), keep in 0usize..20_000) {
        let (a, b) = mutate(gzip_sample(seed), &cuts, keep);
        walk_gzip_nfp_ia(&a);
        walk_gzip_nfp_ia(&b);
    }

    #[test]
    fn mutated_nfp_packages_never_panic(seed in 0u64..500, cuts in proptest::collection::vec((0usize..8_000, any::<u8>()), 1..12), keep in 0usize..8_000) {
        let (a, b) = mutate(nfp_sample(seed), &cuts, keep);
        walk_gzip_nfp_ia(&a);
        walk_gzip_nfp_ia(&b);
    }

    #[test]
    fn mutated_upload_databases_never_panic(seed in 0u64..500, cuts in proptest::collection::vec((0usize..8_000, any::<u8>()), 1..24), keep in 0usize..8_000) {
        let (a, b) = mutate(ia_sample(seed), &cuts, keep);
        walk_gzip_nfp_ia(&a);
        walk_gzip_nfp_ia(&b);
    }

    #[test]
    fn random_bytes_behind_the_magics_never_panic(body in proptest::collection::vec(any::<u8>(), 0..4096)) {
        let mut g = vec![0x1F, 0x8B, 8];
        g.extend_from_slice(&body);
        walk_gzip_nfp_ia(&g);
        let mut s = b"SQLite format 3\0".to_vec();
        s.extend_from_slice(&body);
        walk_gzip_nfp_ia(&s);
        let mut x = b"<metadata><identifier>".to_vec();
        x.extend_from_slice(&body);
        walk_gzip_nfp_ia(&x);
    }
}
