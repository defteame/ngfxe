// SPDX-License-Identifier: MPL-2.0

//! BB5 `B2` files beyond the record walk (`ngfxe_fmt_phoenix::bb5`) on synthetic files from the testkit's independent
//! builder (`synth::bb5`): the tokens with their BB5 meanings and the embedded loaders; the TOC found by structure; the
//! common header's digest in each of its forms (plain, from inside the certificate at `start` 0x3D0, inflated, a hash
//! table and its entries, and marked with bit 7 of the first byte inverted) and a corrupted partition that the block's
//! XOR16 does not see but its digest does; the `F7` count; the `@part:` views (the certificate's tail first, an OS
//! image at `+0x1000` or past the certificate, a compressed partition inflated and skipped to its OS image) and the
//! `@image:` view of an image no certificate owns.

use std::sync::Arc;

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_phoenix::bb5::{self, Bb5, CertContent, Image, Stored};
use ngfxe_fmt_phoenix::header::Kind;
use ngfxe_fmt_phoenix::{Phoenix, PhoenixFormat};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::{Container, Format};
use ngfxe_fw_core::{CheckKind, Limits, Verdict};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::bb5::{
    KEYS_MAGIC, PRIMAPP_MAGIC, b2, blocks, cert, common, erase, f7, marked, security, sha1, table, toc, token,
};
use ngfxe_testkit::synth::deflate::raw_fixed;
use ngfxe_testkit::synth::phoenix::{Token, loader};
use ngfxe_testkit::synth::symbian;

const KEY: [u8; 20] = [0x5A; 20];

fn parse(b: &[u8]) -> Phoenix {
    Phoenix::parse(b, &Limits::desktop()).unwrap()
}

fn analyse(b: &[u8]) -> Box<Bb5> {
    bb5::analyse(&parse(b), b).unwrap()
}

/// The number of records in a record stream (each record: header length at `+3` plus 5, payload length per type).
fn count(recs: &[u8]) -> u32 {
    let (mut i, mut n) = (0usize, 0u32);
    while i < recs.len() {
        let hl = usize::from(recs[i + 3]) + 5;
        let len = if recs[i] == 0x54 {
            u32::from_be_bytes(recs[i + hl - 9..i + hl - 5].try_into().unwrap())
        } else {
            u32::from_be_bytes(recs[i + 0x29..i + 0x2D].try_into().unwrap())
        } as usize;
        i += hl + len;
        n += 1;
    }
    n
}

/// A `B2` of `recs` with the tokens a file carries, its `F7` counting the records.
fn file(recs: &[u8]) -> Vec<u8> {
    let tokens = vec![
        Token::asciiz(0xC2, "SYNTH"),
        token(0xE6, &0x4A48_8940u32.to_be_bytes()),
        Token::asciiz(0xF4, "synthetic image builder"),
        f7(count(recs)),
    ];
    b2(&tokens, recs)
}

fn opened(b: &[u8]) -> Box<dyn Container> {
    let d = DefaultCtx::with_limits(Limits::desktop());
    let src: Source = Arc::new(Memory::new(b.to_vec()));
    let cands = fw::probe(&PhoenixFormat(Kind::B2), &fw::head_only(b, Some("synthetic.fpsx")));
    PhoenixFormat(Kind::B2).open(&src, &cands[0], &d.ctx()).unwrap()
}

/// The bytes of view `name:arg`.
fn view(c: &dyn Container, name: &str, arg: &str) -> Vec<u8> {
    let d = DefaultCtx::with_limits(Limits::desktop());
    let i = c
        .views()
        .iter()
        .position(|v| v.name == name && v.arg.as_deref() == Some(arg))
        .unwrap_or_else(|| panic!("no view @{name}:{arg} among {:?}", c.views()));
    let v = c.open_view(i, Some(arg), &d.ctx()).unwrap();
    let source = v.source.unwrap();
    assert!(
        matches!(source, EntrySource::Bytes(_) | EntrySource::Stream(_)),
        "bytes or a stream"
    );
    fw::drain(source).expect("a stream yields its stated length")
}

