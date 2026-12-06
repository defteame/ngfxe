// SPDX-License-Identifier: MPL-2.0

//! Hostile input never panics: valid synthetic containers of every type (`A2` flash files with holes, mass-memory
//! sectors, the three Bluetooth forms, zero-token disk files, BB5 blocks and certificates, the loaders with their wide
//! tokens, the erase marker, and whole BB5 files: a NOR file with its TOC and common headers, a NAND file with a
//! compressed core, a hash table and a ROFS no certificate owns) are cut, flipped, overwritten with hostile words and
//! spliced at random. The model parses them, the BB5 analysis reads them, the nine formats probe and open them, and
//! every entry and view of what opens is read (a compressed partition's view inflated a few steps), under the fuzzing
//! limits. Errors are fine; a panic, a hang or an unbounded allocation is not.

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_phoenix::header::{Kind, header_fields, walk_tokens};
use ngfxe_fmt_phoenix::{Phoenix, bb5, formats, record, sniff};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::bb5 as b5;
use ngfxe_testkit::synth::deflate::raw_fixed;
use ngfxe_testkit::synth::phoenix::{
    Token, bb5_block, bb5_cert, bt_announce, bt_chunk, bt_image, bt_version, container, loader, record2e, record14,
    record28, records_from_image, typical_mcu_tokens, xor32_le,
};
use ngfxe_testkit::synth::symbian;
use proptest::prelude::*;

/// The samples.
const SAMPLES: usize = 11;

/// A BB5 NOR file: a TOC, a plain partition, one whose data starts inside its certificate, a marked one, KEYS.
fn bb5_nor(r: &mut Rng) -> Vec<u8> {
    let key = [0x3C; 20];
    let (a, tail, rest, m) = (r.bytes(0x300), r.bytes(0x30), r.bytes(0x500), r.bytes(0x200));
    let mut recs = b5::blocks(
        0,
        0,
        0x400,
        &b5::toc(&[("NOLO", 0xC00, 0x700), ("DSP0", 0x2C00, 0x900)]),
        0x200,
    );
    recs.extend(b5::cert(
        key,
        "NOLO",
        0,
        0,
        0x1000,
        &b5::common(0x400, 0x6FF, b5::sha1(&a), &[]),
    ));
    recs.extend(b5::blocks(0, 0, 0x1400, &a, 0x100));
    let d: Vec<u8> = tail.iter().chain(&rest).copied().collect();
    recs.extend(b5::cert(
        key,
        "DSP0",
        0,
        0,
        0x3000,
        &b5::common(0x3D0, 0x8FF, b5::sha1(&d), &tail),
    ));
    recs.extend(b5::blocks(0, 0, 0x3400, &rest, 0x100));
    recs.extend(b5::cert(
        key,
        "MCUSW",
        0,
        0,
        0x5000,
        &b5::common(0x400, 0x5FF, b5::marked(b5::sha1(&m)), &[]),
    ));
    recs.extend(b5::blocks(0, 0, 0x5400, &m, 0x100));
    recs.extend(b5::cert(key, "KEYS", 0, 0, 0x6000, &b5::security(b5::KEYS_MAGIC)));
    b5::b2(&[Token::asciiz(0xC2, "SYNTH"), b5::f7(12)], &recs)
}

/// A BB5 NAND file: a compressed core from inside its certificate, a hash table, a ROFS no certificate owns.
fn bb5_nand(r: &mut Rng) -> Vec<u8> {
    let key = [0x3D; 20];
    let rom = symbian::rom(
        false,
        0x5000_0000,
        &[("System/Libs/a.dll", &r.bytes(120)), ("b.ini", b"x=1")],
    );
    let plain: Vec<u8> = vec![0u8; 0x30].into_iter().chain(rom).collect();
    let stream = raw_fixed(&[], &plain);
    let last = 0x3D0 + plain.len() as u32 - 1;
    let mut recs = b5::cert(
        key,
        "SOS*CORE",
        1,
        1,
        0x1_0000,
        &b5::common(0x3D0, last, b5::sha1(&plain), &stream[..0x30]),
    );
    recs.extend(b5::blocks(1, 1, 0x1_0400, &stream[0x30..], 0x400));
    let after = r.bytes(0x40);
    let tab = b5::table(&[(0x454, 0x493, b5::sha1(&after))]);
    let mut part = tab.clone();
    part.resize(0x54, 0);
    part.extend(&after);
    recs.extend(b5::cert(
        key,
        "SOS+CORE",
        1,
        1,
        0x4_0000,
        &b5::common(0x400, 0, b5::sha1(&tab), &[]),
    ));
    recs.extend(b5::blocks(1, 1, 0x4_0400, &part, 0x80));
    let rofs = symbian::rofs(
        0,
        &[(
            "resource/versions/sw.txt",
            &symbian::version_text(&["V 1.0", "01-01-10", "RM-000"]),
        )],
        &[],
    );
    recs.extend(b5::blocks(1, 1, 0x8_0000, &rofs, 0x400));
    b5::b2(
        &[Token::asciiz(0xC2, "SYNTH"), b5::token(0xE6, &[0x4A, 0x48, 0x89, 0x40])],
        &recs,
    )
}

