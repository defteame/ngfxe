// SPDX-License-Identifier: MPL-2.0

//! Hostile input never panics: synthetic EKA1/EKA2 cores, ROFS and ROFx images are cut, flipped, overwritten with
//! hostile words (the edges of every size, offset and address field) and spliced at random, and every header parser,
//! the kinds' probe, every format's open, every entry and the summary run on them, under the fuzzing limits. Errors are
//! fine; a panic, a hang or an unbounded allocation is not.

use ngfxe_bytes::Memory;
use ngfxe_fmt_symbian::format::ImageKind;
use ngfxe_fmt_symbian::rofs::{self, RofsHeader};
use ngfxe_fmt_symbian::rom::{ExtRomHeader, RomHeader};
use ngfxe_fmt_symbian::romdir::{VMem, walk};
use ngfxe_fmt_symbian::{formats, summarise};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::symbian::{rofs as build_rofs, rom, version_text};
use proptest::prelude::*;

fn sample(which: usize, seed: u64) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    let sw = version_text(&["V 1.0.1", "01-01-10", "RM-000"]);
    match which % 4 {
        0 => rom(
            true,
            0x8000_0000,
            &[
                ("sys/bin/a.exe", &r.bytes(200)),
                ("sys/bin/b.dll", &r.bytes(90)),
                ("c.txt", b"c"),
            ],
        ),
        1 => rom(
            false,
            0x5000_0000,
            &[("System/Libs/a.dll", &r.bytes(150)), ("System/Data/x.ini", b"x=1")],
        ),
        2 => build_rofs(
            0,
            &[("resource/versions/sw.txt", &sw), ("sys/bin/app.exe", &r.bytes(300))],
            &[],
        ),
        _ => build_rofs(
            0x0100_0000,
            &[("a/b.txt", &r.bytes(40)), ("a/c.txt", b"z")],
            &["a/c.txt"],
        ),
    }
}

const WORDS: [u32; 9] = [
    0,
    1,
    0x10,
    0xFF,
    0xFFFF,
    0x7FFF_FFFF,
    0x8000_0000,
    0xFFFF_FFFE,
    0xFFFF_FFFF,
];

fn mutate(
    mut b: Vec<u8>,
    flips: &[(usize, u8)],
    words: &[(usize, usize)],
    splice: Option<(usize, usize, usize)>,
    cut: usize,
) -> Vec<u8> {
    for &(at, x) in flips {
        let at = at % b.len();
        b[at] ^= x.max(1);
    }
    for &(at, w) in words {
        // header fields are 4-aligned; hit them more often than chance would
        let at = if at % 2 == 0 { (at % 0x100) & !3 } else { at % b.len() };
        let at = at.min(b.len().saturating_sub(4));
        b[at..at + 4].copy_from_slice(&WORDS[w % WORDS.len()].to_le_bytes());
    }
    if let Some((from, n, to)) = splice {
        let from = from % b.len();
        let n = n.min(b.len() - from);
        let piece = b[from..from + n].to_vec();
        let to = to % (b.len() + 1);
        b.splice(to..to, piece);
    }
    let keep = cut % (b.len() + 1);
    b.truncate(keep.max(b.len() / 8));
    b
}

fn exercise(b: &[u8]) {
    let _ = RomHeader::parse(b);
    let _ = ExtRomHeader::parse(b);
    if let Some(h) = RofsHeader::parse(b) {
        let o = rofs::origin(&h);
        let _ = rofs::listing(b, &h, o, 5_000);
    }
    if let Some(h) = RomHeader::parse(b) {
        let _ = walk(&VMem::one(h.base, b), h.root_list, 5_000);
    }
    let _ = ImageKind::of(b);
    let _ = summarise(b);
    let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
    let ctx = d.ctx();
    let probe = fw::head_only(b, None);
    let src = Memory::source(b.to_vec());
    for f in formats() {
        for c in fw::probe(f.as_ref(), &probe) {
            let Ok(container) = f.open(&src, &c, &ctx) else {
                continue;
            };
            let _ = container.outcome();
            for i in 0..=container.entries().len() {
                if let Ok((EntrySource::Bytes(s), _)) = container.open_entry(i, &ctx) {
                    let mut buf = vec![0u8; usize::try_from(s.len().min(4_096)).unwrap_or(0)];
                    let _ = s.read_exact_at(0, &mut buf);
                }
            }
        }
    }
}

#[test]
fn every_sample_is_intact_before_it_is_mutated() {
    for which in 0..4 {
        let b = sample(which, 9);
        let s = summarise(&b).unwrap();
        assert!(s.stop.is_none() && s.files > 0, "sample {which}: {s:?}");
        exercise(&b);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn mutated_images_never_panic(
        which in 0usize..4,
        seed in 0u64..1_000,
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..12),
        words in prop::collection::vec((any::<usize>(), any::<usize>()), 0..8),
        splice in prop::option::of((any::<usize>(), 1usize..64, any::<usize>())),
        cut in any::<usize>(),
    ) {
        exercise(&mutate(sample(which, seed), &flips, &words, splice, cut));
    }

    #[test]
    fn random_bytes_never_panic(body in prop::collection::vec(any::<u8>(), 0..4_096), magic in 0usize..3) {
        let mut b = body;
        if b.len() >= 8 {
            match magic {
                0 => b[..4].copy_from_slice(b"ROFS"),
                1 => b[..4].copy_from_slice(b"ROFx"),
                _ => b[..4].copy_from_slice(&0xEA00_0010u32.to_le_bytes()),
            }
        }
        exercise(&b);
    }
}