/// A NOR file: a TOC at 0x400, NOLO (plain), KEYS and PRIMAPP, DSP0 whose data starts inside its certificate,
/// MCUSW whose digest is marked. `corrupt` changes one NOLO data byte (its block's XOR16 recomputed).
fn nor(r: &mut Rng, corrupt: bool) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let nolo = r.bytes(0x900);
    let tail = r.bytes(0x30);
    let rest = r.bytes(0x1200);
    let mcu = r.bytes(0x800);
    let mut recs = blocks(
        0,
        0,
        0x400,
        &toc(&[
            ("NOLO", 0x1000 - 0x400, 0x400 + 0x900),
            ("KEYS", 0x2000 - 0x400, 0x400),
            ("PRIMAPP", 0x2400 - 0x400, 0x400),
            ("DSP0", 0x3000 - 0x400, 0x400 + 0x1200),
            ("MCUSW", 0x6000 - 0x400, 0x400 + 0x800),
        ]),
        0x200,
    );
    recs.extend(cert(
        KEY,
        "NOLO",
        0,
        0,
        0x1000,
        &common(0x400, 0x400 + 0x900 - 1, sha1(&nolo), &[]),
    ));
    let mut written = nolo.clone();
    if corrupt {
        written[0x123] ^= 0x40;
    }
    recs.extend(blocks(0, 0, 0x1400, &written, 0x200));
    recs.extend(cert(KEY, "KEYS", 0, 0, 0x2000, &security(KEYS_MAGIC)));
    recs.extend(cert(KEY, "PRIMAPP", 0, 0, 0x2400, &security(PRIMAPP_MAGIC)));
    let dsp: Vec<u8> = tail.iter().chain(&rest).copied().collect();
    recs.extend(cert(
        KEY,
        "DSP0",
        0,
        0,
        0x3000,
        &common(0x3D0, 0x400 + 0x1200 - 1, sha1(&dsp), &tail),
    ));
    recs.extend(blocks(0, 0, 0x3400, &rest, 0x400));
    recs.extend(cert(
        KEY,
        "MCUSW",
        0,
        0,
        0x6000,
        &common(0x400, 0x400 + 0x800 - 1, marked(sha1(&mcu)), &[]),
    ));
    recs.extend(blocks(0, 0, 0x6400, &mcu, 0x400));
    (file(&recs), nolo, dsp)
}

#[test]
fn a_nor_file_finds_its_toc_and_verifies_each_partition_in_its_form() {
    let mut r = Rng::seeded(56);
    let (f, nolo, dsp) = nor(&mut r, false);
    let b = analyse(&f);
    let t = b.toc.as_ref().unwrap();
    assert_eq!((t.address, t.entries.len(), t.on_certs), (0x400, 5, 5));
    assert_eq!(t.entries[3].address, 0x3000);
    let names: Vec<&str> = b.partitions.iter().map(|q| q.name.as_str()).collect();
    assert_eq!(names, ["NOLO", "KEYS", "PRIMAPP", "DSP0", "MCUSW"]);
    let q = |n: &str| b.partitions.iter().find(|q| q.name == n).unwrap();
    // plain, from inside the certificate, marked
    assert_eq!(
        (q("NOLO").sha1[0].verdict, q("NOLO").sha1[0].marked),
        (Verdict::Pass, false)
    );
    assert_eq!(q("DSP0").sha1[0].range, 0x3D0..0x400 + 0x1200 - 1);
    assert_eq!(q("DSP0").sha1[0].verdict, Verdict::Pass);
    assert_eq!(
        (q("MCUSW").sha1[0].verdict, q("MCUSW").sha1[0].marked),
        (Verdict::Pass, true)
    );
    // the security partitions are identified, never hashed
    assert!(q("KEYS").sha1.is_empty());
    assert!(matches!(
        b.certs.iter().find(|c| c.name == "KEYS").unwrap().content,
        CertContent::Keys
    ));
    assert!(matches!(
        b.certs.iter().find(|c| c.name == "PRIMAPP").unwrap().content,
        CertContent::PrimApp
    ));
    assert_eq!(q("NOLO").stored, Stored::Plain);
    assert_eq!(b.f7(), Verdict::Pass);
    // the views: NOLO's data from 0x400, DSP0's from 0x3D0 with the certificate's tail first
    let c = opened(&f);
    assert_eq!(view(c.as_ref(), "part", "NOLO"), nolo);
    assert_eq!(view(c.as_ref(), "part", "DSP0"), dsp);
    let sha: Vec<Verdict> = c
        .checks()
        .iter()
        .filter(|k| k.kind == CheckKind::Bb5DataSha1)
        .map(|k| k.verdict)
        .collect();
    assert_eq!(sha, [Verdict::Pass; 3]);
    assert_eq!(
        c.checks()
            .iter()
            .find(|k| k.kind == CheckKind::Bb5F7Count)
            .unwrap()
            .verdict,
        Verdict::Pass
    );
}

