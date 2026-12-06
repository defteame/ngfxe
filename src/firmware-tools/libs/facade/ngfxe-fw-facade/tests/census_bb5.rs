// SPDX-License-Identifier: MPL-2.0

//! The census of a BB5 flash file (`ngfxe_fw_facade::census`) on a synthetic file from the testkit's independent
//! builder (`synth::bb5`): a NOR core with a table of contents, a loader, two security partitions, a DSP partition and
//! the cellular engine's software partition, walked as a package through a session.
//!
//! What the record must hold: the file as a core of the BB5 image platform, plaintext; its device; its partitions by
//! name and size; the cellular software probed as an image (its identity block, its names); the DSP partition as a
//! program of slot `dsp` (that it lies in a partition is its `rule`) by its length and digest; the loader probed. What
//! it must not hold: anything of a security partition but its name (no address, no size, no bytes written, no probe, no
//! digest).

use ngfxe_bytes::Memory;
use ngfxe_fw_census::jsonl;
use ngfxe_fw_census::record::{ImageKind, Locator, Platform};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::census::package;
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::bb5::{KEYS_MAGIC, PRIMAPP_MAGIC, b2, blocks, cert, common, f7, security, sha1, toc, token};
use ngfxe_testkit::synth::phoenix::Token;

const KEY: [u8; 20] = [0x5A; 20];

/// The cellular software: made-up bytes with an identity block, a driver's source name, a task and a self-test.
fn cellular(r: &mut Rng) -> Vec<u8> {
    let mut b = r.bytes(0x1800);
    for (at, text) in [
        (0x200usize, &b"\0V 05wk47v34.2\n16-10-06\nRH-940\n(c) Synthetic.\0"[..]),
        (0x400, b"\0hw_mdi_rap3g.c\0hw_retu.c\0"),
        (0x500, b"\0MDI_RCV_TASK\0ST_SLEEPCLK_FREQ_TEST\0"),
    ] {
        b[at..at + text.len()].copy_from_slice(text);
    }
    b
}

/// A NOR core: a TOC at 0x400; NOLO, KEYS, PRIMAPP, DSP0, MCUSW.
fn core(r: &mut Rng) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let nolo = r.bytes(0x900);
    let dsp = r.bytes(0x1200);
    let mcu = cellular(r);
    let mut recs = blocks(
        0,
        0,
        0x400,
        &toc(&[
            ("NOLO", 0x1000 - 0x400, 0x400 + 0x900),
            ("KEYS", 0x2000 - 0x400, 0x400),
            ("PRIMAPP", 0x2400 - 0x400, 0x400),
            ("DSP0", 0x3000 - 0x400, 0x400 + 0x1200),
            ("MCUSW", 0x6000 - 0x400, 0x400 + 0x1800),
        ]),
        0x200,
    );
    let plain = |name: &str, at: u32, bytes: &[u8]| {
        let last = 0x400 + u32::try_from(bytes.len()).unwrap() - 1;
        let mut out = cert(KEY, name, 0, 0, at, &common(0x400, last, sha1(bytes), &[]));
        out.extend(blocks(0, 0, at + 0x400, bytes, 0x400));
        out
    };
    recs.extend(plain("NOLO", 0x1000, &nolo));
    recs.extend(cert(KEY, "KEYS", 0, 0, 0x2000, &security(KEYS_MAGIC)));
    recs.extend(cert(KEY, "PRIMAPP", 0, 0, 0x2400, &security(PRIMAPP_MAGIC)));
    // the security partitions carry data too: none of it may reach a record
    recs.extend(blocks(0, 0, 0x2800, &r.bytes(0x300), 0x200));
    recs.extend(plain("DSP0", 0x3000, &dsp));
    recs.extend(plain("MCUSW", 0x6000, &mcu));
    let count = {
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
    };
    let tokens = vec![
        Token::asciiz(0xC2, "BB5"),
        Token::asciiz(0xC3, "BB5 ALGORITHM"),
        token(0xE6, &0x4A48_8940u32.to_be_bytes()),
        // one ASIC-id entry of eight bytes, after the entry size
        token(0xD4, &[8, 0x01, 0x03, 0x19, 0x21, 0x01, 0x00, 0x30, 0x00]),
        Token::asciiz(0xF4, "synthetic image builder"),
        f7(count),
    ];
    (b2(&tokens, &recs), dsp, mcu)
}

