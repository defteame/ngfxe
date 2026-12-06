// SPDX-License-Identifier: MPL-2.0

//! Every container type and record type on synthetic inputs, built by the testkit's independent builders: the model
//! (roles, spaces, checks, tokens) and the registry handlers (probe, open, the `@flash:<space>` views, a loader's
//! `data.bin`). Nothing here is cut from firmware.

use std::sync::Arc;

use ngfxe_bytes::{Extent, Memory, Source};
use ngfxe_fmt_phoenix::header::Kind;
use ngfxe_fmt_phoenix::{FlashContent, Phoenix, PhoenixFormat, SpaceId, formats};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::{EntryOrigin, EntrySource};
use ngfxe_fw_core::format::{Format, Probe, ProbeFit};
use ngfxe_fw_core::{CheckKind, ImagePlatform, Limits, Outcome, Verdict};
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::mcu::{self, McuSpec};
use ngfxe_testkit::synth::phoenix::{
    Token, bb5_block, bb5_cert, bt_announce, bt_chunk, bt_image, bt_version, container, loader, record2e, record14,
    record28, records_from_image, typical_mcu_tokens, xor32_le,
};

fn parse(b: &[u8]) -> Phoenix {
    Phoenix::parse(b, &Limits::desktop()).unwrap()
}

fn verdict(p: &Phoenix, k: CheckKind) -> Option<Verdict> {
    p.checks.iter().find(|c| c.kind == k).map(|c| c.verdict)
}

fn mcu_file() -> (Vec<u8>, Vec<u8>) {
    let img = mcu::image(&McuSpec::typical(7));
    let hole = 0x0100_002C..0x0100_0064;
    let recs = records_from_image(mcu::BASE, &img, 0x4000, core::slice::from_ref(&hole));
    (
        container(
            0xA2,
            &typical_mcu_tokens(&[(0x0100_0000, 0x0100_FFFF), (0x0101_0000, 0x017F_FFFF)]),
            &recs,
        ),
        img,
    )
}

#[test]
fn an_mcu_file_flattens_with_its_hole_and_reports_its_tokens() {
    let (fls, img) = mcu_file();
    let p = parse(&fls);
    assert_eq!(
        (p.kind, p.role, p.outcome()),
        (Kind::A2, FlashContent::McuDct4, Outcome::Supported)
    );
    for k in [
        CheckKind::FlsTokenCount,
        CheckKind::ChainToEof,
        CheckKind::FlsHeaderSum,
        CheckKind::FlsDataSum,
    ] {
        assert_eq!(verdict(&p, k), Some(Verdict::Pass), "{k:?}");
    }
    let cpu = p.cpu().unwrap();
    assert_eq!((cpu.base, cpu.len), (0x0100_0000, img.len() as u64));
    assert_eq!(cpu.holes(), vec![0x2C..0x64]);
    let src: Source = Arc::new(Memory::new(fls.clone()));
    let flat = cpu.source(&src).unwrap();
    let mut got = vec![0u8; img.len()];
    flat.read_exact_at(0, &mut got).unwrap();
    assert_eq!(got, img, "the 56-byte hole reads 0xFF, as the builder fills it");
    assert!(matches!(flat.extent_at(0x30), Extent::Hole { fill: 0xFF, .. }));
    assert_eq!(
        p.erase_areas(),
        vec![(0x0100_0000, 0x0100_FFFF), (0x0101_0000, 0x017F_FFFF)]
    );
    assert_eq!(p.asic_ids(), vec![0x0120, 0x1120]);
    // the platform token, and the image platform the kb reads of it
    let c2 = p.token_value(0xC2).unwrap();
    assert_eq!(c2.strip_suffix(&[0]).unwrap_or(c2), b"DCT4");
    assert_eq!(
        ngfxe_fw_kb::tokens::c2(c2).and_then(|t| t.platform),
        Some(ImagePlatform::Dct4)
    );
}

