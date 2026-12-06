// SPDX-License-Identifier: MPL-2.0

//! The DCT-3 formats on synthetic inputs from the testkit's builders (which share no code with the readers):
//! the FIASCO block stream (both sums, streams, holes, overlaps, the stops, the `@flash` and `@window` views) and the
//! `crypted V` images. Nothing here is cut from firmware.

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_phoenix::crypted::{CRYPTED, CryptedFormat, header};
use ngfxe_fmt_phoenix::fiasco::{FIASCO, Fiasco, FiascoContainer, FiascoFormat, Stop};
use ngfxe_fmt_phoenix::formats;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::{Candidate, Container, Format, ProbeFit};
use ngfxe_fw_core::{CheckKind, FormatId, KeyState, Outcome, Verdict};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::dct3::{fiasco, fiasco_block, mcu_image, version_block};

fn probe(f: &dyn Format, b: &[u8]) -> Vec<Candidate> {
    fw::probe(f, &fw::head_only(b, None))
}

/// Every format of the family that claims `b`, best first.
fn claims(b: &[u8]) -> Vec<FormatId> {
    fw::claims(&formats(), &fw::head_only(b, None))
}

fn src(b: &[u8]) -> Source {
    Memory::source(b.to_vec())
}

fn open(b: &[u8]) -> FiascoContainer {
    FiascoContainer::open(&src(b), &DefaultCtx::default().ctx()).unwrap()
}

fn view(c: &dyn Container, name: &str) -> Vec<u8> {
    let i = c.views().iter().position(|v| v.name == name).unwrap();
    let v = c.open_view(i, None, &DefaultCtx::default().ctx()).unwrap();
    let Some(EntrySource::Bytes(s)) = v.source else {
        panic!("bytes")
    };
    fw::read_all(&s).unwrap()
}

fn codes(c: &dyn Container) -> Vec<String> {
    c.diagnostics().iter().map(|d| d.code.to_string()).collect()
}

#[test]
fn an_mcu_file_assembles_at_the_flash_base() {
    let block = version_block("91.23", "01-02-03", "NSE-91");
    let img = mcu_image(0x5123, &block, 0x1FC, 3);
    let f = fiasco(&img, 0x20_0000, 0x2000);
    assert_eq!(claims(&f), vec![FIASCO]);
    assert_eq!(probe(&FiascoFormat, &f)[0].fit, ProbeFit::Exact);
    let c = open(&f);
    let w = c.walk();
    assert_eq!(
        (w.blocks.len(), w.streams.len(), w.stop, w.end),
        (3, 1, None, f.len() as u64)
    );
    assert!(w.blocks.iter().all(|b| b.header_ok && b.data_ok));
    assert_eq!(w.flash_extent(), Some(0..0x5123));
    assert_eq!(c.outcome(), Outcome::Supported);
    assert!(c.checks().iter().all(|k| k.verdict == Verdict::Pass));
    assert_eq!(
        c.checks()
            .iter()
            .filter(|k| k.kind == CheckKind::FiascoBlockSum)
            .count(),
        2,
        "the header sums and the data sums"
    );
    // one view: the flash from offset 0 (the version window at 0x1FC), no `@window` for a file at the base
    let names: Vec<&str> = c.views().iter().map(|v| v.name).collect();
    assert_eq!(names, ["flash"]);
    let flash = view(&c, "flash");
    assert_eq!(flash, img);
    assert_eq!(&flash[0x1FC..0x21C], &block);
}

#[test]
fn a_language_pack_keeps_its_address_and_offers_a_window() {
    let mut r = Rng::seeded(5);
    let mut pack = b"PPM\0".to_vec();
    pack.extend(r.bytes(0x2FFC));
    let f = fiasco(&pack, 0x34_0000, 0x1000);
    let c = open(&f);
    assert_eq!(c.walk().flash_extent(), Some(0x14_0000..0x14_3000));
    let names: Vec<&str> = c.views().iter().map(|v| v.name).collect();
    assert_eq!(names, ["flash", "window"]);
    let flash = view(&c, "flash");
    assert_eq!(flash.len(), 0x14_3000);
    assert!(flash[..0x14_0000].iter().all(|&b| b == 0xFF), "the fill below the pack");
    assert_eq!(&flash[0x14_0000..], &pack[..]);
    assert_eq!(view(&c, "window"), pack, "the pack from its own first byte");
}

#[test]
fn streams_holes_and_overlaps() {
    let mut r = Rng::seeded(6);
    let (a, b, d) = (r.bytes(0x400), r.bytes(0x200), r.bytes(0x100));
    let mut f = fiasco_block(0x20_0000, &a);
    f.extend(fiasco_block(0x20_0400, &b)); // continues the first stream
    f.extend(fiasco_block(0x20_1000, &d)); // a second stream after a hole
    f.extend(fiasco_block(0x20_0100, &[0u8; 0x10])); // overlaps the first block: hidden
    let c = open(&f);
    let w = c.walk();
    assert_eq!(w.streams.len(), 3);
    assert_eq!(w.streams[0].addresses, 0x20_0000..0x20_0600);
    assert_eq!(w.streams[0].blocks, 2);
    assert_eq!(w.overlaps, vec![3]);
    assert!(codes(&c).contains(&"FLS0005".to_string()));
    let flash = view(&c, "flash");
    assert_eq!(flash.len(), 0x1100);
    assert_eq!(&flash[..0x400], &a[..], "the earlier block wins");
    assert_eq!(&flash[0x400..0x600], &b[..]);
    assert!(flash[0x600..0x1000].iter().all(|&x| x == 0xFF), "the hole");
    assert_eq!(&flash[0x1000..], &d[..]);
}