/// The synthetic container `which` (0..SAMPLES), its random content from `seed`.
fn sample(which: usize, seed: u64) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    match which % SAMPLES {
        9 => bb5_nor(&mut r),
        10 => bb5_nand(&mut r),
        0 => {
            let img = r.bytes(6_000);
            let hole = 0x0100_002C..0x0100_0064;
            let recs = records_from_image(0x0100_0000, &img, 0x200, core::slice::from_ref(&hole));
            container(0xA2, &typical_mcu_tokens(&[(0x0100_0000, 0x017F_FFFF)]), &recs)
        }
        1 => {
            let mut recs = record2e(1, 0, &r.bytes(512));
            recs.extend(record2e(1, 3, &r.bytes(1_024)));
            recs.extend(record2e(2, 0x00FF_FFFF, &r.bytes(512)));
            container(0xA2, &[Token::asciiz(0xC2, "TIKU BT2")], &recs)
        }
        2 => {
            let img = r.bytes(700);
            let mut recs = bt_version(b"22");
            recs.extend(bt_image(700, xor32_le(&img)));
            recs.extend(bt_chunk(&img[..300]));
            recs.extend(bt_chunk(&img[300..]));
            recs.extend(record14(0x0100_0000, &r.bytes(64)));
            container(0xA2, &[Token::asciiz(0xC2, "DCT4")], &recs)
        }
        3 => {
            let a = r.bytes(90);
            let mut recs = bt_announce(90);
            recs.extend(record14(0, &r.bytes(16)));
            recs.extend(bt_chunk(&a));
            recs.extend(bt_version(b"1211"));
            recs.extend(bt_announce(12));
            recs.extend(bt_chunk(&r.bytes(12)));
            container(0xA2, &[Token::asciiz(0xC2, "WD2 BT2")], &recs)
        }
        4 => {
            let mut recs = record28(0x02, 1, &r.bytes(300));
            recs.extend(record28(0x02, 1, &r.bytes(40)));
            recs.extend(record28(0xF1, 2, &[]));
            recs.extend(record28(0x03, 4, &r.bytes(8)));
            container(0xA2, &[], &recs)
        }
        5 => {
            let mut recs = bb5_block(0x0117, 1, 2, 0x1000_0000, &r.bytes(200));
            recs.extend(bb5_block(0x0117, 1, 2, 0x1000_00C8, &r.bytes(33)));
            recs.extend(bb5_cert(b"PAPUBKEYS", 1, 0xFFFF_FFFF, &r.bytes(40)));
            let tokens = [Token::asciiz(0xC2, "BB5"), Token::asciiz(0xC3, "BB5 ALGORITHM")];
            container(0xB2, &tokens, &recs)
        }
        6 => {
            let tokens = [
                Token::asciiz(0xE7, "BB5"),
                Token {
                    id: 0xE5,
                    value: r.bytes(300),
                },
                Token {
                    id: 0xEA,
                    value: r.bytes(40),
                },
                Token {
                    id: 0xF3,
                    value: r.bytes(20),
                },
            ];
            let kind = [0xB0, 0xB1, 0xB3][(r.u8() % 3) as usize];
            loader(kind, &tokens, &r.bytes(500))
        }
        7 => {
            let kind = [0xA0, 0xA1, 0xA6][(r.u8() % 3) as usize];
            let tokens = [
                Token::asciiz(0xC2, "DCT4"),
                Token {
                    id: 0xE5,
                    value: r.bytes(30),
                },
            ];
            loader(kind, &tokens, &r.bytes(400))
        }
        8 => vec![0xA1, b'E', b'R', b'A', b'S', b'E', 0, 0],
        _ => unreachable!("which % SAMPLES"),
    }
}

/// The hostile words an overwrite writes: the edges of every length and address field.
const WORDS: [u32; 10] = [
    0,
    1,
    4,
    0xFF,
    0xFFFF,
    0x00FF_FFFF,
    0x7FFF_FFFF,
    0xFFFF_FFFE,
    0xFFFF_FFFF,
    0x0100_0000,
];