#[test]
fn a_changed_byte_the_xor16_does_not_see_fails_the_digest() {
    let mut r = Rng::seeded(56);
    let (f, _, _) = nor(&mut r, true);
    let p = parse(&f);
    assert!(
        p.checks
            .iter()
            .filter(|c| c.kind == CheckKind::Bb5Xor16)
            .all(|c| c.verdict == Verdict::Pass)
    );
    let b = analyse(&f);
    let nolo = b.partitions.iter().find(|q| q.name == "NOLO").unwrap();
    assert_eq!(nolo.sha1[0].verdict, Verdict::Fail);
    let c = opened(&f);
    assert!(
        c.checks()
            .iter()
            .any(|k| k.kind == CheckKind::Bb5DataSha1 && k.verdict == Verdict::Fail)
    );
}

#[test]
fn a_nand_file_inflates_its_core_checks_its_table_and_shows_a_loose_rofs() {
    let mut r = Rng::seeded(57);
    // SOS*CORE: raw DEFLATE from 0x3D0, inside the certificate; the ROM at 0x400 of the uncompressed partition
    let rom1 = symbian::rom(
        false,
        0x5000_0000,
        &[("System/Libs/euser.dll", &r.bytes(300)), ("System/Data/a.ini", b"k=v")],
    );
    let plain: Vec<u8> = vec![0u8; 0x30].into_iter().chain(rom1.iter().copied()).collect();
    let stream = raw_fixed(&[], &plain);
    let last = 0x3D0 + plain.len() as u32 - 1;
    let mut recs = cert(
        KEY,
        "SOS*CORE",
        1,
        1,
        0x10000,
        &common(0x3D0, last, sha1(&plain), &stream[..0x30]),
    );
    recs.extend(blocks(1, 1, 0x10400, &stream[0x30..], 0x800));
    // SOS+CORE: a hash table at 0x400, its entries a range after it and the EKA2 ROM at 0x1000
    let rom2 = symbian::rom(true, 0x8000_0000, &[("sys/bin/ekern.exe", &r.bytes(500))]);
    let after = r.bytes(0x54);
    let tab = table(&[
        (0x1000, 0x1000 + rom2.len() as u32 - 1, sha1(&rom2)),
        (0x454, 0x4A7, sha1(&after)),
    ]);
    assert_eq!(tab.len(), 0x54);
    let mut part = tab.clone();
    part.extend(&after);
    part.resize(0xC00, 0xFF);
    part.extend(&rom2);
    recs.extend(cert(
        KEY,
        "SOS+CORE",
        1,
        1,
        0x100000,
        &common(0x400, 0, sha1(&tab), &[]),
    ));
    recs.extend(blocks(1, 1, 0x100400, &part, 0x800));
    // a ROFS no certificate owns
    let sw = symbian::version_text(&["V 1.0.1", "01-01-10", "RM-000", "(c)"]);
    let rofs = symbian::rofs(
        0,
        &[("resource/versions/sw.txt", &sw), ("sys/bin/app.exe", &r.bytes(200))],
        &[],
    );
    recs.extend(blocks(1, 1, 0x200000, &rofs, 0x800));
    let f = file(&recs);
    let b = analyse(&f);
    let core = b.partitions.iter().find(|q| q.name == "SOS*CORE").unwrap();
    assert_eq!((core.deflated, core.stored), (true, Stored::Deflated));
    assert_eq!(core.sha1[0].verdict, Verdict::Pass);
    assert_eq!(core.os, Some((0x400, Image::RomEka1)));
    let v = core.view.as_ref().unwrap();
    assert_eq!((v.skip, v.inflated), (0x30, Some(plain.len() as u64)));
    let table_part = b.partitions.iter().find(|q| q.name == "SOS+CORE").unwrap();
    let verdicts: Vec<(u32, Verdict)> = table_part.sha1.iter().map(|h| (h.range.start, h.verdict)).collect();
    assert_eq!(
        verdicts,
        [(0x400, Verdict::Pass), (0x1000, Verdict::Pass), (0x454, Verdict::Pass)]
    );
    assert_eq!(table_part.os, Some((0x1000, Image::RomEka2)));
    assert_eq!(b.images.len(), 1);
    assert_eq!((b.images[0].address, b.images[0].image), (0x200000, Image::Rofs));
    // the views: the inflated core from its ROM, the table partition's ROM, the loose ROFS
    let c = opened(&f);
    assert_eq!(view(c.as_ref(), "part", "SOS*CORE"), rom1);
    assert_eq!(&view(c.as_ref(), "part", "SOS+CORE")[..rom2.len()], &rom2[..]);
    assert_eq!(&view(c.as_ref(), "image", "bb5-1.200000")[..rofs.len()], &rofs[..]);
}