#[test]
fn the_walk_stops_and_the_sums_fail_with_their_offsets() {
    let mut r = Rng::seeded(7);
    let img = r.bytes(0x3000);
    let good = fiasco(&img, 0x20_0000, 0x1000);
    // a data sum: recorded, the walk goes on, Partial
    let mut bad_data = good.clone();
    bad_data[9 + 0x1000 + 9 + 5] ^= 0x40;
    let c = open(&bad_data);
    assert_eq!(c.walk().bad_data(), 1);
    assert_eq!(c.walk().stop, None);
    assert!(matches!(c.outcome(), Outcome::Partial { .. }));
    assert!(codes(&c).contains(&"FLS1002".to_string()));
    let data_sum = c
        .checks()
        .iter()
        .filter(|k| k.kind == CheckKind::FiascoBlockSum)
        .nth(1)
        .unwrap();
    assert_eq!(data_sum.verdict, Verdict::Fail);
    // a header sum: the walk stops at that block (its length cannot be trusted)
    let mut bad_header = good.clone();
    bad_header[9 + 0x1000 + 8] ^= 1;
    let c = open(&bad_header);
    assert_eq!((c.walk().stop, c.walk().end), (Some(Stop::HeaderSum), 9 + 0x1000));
    assert!(codes(&c).contains(&"FLS1001".to_string()));
    assert!(
        c.checks()
            .iter()
            .any(|k| k.kind == CheckKind::ChainToEof && k.verdict == Verdict::Fail)
    );
    // a byte that is no block: the walk stops there, no scan
    let mut junk = good.clone();
    junk.extend_from_slice(b"\x00\x0B junk");
    let c = open(&junk);
    assert_eq!(
        (c.walk().stop, c.walk().end),
        (Some(Stop::NotABlock), good.len() as u64)
    );
    assert!(codes(&c).contains(&"FLS0003".to_string()));
    // a cut: the last block runs past the end
    let cut = &good[..good.len() - 1];
    let c = open(cut);
    assert_eq!(c.walk().stop, Some(Stop::Truncated));
    assert!(codes(&c).contains(&"FLS0004".to_string()));
    assert_eq!(c.walk().blocks.len(), 2);
}

#[test]
fn the_probe_wants_both_sums_and_the_flash_base() {
    let mut r = Rng::seeded(8);
    let data = r.bytes(0x800);
    let f = fiasco_block(0x20_0000, &data);
    assert_eq!(probe(&FiascoFormat, &f)[0].fit, ProbeFit::Exact);
    // a block below the flash base is not a DCT-3 flash file
    assert!(probe(&FiascoFormat, &fiasco_block(0x1F_F000, &data)).is_empty());
    // the data sum wrong: no claim; the data past the probe's head: plausible; past the end: truncated
    let mut bad = f.clone();
    bad[20] ^= 1;
    assert!(probe(&FiascoFormat, &bad).is_empty());
    let big = fiasco_block(0x20_0000, &vec![0x11u8; 0x1_2000]);
    assert_eq!(probe(&FiascoFormat, &big)[0].fit, ProbeFit::Plausible);
    assert_eq!(probe(&FiascoFormat, &f[..f.len() - 1])[0].fit, ProbeFit::Truncated);
    // a header sum wrong: nothing (the Phoenix record type 0x0B is not a FIASCO block either)
    let mut h = f.clone();
    h[8] ^= 0xFF;
    assert!(probe(&FiascoFormat, &h).is_empty());
    assert!(Fiasco::parse(&h).is_err());
}

#[test]
fn crypted_images_are_recognised_and_reported_encrypted() {
    let mut r = Rng::seeded(9);
    let mut b = b"crypted V 0.01 -b \x84\n".to_vec();
    b.extend(r.bytes(4096));
    let h = header(&b).unwrap();
    assert_eq!((h.version.as_str(), h.len), ("0.01", 20));
    assert_eq!(claims(&b), vec![CRYPTED]);
    let c = CryptedFormat
        .open(&src(&b), &probe(&CryptedFormat, &b)[0], &DefaultCtx::default().ctx())
        .unwrap();
    assert!(c.entries().is_empty());
    match c.outcome() {
        Outcome::Encrypted { cipher, key, ranges } => {
            assert_eq!(cipher, None);
            assert_eq!(key, KeyState::NotApplicable);
            assert_eq!(ranges, vec![20..b.len() as u64]);
        }
        other => panic!("{other:?}"),
    }
    // the header line without its newline in 64 bytes, or without a version, is no crypted image
    let mut long = b"crypted V 0.02 ".to_vec();
    long.extend(vec![b'x'; 80]);
    assert!(header(&long).is_none());
    assert!(header(b"crypted V -b\n").is_none());
}