#[test]
fn a_bb5_core_is_an_inventory_and_a_security_partition_only_a_name() {
    let mut r = Rng::seeded(2026);
    let (file, dsp, _mcu) = core(&mut r);
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let size = file.len() as u64;
    let n = s
        .open_source(Memory::source(file), "synthetic.core.fpsx", &ctx)
        .unwrap();
    let loc = Locator {
        archive: "synthetic.core.fpsx".to_owned(),
        member: String::new(),
        size,
        root: String::new(),
    };
    let c = package(&s, n, loc, &mut |_| false, &ctx);
    assert_eq!(c.record.outcome.name(), "ok", "{:?}", c.record.error);
    assert_eq!(c.images.len(), 1);
    let im = &c.images[0];
    assert_eq!((im.kind, im.platform), (ImageKind::Core, Platform::Bb5));
    assert_eq!(im.decrypt.as_ref().unwrap().outcome.name(), "plaintext");
    let b = im.bb5.as_ref().unwrap();
    assert_eq!(b.built, Some(0x4A48_8940));
    assert_eq!(b.asic_ids, ["0103192101003000"]);
    assert_eq!(
        b.devices
            .iter()
            .map(|d| (d.asic.as_str(), d.device.as_str()))
            .collect::<Vec<_>>(),
        [("CMT", "NOR")]
    );
    assert_eq!(b.toc, Some([0x400, 5]));
    let names: Vec<&str> = b.partitions.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["NOLO", "KEYS", "PRIMAPP", "DSP0", "MCUSW"]);
    // a plain partition: where it is, the size its table states, what the file writes of it
    let part = |name: &str| b.partitions.iter().find(|p| p.name == name).unwrap();
    assert_eq!(
        (part("MCUSW").at, part("MCUSW").size, part("MCUSW").security),
        (Some(0x6000), Some(0x400 + 0x1800), false)
    );
    // a security partition: its name, and that it is one
    for name in ["KEYS", "PRIMAPP"] {
        let p = part(name);
        assert!(p.security);
        assert_eq!(
            (p.at, p.size, p.written, p.inflated, p.holds.as_str(), p.stored.as_str()),
            (None, None, None, None, "", "")
        );
    }
    // the loader is probed; no security partition is
    assert_eq!(b.code.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["NOLO"]);
    assert_eq!(b.soc_names, ["RAP3G", "RETU"]);
    // the cellular software: its identity, its names, its interface to the DSP
    let id = im.identity.as_ref().unwrap();
    assert_eq!(
        (id.version.as_str(), id.date.as_str(), id.designators.as_slice()),
        ("05wk47v34.2", "16-10-06", &["RH-940".to_owned()][..])
    );
    let names = im.names.as_ref().unwrap();
    assert_eq!(names.hw, ["hw_mdi_rap3g.c", "hw_retu.c"]);
    assert_eq!(
        (names.tasks.as_slice(), names.selftests.as_slice()),
        (
            &["MDI_RCV_TASK".to_owned()][..],
            &["ST_SLEEPCLK_FREQ_TEST".to_owned()][..]
        )
    );
    assert!(im.silicon.is_some());
    // the DSP partition: one program, by its place, its length and its digest
    let dsp_side = im.dsp.as_ref().unwrap();
    assert_eq!(dsp_side.interfaces, ["MDI"]);
    assert_eq!(dsp_side.programs.len(), 1);
    let p = &dsp_side.programs[0];
    assert_eq!(
        (p.slot.name(), p.at, p.len as usize, p.rule.as_str()),
        ("dsp", 0x3000, dsp.len(), "partition")
    );
    assert_eq!(p.code_id, ngfxe_digest::sha256_hex(&dsp).to_string());
    // the record is one the check takes, and its text names no key and no certificate
    let line = jsonl::to_line(im).unwrap();
    let report = jsonl::check(&line, jsonl::FileKind::Images);
    assert!(report.ok(), "{:?}", report.findings);
    let lower = line.to_ascii_lowercase();
    for word in ["cert", "sha1", "signature", "hierarch"] {
        assert!(!lower.contains(word), "the record says `{word}`");
    }
}