#[test]
fn damaged_sums_are_reported_never_fatal() {
    let (mut fls, _) = mcu_file();
    let at = fls.len() - 3; // a payload byte of the last record
    fls[at] ^= 0x40;
    let p = parse(&fls);
    assert_eq!(verdict(&p, CheckKind::FlsDataSum), Some(Verdict::Fail));
    assert_eq!(verdict(&p, CheckKind::FlsHeaderSum), Some(Verdict::Pass));
    assert!(p.diagnostics.iter().any(|d| d.code.to_string() == "FLS1002"));
    assert_eq!(p.outcome(), Outcome::Supported, "integrity is diagnostic");
}

#[test]
fn an_unknown_record_stops_the_walk_at_its_offset() {
    let (mut fls, _) = mcu_file();
    let at = fls.len();
    fls.extend_from_slice(&[0x6B, 0, 0, 0, 0]); // TriX's reading of 0x21 meets bytes like these
    let p = parse(&fls);
    assert!(matches!(p.outcome(), Outcome::Partial { .. }));
    assert_eq!(verdict(&p, CheckKind::ChainToEof), Some(Verdict::Fail));
    let d = p.diagnostics.iter().find(|d| d.code.to_string() == "FLS0003").unwrap();
    assert_eq!(d.span.as_ref().unwrap().range.start, at as u64);
}

/// A little-endian window's first bytes with no banner and no letter: a content package's.
const UCP_LE: [u8; 0x2C] = {
    let mut h = [0u8; 0x2C];
    h[1] = b'M';
    h[2] = b'P';
    h[3] = b'P';
    h
};

#[test]
fn ppm_content_pmm_and_data_files_are_told_apart_by_their_magic() {
    for (magic, role) in [
        (&b"PPM\0V 1.00"[..], FlashContent::Ppm),
        (&b"\0MPPxx"[..], FlashContent::PpmLe),
        // a little-endian window with no banner and no letter: a content package
        (&UCP_LE[..], FlashContent::UcpLe),
        (&[0xF0, 0xF0, 0x00, 0x01][..], FlashContent::ContentImage),
        (&[0xF0, 0xF0, 0x02, 0x00][..], FlashContent::PmmImage),
        (&[0x12, 0x34, 0x56, 0x78][..], FlashContent::DataFile),
    ] {
        let mut body = magic.to_vec();
        body.resize(0x800, 0x5A);
        let fls = container(
            0xA2,
            &[Token::asciiz(0xC2, "DCT4")],
            &records_from_image(0x0180_0000, &body, 0x400, &[]),
        );
        assert_eq!(parse(&fls).role, role, "{magic:02X?}");
    }
}

#[test]
fn mass_memory_sectors_are_a_sector_image() {
    let mut boot = vec![0u8; 512];
    boot[..3].copy_from_slice(&[0xEB, 0xFE, 0x90]);
    let mut recs = record2e(1, 0, &boot);
    recs.extend(record2e(1, 4, &[0x33; 1024]));
    let fls = container(0xA2, &[Token::asciiz(0xC2, "TIKU BT2")], &recs);
    let p = parse(&fls);
    assert_eq!(p.role, FlashContent::MassMemory);
    let mm = p.spaces.get(SpaceId::MassMemory(1)).unwrap();
    assert_eq!((mm.len, mm.runs[1].range.start), (4 * 512 + 1024, 2048));
    assert_eq!(mm.holes(), vec![512..2048]);
}