#[test]
fn bb5_tokens_read_with_their_meanings_and_the_embedded_loaders_walk() {
    let b0 = loader(0xB0, &[Token::asciiz(0xC2, "LOADER")], &[0x55; 32]);
    let b1 = loader(0xB1, &[Token::asciiz(0xC3, "ALGO")], &[0x66; 48]);
    let mut names = vec![1u8];
    for n in ["RAP3NAND", "BOOT"] {
        let mut x = [0u8; 13];
        x[..n.len()].copy_from_slice(n.as_bytes());
        names.extend_from_slice(&x);
    }
    let recs = blocks(0, 3, 0x1000, &[7; 64], 64);
    let tokens = vec![
        Token::asciiz(0xC2, "BB5 PLATFORM"),
        Token::asciiz(0xC3, "BB5 ALGORITHM"),
        token(0xE6, &0x4A48_8940u32.to_be_bytes()),
        Token::asciiz(0xF4, "tool 1"),
        token(0xD4, &[8, 1, 2, 3, 4, 5, 6, 7, 8]),
        erase(&[((0, 3, 0), &[(0, 0xFFFF), (0x20000, 0x2FFFF)])]),
        token(0xF3, &b0),
        token(0xFA, &b1),
        token(0xED, &names),
        Token::asciiz(0xE7, "APE TYPE"),
        Token::asciiz(0xE8, "APE ALGO"),
        token(0xE1, &[4, 1, 0, 0, 0, 2, 0, 0, 0]),
        Token::asciiz(0xF4, "tool 2"),
        f7(1),
    ];
    let f = b2(&tokens, &recs);
    let p = parse(&f);
    assert!(p.tokens.count_ok && p.tokens.lands, "{:?}", p.tokens);
    let b = analyse(&f);
    let t = &b.tokens;
    assert_eq!(
        (t.platform.as_deref(), t.algorithm.as_deref()),
        (Some("BB5 PLATFORM"), Some("BB5 ALGORITHM"))
    );
    assert_eq!(t.time, Some(0x4A48_8940));
    assert_eq!(t.tool, ["tool 1", "tool 2"]);
    assert_eq!(t.asic, [vec![1, 2, 3, 4, 5, 6, 7, 8]]);
    assert_eq!(t.erase.len(), 1);
    assert_eq!(
        (t.erase[0].kind, t.erase[0].dev.device, t.erase[0].areas.clone()),
        (0x12, 3, vec![(0, 0xFFFF), (0x20000, 0x2FFFF)])
    );
    assert_eq!(t.records, Some((1, 0, 1)));
    assert_eq!(t.names, ["RAP3NAND", "BOOT"]);
    assert_eq!(
        (t.ape_type.as_deref(), t.ape_algorithm.as_deref()),
        (Some("APE TYPE"), Some("APE ALGO"))
    );
    assert_eq!(t.ape_hw, [vec![1, 0, 0, 0], vec![2, 0, 0, 0]]);
    let l = b.loader.as_ref().unwrap();
    assert_eq!(
        (l.kind, l.walks, l.name.as_deref(), l.data_len),
        (Some(Kind::B0), true, Some("LOADER"), 32)
    );
    let a = b.algorithm_file.as_ref().unwrap();
    assert_eq!(
        (a.kind, a.walks, a.name.as_deref(), a.data_len),
        (Some(Kind::B1), true, Some("ALGO"), 48)
    );
    assert_eq!(b.f7(), Verdict::Pass);
    // a count that disagrees is reported, never a failure: F7's rule is not settled for every generation
    let f = b2(&[f7(9)], &recs);
    let b = analyse(&f);
    assert_eq!(b.f7(), Verdict::Fail);
    assert_eq!(b.checks()[0].verdict, Verdict::Unverifiable);
    // the first data block's image, per device
    assert_eq!(b.first_image[0].1, 0x1000);
}

#[test]
fn a_shared_partition_name_is_qualified_with_its_space() {
    let mut r = Rng::seeded(58);
    let a = r.bytes(0x200);
    let bb = r.bytes(0x200);
    let mut recs = cert(KEY, "PRIMAPP", 0, 0, 0x1000, &common(0x400, 0x5FF, sha1(&a), &[]));
    recs.extend(blocks(0, 0, 0x1400, &a, 0x200));
    recs.extend(cert(
        KEY,
        "PRIMAPP",
        1,
        1,
        0x3000,
        &common(0x400, 0x5FF, sha1(&bb), &[]),
    ));
    recs.extend(blocks(1, 1, 0x3400, &bb, 0x200));
    let c = opened(&file(&recs));
    let args: Vec<&str> = c
        .views()
        .iter()
        .filter(|v| v.name == "part")
        .filter_map(|v| v.arg.as_deref())
        .collect();
    assert_eq!(args, ["PRIMAPP.bb5-0", "PRIMAPP.bb5-1"]);
    assert_eq!(view(c.as_ref(), "part", "PRIMAPP.bb5-1"), bb);
}
