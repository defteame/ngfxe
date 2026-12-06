// SPDX-License-Identifier: MPL-2.0

//! `archive.7z` (feature `sevenz`) on synthetic archives from the testkit's builder, written from `7zFormat.txt` rather
//! than by a 7z library: the probe, the listing (names, directories, empty files, sizes, CRC-32s), one solid LZMA block
//! and one block per file, `Copy` blocks, each member's bytes out of its block's shared stream and against its CRC-32,
//! a damaged block whose member's CRC-32 no longer holds, a truncated archive; and hostile mutations that never panic.

#![cfg(feature = "sevenz")]

use ngfxe_bytes::Memory;
use ngfxe_fmt_archive::sevenz::{SevenZContainer, SevenZFormat, read_listing, signature_header};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::{EntryKind, EntrySource};
use ngfxe_fw_core::format::{Container, ProbeFit};
use ngfxe_fw_core::{Error, Limits};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::sevenz::{Coding, Member, build};
use proptest::prelude::*;

fn members(seed: u64) -> Vec<Member> {
    let mut r = Rng::seeded(seed);
    vec![
        Member::file("RM000_0000000_01.00_001.vpl", &r.text(3_000)),
        Member::dir("images"),
        Member::file("images/rm000__01.00.mcusw", &r.bytes(70_000)),
        Member::file("empty.bin", &[]),
        Member::file("images/rm000__01.00.ppm_a", &r.bytes(20_000)),
    ]
}

/// Every file member's bytes, by name.
fn read_all(c: &SevenZContainer) -> Result<Vec<(String, Vec<u8>)>, Error> {
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let r = fw::Reader::new(c);
    let mut out = Vec::new();
    for (i, e) in c.entries().iter().enumerate() {
        if e.kind != EntryKind::File {
            continue;
        }
        out.push((e.name.display().to_owned(), r.entry(i, &ctx)?));
    }
    Ok(out)
}

#[test]
fn every_coding_lists_and_reads_back_with_its_crcs() {
    let want = members(1);
    for (coding, solid) in [
        (Coding::Lzma, true),
        (Coding::Lzma, false),
        (Coding::Copy, true),
        (Coding::Copy, false),
    ] {
        let a = build(&want, coding, solid);
        let h = signature_header(&a).unwrap();
        assert!(h.crc_ok);
        let cands = fw::probe(&SevenZFormat, &fw::head_only(&a, Some("archive.dpc")));
        assert_eq!(cands.first().map(|c| c.fit), Some(ProbeFit::Exact), "{coding:?}");
        let src = Memory::source(a.clone());
        let l = read_listing(&src, &Limits::desktop()).unwrap();
        assert_eq!(l.members.len(), 5);
        assert_eq!(l.solid, solid);
        assert_eq!(l.blocks.len(), if solid { 1 } else { 3 });
        let dir = l.members.iter().find(|m| m.name.display() == "images").unwrap();
        assert!(dir.dir);
        let d = DefaultCtx::default();
        let c = SevenZContainer::open(&src, &d.ctx()).unwrap();
        let got = read_all(&c).unwrap();
        for m in want.iter().filter(|m| m.data.is_some()) {
            let (_, bytes) = got.iter().find(|(n, _)| *n == m.name).unwrap();
            assert_eq!(bytes, m.data.as_ref().unwrap(), "{coding:?} solid={solid} {}", m.name);
            let listed = l.members.iter().find(|x| x.name.display() == m.name).unwrap();
            if !bytes.is_empty() {
                assert_eq!(listed.crc32, Some(crc32fast::hash(bytes)));
            }
        }
    }
}

#[test]
fn a_damaged_copy_block_breaks_its_members_crc_and_a_cut_archive_is_refused() {
    let want = members(2);
    let mut a = build(&want, Coding::Copy, true);
    // the packed stream starts right after the signature header: flip a byte of the first member
    a[32 + 100] ^= 0x20;
    let src = Memory::source(a.clone());
    let l = read_listing(&src, &Limits::desktop()).unwrap();
    let d = DefaultCtx::default();
    let c = SevenZContainer::open(&src, &d.ctx()).unwrap();
    let got = read_all(&c).unwrap();
    let first = &l.members[0];
    let bytes = &got.iter().find(|(n, _)| *n == first.name.display()).unwrap().1;
    assert_ne!(
        first.crc32,
        Some(crc32fast::hash(bytes)),
        "the flipped byte shows in the CRC-32"
    );
    // a cut archive: the next header lies past the end
    let cut = &a[..a.len() - 10];
    assert!(read_listing(&Memory::source(cut.to_vec()), &Limits::desktop()).is_err());
}

fn walk(b: &[u8]) {
    let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
    let ctx = d.ctx();
    let _ = signature_header(b);
    let src = Memory::source(b.to_vec());
    let _ = fw::probe(&SevenZFormat, &fw::head_only(b, None));
    let Ok(c) = SevenZContainer::open(&src, &ctx) else {
        return;
    };
    let _ = (c.outcome(), c.diagnostics().len());
    for i in 0..=c.entries().len() {
        let _ = c.open_entry(i, &ctx);
    }
    for s in 0..c.listing().blocks.len() as u32 + 1 {
        if let Ok(EntrySource::Stream(mut spec)) = c.shared_stream(s, &ctx)
            && spec.len < 1 << 22
        {
            fw::produce_some(&mut spec, 8);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn mutated_archives_never_panic(
        seed in 0u64..200,
        lzma in any::<bool>(),
        solid in any::<bool>(),
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..10),
        cut in any::<usize>(),
    ) {
        let mut r = Rng::seeded(seed);
        let ms = vec![Member::file("a", &r.bytes(500)), Member::dir("d"), Member::file("d/b", &r.bytes(300))];
        let mut a = build(&ms, if lzma { Coding::Lzma } else { Coding::Copy }, solid);
        for (at, x) in flips {
            let at = at % a.len();
            a[at] ^= x.max(1);
        }
        let keep = cut % (a.len() + 1);
        a.truncate(keep.max(a.len() / 4));
        walk(&a);
    }
}