#[test]
fn bluetooth_groups_in_the_three_forms_check_length_and_xor() {
    let img: Vec<u8> = (0..300u32).map(|i| (i * 7) as u8).collect();
    let (a, b) = img.split_at(128);
    // form A: 25 26 20x2, then flash data
    let mut recs = bt_version(b"22");
    recs.extend(bt_image(img.len() as u32, xor32_le(&img)));
    recs.extend(bt_chunk(a));
    recs.extend(bt_chunk(b));
    recs.extend(record14(0, &[1; 16]));
    let p = parse(&container(0xA2, &[Token::asciiz(0xC2, "DCT4")], &recs));
    assert_eq!(p.spaces.get(SpaceId::Bt(0)).map(|v| v.len), Some(300));
    assert_eq!(verdict(&p, CheckKind::BtLenXor), Some(Verdict::Pass));
    // form B: 25 21 20, twice; the second group short by a byte
    let mut recs = bt_version(b"1211");
    recs.extend(bt_announce(128));
    recs.extend(bt_chunk(a));
    recs.extend(bt_version(b"1211"));
    recs.extend(bt_announce(173));
    recs.extend(bt_chunk(b));
    let p = parse(&container(0xA2, &[], &recs));
    assert_eq!(
        p.spaces.views.iter().filter(|v| matches!(v.id, SpaceId::Bt(_))).count(),
        2
    );
    let bt: Vec<Verdict> = p
        .checks
        .iter()
        .filter(|c| c.kind == CheckKind::BtLenXor)
        .map(|c| c.verdict)
        .collect();
    assert_eq!(bt, vec![Verdict::Pass, Verdict::Fail]);
    assert!(p.diagnostics.iter().any(|d| d.code.to_string() == "BT1001"));
    // form C: one 21, chunks interleaved with flash records
    let mut recs = bt_announce(300);
    recs.extend(record14(0, &[2; 8]));
    recs.extend(bt_chunk(a));
    recs.extend(record14(8, &[2; 8]));
    recs.extend(bt_chunk(b));
    let p = parse(&container(0xA2, &[Token::asciiz(0xC2, "WD2 BT2")], &recs));
    assert_eq!(verdict(&p, CheckKind::BtLenXor), Some(Verdict::Pass));
    assert_eq!(p.cpu().map(|v| v.len), Some(16));
}

#[test]
fn zero_token_disk_files_and_erase_only_files() {
    let mut recs = record28(0x02, 1, &[1; 64]);
    recs.extend(record28(0x02, 1, &[2; 32]));
    recs.extend(record28(0xF1, 2, &[]));
    let fls = container(0xA2, &[], &recs);
    let p = parse(&fls);
    assert_eq!((p.header.n, p.role), (0, FlashContent::ApeDisk));
    assert_eq!(p.spaces.get(SpaceId::Disk28(2)).map(|v| v.len), Some(96));
    assert_eq!(p.spaces.get(SpaceId::Disk28(0xF1)).map(|v| v.erases.len()), Some(1));
    assert_eq!(verdict(&p, CheckKind::Rec28DataSum), Some(Verdict::Pass));
    let erase = container(0xA2, &[Token::erase_areas(&[(0x0100_0000, 0x01FF_FFFF)])], &[]);
    let p = parse(&erase);
    assert_eq!(p.role, FlashContent::EraseOnly);
    assert!(p.diagnostics.iter().any(|d| d.code.to_string() == "FLS0006"));
}

#[test]
fn bb5_files_check_their_xor16_and_show_certificates_unverified() {
    let mut recs = bb5_block(0x0117, 1, 2, 0x1000_0000, &[0x12; 40]);
    recs.extend(bb5_cert(b"PAPUBKEYS", 1, 0xFFFF_FFFF, &[0x34; 20]));
    let tokens = vec![Token::asciiz(0xC2, "BB5"), Token::asciiz(0xC3, "BB5 ALGORITHM")];
    let p = parse(&container(0xB2, &tokens, &recs));
    assert_eq!((p.kind, p.role), (Kind::B2, FlashContent::Bb5));
    assert_eq!(verdict(&p, CheckKind::Bb5Xor16), Some(Verdict::Pass));
    assert_eq!(verdict(&p, CheckKind::Bb5Cert), Some(Verdict::Unverifiable));
    assert_eq!(
        p.spaces.get(SpaceId::Bb5Dev(1)).map(|v| (v.base, v.len)),
        Some((0x1000_0000, 40))
    );
}