fn mutate(
    mut b: Vec<u8>,
    flips: &[(usize, u8)],
    words: &[(usize, usize)],
    splice: Option<(usize, usize, usize)>,
    cut: usize,
) -> Vec<u8> {
    if b.is_empty() {
        return b;
    }
    for &(at, x) in flips {
        let at = at % b.len();
        b[at] ^= x.max(1);
    }
    for &(at, w) in words {
        let at = at % b.len();
        let bytes = WORDS[w % WORDS.len()].to_be_bytes();
        let n = bytes.len().min(b.len() - at);
        b[at..at + n].copy_from_slice(&bytes[..n]);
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

/// Reads a few windows of `s`: its start, a third in, and its last 4 KiB (a view may span gigabytes of holes).
fn read_some(s: &Source) {
    let len = s.len();
    for at in [0, len / 3, len.saturating_sub(4_096)] {
        let n = usize::try_from(len.saturating_sub(at).min(4_096)).unwrap_or(0);
        let mut buf = vec![0u8; n];
        let _ = s.read_exact_at(at, &mut buf);
        let _ = s.extent_at(at);
    }
}

/// Everything the crate does with `b`: the header, the token and record walks for every type, the model, and every
/// format's probe and open with every entry and view read.
fn walk(b: &[u8]) {
    let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
    let ctx = d.ctx();
    let _ = sniff(b, b.len() as u64);
    if let Some(s) = header_fields(b) {
        let _ = walk_tokens(b, &s);
        for k in Kind::ALL {
            let _ = record::walk(b, s.payload_at(), k, 10_000);
        }
    }
    if let Ok(p) = Phoenix::parse(b, ctx.limits) {
        let _ = (
            p.outcome(),
            p.erase_areas(),
            p.asic_ids(),
            p.data_bin(),
            p.records().len(),
        );
        for v in &p.spaces.views {
            let _ = (v.holes(), v.data_len());
        }
        if let Some(x) = bb5::analyse(&p, b) {
            let _ = (x.checks(), x.f7(), x.record_count());
        }
    }
    let src = Memory::source(b.to_vec());
    let probe = fw::head_only(b, None);
    for f in formats() {
        for c in fw::probe(f.as_ref(), &probe) {
            let Ok(container) = f.open(&src, &c, &ctx) else {
                continue;
            };
            let _ = (
                container.outcome(),
                container.checks().len(),
                container.diagnostics().len(),
            );
            for i in 0..=container.entries().len() {
                if let Ok((EntrySource::Bytes(s), _)) = container.open_entry(i, &ctx) {
                    read_some(&s);
                }
            }
            for (i, v) in container.views().iter().enumerate() {
                if let Ok(vc) = container.open_view(i, v.arg.as_deref(), &ctx) {
                    match vc.source {
                        Some(EntrySource::Bytes(s)) => read_some(&s),
                        // a compressed partition inflates a few steps, whatever its input
                        Some(EntrySource::Stream(mut spec)) => fw::produce_some(&mut spec, 4),
                        _ => {}
                    }
                }
                let _ = container.open_view(i, Some("nonsense"), &ctx);
            }
            let _ = container.open_view(container.views().len(), None, &ctx);
        }
    }
}

#[test]
fn every_sample_is_intact_before_it_is_mutated() {
    for which in 0..SAMPLES {
        let b = sample(which, 7);
        let p = Phoenix::parse(&b, &ngfxe_testkit::fuzz_limits()).unwrap();
        assert!(
            p.checks.iter().all(|c| c.verdict != ngfxe_fw_core::Verdict::Fail),
            "sample {which}: {:?}",
            p.checks
        );
        if which >= 9 {
            let x = bb5::analyse(&p, &b).unwrap();
            let sha: Vec<_> = x
                .partitions
                .iter()
                .flat_map(|q| q.sha1.iter().map(|h| h.verdict))
                .collect();
            assert!(
                !sha.is_empty() && sha.iter().all(|v| *v == ngfxe_fw_core::Verdict::Pass),
                "sample {which}: {sha:?}"
            );
        }
        walk(&b);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn mutated_containers_never_panic(
        which in 0usize..SAMPLES,
        seed in 0u64..1_000,
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..12),
        words in prop::collection::vec((any::<usize>(), any::<usize>()), 0..6),
        splice in prop::option::of((any::<usize>(), 1usize..64, any::<usize>())),
        cut in any::<usize>(),
    ) {
        let b = mutate(sample(which, seed), &flips, &words, splice, cut);
        walk(&b);
    }

    #[test]
    fn random_bytes_behind_a_type_byte_never_panic(
        kind in 0usize..9,
        l in any::<u32>(),
        n in prop_oneof![0u32..8, any::<u32>()],
        body in prop::collection::vec(any::<u8>(), 0..2_048),
    ) {
        let mut b = vec![Kind::ALL[kind].byte()];
        let l = if l % 2 == 0 { l % (body.len() as u32 + 8) } else { l };
        b.extend_from_slice(&l.to_be_bytes());
        b.extend_from_slice(&n.to_be_bytes());
        b.extend_from_slice(&body);
        walk(&b);
        walk(&body);
    }
}