#[test]
fn loaders_keep_their_data_bin_and_wide_tokens_land() {
    // B0: E4/E5/EA are u16 (the widths the prior parser reads as u8, `fls-token-widths`)
    let tokens = vec![
        Token::asciiz(0xE7, "BB5"),
        Token {
            id: 0xE5,
            value: vec![0x11; 300],
        },
        Token {
            id: 0xEA,
            value: vec![0x22; 260],
        },
    ];
    let b0 = loader(0xB0, &tokens, &[0x99; 64]);
    let p = parse(&b0);
    assert_eq!(
        (p.role, p.tokens.tokens.len(), p.tokens.lands),
        (FlashContent::Loader, 3, true)
    );
    assert_eq!(p.data_bin().map(|r| r.end - r.start), Some(64));
    // A6: E5 is u8
    let a6 = loader(
        0xA6,
        &[Token {
            id: 0xE5,
            value: vec![1; 20],
        }],
        &[7; 8],
    );
    assert!(parse(&a6).tokens.lands);
    // the 8-byte erase marker
    let erase = [0xA1, b'E', b'R', b'A', b'S', b'E', 0, 0];
    assert_eq!(parse(&erase).role, FlashContent::EraseAlgorithm);
}

#[test]
fn the_handlers_probe_open_and_serve_views() {
    let d = DefaultCtx::with_limits(Limits::desktop());
    let ctx = d.ctx();
    let (fls, img) = mcu_file();
    let probe = fw::head_only(&fls, Some("synthetic.fls"));
    let fs = formats();
    assert_eq!(
        fs.len(),
        11,
        "the nine Phoenix kinds, the DCT-3 FIASCO stream and the crypted images"
    );
    let mut cands = Vec::new();
    for f in &fs {
        f.probe(&probe, &mut cands);
    }
    assert_eq!(cands.len(), 1, "only phoenix.a2 recognises it");
    assert_eq!(
        (cands[0].format.as_str(), cands[0].fit),
        ("phoenix.a2", ProbeFit::Exact)
    );
    let src: Source = Arc::new(Memory::new(fls.clone()));
    let c = PhoenixFormat(Kind::A2).open(&src, &cands[0], &ctx).unwrap();
    assert!(c.entries().is_empty());
    assert_eq!(c.views().len(), 1);
    assert_eq!((c.views()[0].name, c.views()[0].arg.as_deref()), ("flash", Some("cpu")));
    let v = c.open_view(0, Some("cpu"), &ctx).unwrap();
    let Some(EntrySource::Bytes(b)) = v.source else {
        panic!("bytes")
    };
    let mut got = vec![0u8; img.len()];
    b.read_exact_at(0, &mut got).unwrap();
    assert_eq!(got, img);
    assert!(matches!(v.origin, EntryOrigin::Assembled { ref parts } if !parts.is_empty()));
    assert!(c.open_view(0, Some("mm0"), &ctx).is_err());
    assert_eq!(c.outcome(), Outcome::Supported);
    // a truncated container is Truncated, never "not this format"
    let cut = &fls[..12];
    let probe = Probe {
        head: cut,
        len: 12,
        ..probe
    };
    let mut cands = Vec::new();
    PhoenixFormat(Kind::A2).probe(&probe, &mut cands);
    assert_eq!(cands.first().map(|c| c.fit), Some(ProbeFit::Truncated));
    // a loader's data.bin
    let a0 = loader(0xA0, &[Token::asciiz(0xC2, "DCT4")], &[0x77; 48]);
    let src: Source = Arc::new(Memory::new(a0));
    let c = PhoenixFormat(Kind::A0)
        .open(&src, &cands.clone().pop().unwrap(), &ctx)
        .unwrap();
    assert_eq!(c.entries().len(), 1);
    let (EntrySource::Bytes(b), EntryOrigin::Window { offset }) = c.open_entry(0, &ctx).unwrap() else {
        panic!("a window")
    };
    assert_eq!((b.len(), offset), (48, 5 + 4 + 2 + 5));
    // the wrong handler refuses
    assert!(PhoenixFormat(Kind::A1).open(&src, &cands[0], &ctx).is_err());
}
