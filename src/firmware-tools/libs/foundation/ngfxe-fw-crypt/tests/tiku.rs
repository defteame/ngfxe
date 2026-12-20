// SPDX-License-Identifier: MPL-2.0

//! The TIKU/WD2 ladders on synthetic images: TIKU MCU images and WD2 cores built by the testkit and enciphered by its
//! slow reference (written in the plaintext's domain, sharing no code or table with this crate) under seeded keys,
//! never a real key. Covered: the key from Nokia's own checksum, proven (`Supported`); the entry; the round trip;
//! holes; a window above `0x200` (the 7600's) with the plaintext below it untouched; no end pointer (the WCDMA
//! builds); a wrong checksum yields no plaintext; the plaintext guard; a WD2 window by the statistical mode, `Partial`
//! with no digest to hold it to, `Supported` when the caller's ROM digest passes, refused when it fails; the engine
//! against the reference.

use std::sync::Arc;

use ngfxe_bytes::{Memory, Source, Sparse, SparseExtent};
use ngfxe_fw_core::{CheckKind, CipherId, Error, Guard, KeyMethod, KeyState, Outcome, Verdict};
use ngfxe_fw_crypt::ladder::Step;
use ngfxe_fw_crypt::lqc::Engine;
use ngfxe_fw_crypt::tiku::SPEC;
use ngfxe_fw_crypt::{Candidates, Dispatch, ImageOracles, Key, Region, decrypt, dispatch, dispatch_flat_mcu};
use ngfxe_fw_kb::ciphers::{Oracle, RegionRole};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::tiku::{self as reft, TikuSpec};
use oracles::NoImageOracles;
use proptest::prelude::*;

#[path = "support/oracles.rs"]
mod oracles;

/// One halfword encrypted under the TIKU/WD2 instance: `EN(pt ^ k) ^ A(addr)`.
fn encrypt_half(pt: u16, addr: u32, key: u16) -> u16 {
    SPEC.en(pt ^ key) ^ SPEC.a(addr)
}

/// One halfword decrypted: `DE(ct ^ A(addr)) ^ k`.
fn decrypt_half(ct: u16, addr: u32, key: u16) -> u16 {
    SPEC.de(ct ^ SPEC.a(addr)) ^ key
}

fn tiku() -> Dispatch {
    dispatch(Some(b"TIKU BT2\0"), &[b"TIKU ALGORITHM\0"]).0.unwrap()
}

fn wd2() -> Dispatch {
    dispatch(Some(b"WD2 BT2"), &[b"WD2 ALGORITHM", b"WD2 CBUS BT"])
        .0
        .unwrap()
}

fn seed() -> u64 {
    Rng::seed_from_env(0x5EED_FC01)
}

fn flat(b: Vec<u8>) -> Source {
    Arc::new(Memory::new(b))
}

/// `bytes` as a sparse source whose `holes` are never-written (fill `0xFF`), as a Phoenix `@flash:cpu` presents them.
fn sparse(bytes: Vec<u8>, holes: &[core::ops::Range<usize>]) -> Source {
    let len = bytes.len() as u64;
    let data: Source = Arc::new(Memory::new(bytes));
    let mut ex = Vec::new();
    let mut at = 0u64;
    for (seg, h) in holes.iter().enumerate() {
        ex.push(SparseExtent {
            range: at..h.start as u64,
            src: data.clone(),
            src_off: at,
            seg: seg as u32,
        });
        at = h.end as u64;
    }
    ex.push(SparseExtent {
        range: at..len,
        src: data,
        src_off: at,
        seg: holes.len() as u32,
    });
    Arc::new(Sparse::new(ex, 0xFF, len).unwrap())
}

fn region(src: Source, role: RegionRole) -> Region {
    Region { src, base: 0, role }
}

fn step(steps: &[Step], o: Oracle) -> Option<Verdict> {
    steps.iter().find(|s| s.oracle == o).map(|s| s.verdict)
}

fn run(spec: &TikuSpec, key: u16) -> (Vec<u8>, Result<ngfxe_fw_crypt::Decrypted, ngfxe_fw_crypt::Refused>) {
    let plain = reft::image(spec);
    let cipher = reft::encipher(&plain, spec, key);
    let src = if spec.holes.is_empty() {
        flat(cipher)
    } else {
        sparse(cipher, &spec.holes)
    };
    let d = decrypt(
        &region(src, RegionRole::Mcu),
        &tiku(),
        &Candidates::default(),
        &NoImageOracles,
    );
    (plain, d)
}

#[test]
fn the_profiles_decrypt_now() {
    let t = tiku();
    assert_eq!(t.profile().id, CipherId::TIKU_MCU);
    assert!(t.serves(RegionRole::Mcu));
    let w = wd2();
    assert_eq!(w.profile().id, CipherId::TIKU_WD2_ISA);
    assert!(w.serves(RegionRole::IsaWindow) && !w.serves(RegionRole::Mcu));
    let img = reft::image(&TikuSpec::typical(1));
    assert_eq!(
        dispatch_flat_mcu(&img).map(|d| d.profile().id),
        Some(CipherId::TIKU_MCU)
    );
}

#[test]
fn nokias_checksum_recovers_the_key_and_proves_it() {
    let mut r = Rng::seeded(seed());
    for _ in 0..6 {
        let key = r.u16();
        let spec = TikuSpec::typical(r.u64());
        let (plain, d) = run(&spec, key);
        let d = d.unwrap();
        assert_eq!(d.plain, plain);
        assert_eq!(d.key, Key::new(key));
        assert_eq!(d.report.key, KeyState::Recovered(KeyMethod::WindowSum));
        assert_eq!(d.report.outcome, Outcome::Supported);
        assert_eq!(step(&d.report.steps, Oracle::WindowSum), Some(Verdict::Pass));
        assert_eq!(step(&d.report.steps, Oracle::EntryArm), Some(Verdict::Pass));
        assert_eq!(step(&d.report.steps, Oracle::RoundTrip), Some(Verdict::Pass));
        assert!(
            d.report
                .checks
                .iter()
                .any(|c| c.kind == CheckKind::TikuWindowSum && c.verdict == Verdict::Pass)
        );
        assert!(
            !format!("{:?}", d.report).contains(&format!("{key:04X}")),
            "no key in the report"
        );
    }
}

#[test]
fn holes_a_high_window_and_no_end_pointer() {
    let mut r = Rng::seeded(seed() ^ 1);
    // the 7600's shape: the window from 0x20000, zeros below it, a hole below the window, no end pointer
    let spec = TikuSpec {
        len: 0x6_0000,
        window: (0x2_0000, 0x9F_FFFC),
        entry: 0x2_0010,
        end_pointer: false,
        holes: vec![0x1_0000..0x2_0000, 0x4_0000..0x4_2000],
        sum_error: 0,
        seed: r.u64(),
    };
    let key = r.u16();
    let (plain, d) = run(&spec, key);
    let d = d.unwrap();
    assert_eq!(d.plain, plain, "below the window untouched, holes read as fill");
    assert_eq!(d.report.outcome, Outcome::Supported);
    assert!(d.plain[0x200..0x1_0000].iter().all(|&b| b == 0));
    assert!(d.plain[0x4_0000..0x4_2000].iter().all(|&b| b == 0xFF));
}

#[test]
fn a_wrong_checksum_yields_no_plaintext() {
    let spec = TikuSpec {
        sum_error: 0x0101,
        ..TikuSpec::typical(seed() ^ 2)
    };
    let (_, d) = run(&spec, 0x7A5C);
    let e = d.expect_err("no output when Nokia's checksum does not close");
    assert!(matches!(
        e.error,
        Error::Encrypted {
            key: KeyState::NotRecovered { .. },
            ..
        }
    ));
}

#[test]
fn the_guard_refuses_a_plaintext_image() {
    let plain = reft::image(&TikuSpec::typical(seed() ^ 3));
    let e = decrypt(
        &region(flat(plain), RegionRole::Mcu),
        &tiku(),
        &Candidates::default(),
        &NoImageOracles,
    )
    .err()
    .unwrap();
    assert!(matches!(
        e.error,
        Error::Rejected {
            guard: Guard::PlaintextGuard,
            ..
        }
    ));
}

#[test]
fn a_wd2_window_by_the_statistical_mode_is_partial() {
    let mut r = Rng::seeded(seed() ^ 4);
    let (len, end) = (0x3_0000usize, 0x2_8000u32);
    let plain = reft::wd2_core(len, end, r.u64());
    let key = r.u16();
    let mut cipher = plain.clone();
    reft::encrypt(&mut cipher, key, 0xA000, end as usize, &[], &reft::en_table());
    assert_eq!(
        cipher[end as usize..],
        plain[end as usize..],
        "plaintext above the window"
    );
    let d = decrypt(
        &region(flat(cipher), RegionRole::IsaWindow),
        &wd2(),
        &Candidates::default(),
        &NoImageOracles,
    )
    .unwrap();
    assert_eq!(d.plain, plain);
    assert_eq!(d.key, Key::new(key));
    assert_eq!(d.report.key, KeyState::Recovered(KeyMethod::Statistical));
    assert!(
        matches!(d.report.outcome, Outcome::Partial { .. }),
        "no stored checksum and no digest to hold it to: Partial"
    );
    assert_eq!(step(&d.report.steps, Oracle::RomDigest), Some(Verdict::Unverifiable));
    assert_eq!(
        step(&d.report.steps, Oracle::EntryArm),
        Some(Verdict::NotApplicable),
        "B vectors"
    );
    // the plaintext core is refused
    let e = decrypt(
        &region(flat(plain), RegionRole::IsaWindow),
        &wd2(),
        &Candidates::default(),
        &NoImageOracles,
    )
    .err()
    .unwrap();
    assert!(matches!(e.error, Error::Rejected { .. }));
}

/// The caller's ROM digest (`ngfxe-fw-mcu`'s fact in the product), answered as given; every other fact `Unverifiable`.
struct RomDigestIs(Verdict);

impl ImageOracles for RomDigestIs {
    fn verdict(&self, oracle: Oracle, _plain: &[u8], _base: u32) -> Verdict {
        if oracle == Oracle::RomDigest {
            self.0
        } else {
            Verdict::Unverifiable
        }
    }
}

#[test]
fn nokias_rom_digest_decides_a_wd2_key() {
    let mut r = Rng::seeded(seed() ^ 6);
    let (len, end) = (0x3_0000usize, 0x2_8000u32);
    let plain = reft::wd2_core(len, end, r.u64());
    let key = r.u16();
    let mut cipher = plain.clone();
    reft::encrypt(&mut cipher, key, 0xA000, end as usize, &[], &reft::en_table());
    let run = |v: Verdict| {
        decrypt(
            &region(flat(cipher.clone()), RegionRole::IsaWindow),
            &wd2(),
            &Candidates::default(),
            &RomDigestIs(v),
        )
    };
    // the digests match: the statistical key is proven
    let d = run(Verdict::Pass).unwrap();
    assert_eq!((d.plain, d.key), (plain, Key::new(key)));
    assert_eq!(d.report.outcome, Outcome::Supported);
    assert_eq!(
        d.report.steps.iter().map(|s| (s.oracle, s.verdict)).collect::<Vec<_>>(),
        [
            (Oracle::RomDigest, Verdict::Pass),
            (Oracle::EntryArm, Verdict::NotApplicable),
            (Oracle::RoundTrip, Verdict::Pass)
        ]
    );
    assert!(
        d.report
            .checks
            .iter()
            .any(|c| c.kind == CheckKind::Wd2RomDigest && c.verdict == Verdict::Pass)
    );
    // no table to hold it to: Partial, as before the digests were read
    let d = run(Verdict::NotApplicable).unwrap();
    assert!(matches!(d.report.outcome, Outcome::Partial { .. }));
    // a digest that differs: no plaintext
    let e = run(Verdict::Fail).expect_err("no output when Nokia's digest differs");
    assert!(matches!(
        e.error,
        Error::Encrypted {
            key: KeyState::NotRecovered { .. },
            ..
        }
    ));
    assert!(
        e.report.diagnostics.iter().any(|d| d.message.contains("RomDigest")),
        "{:?}",
        e.report.diagnostics
    );
}

#[test]
fn the_engine_equals_the_reference_on_an_image() {
    let mut r = Rng::seeded(seed() ^ 5);
    let spec = TikuSpec {
        len: 0x9_0000,
        ..TikuSpec::typical(r.u64())
    };
    let plain = reft::image(&spec);
    let key = r.u16();
    let theirs = reft::encipher(&plain, &spec, key);
    let mut ours = plain.clone();
    Engine::new(&SPEC).encrypt(&mut ours[0x200..], 0x200, key);
    assert_eq!(ours, theirs, "across address bit 18 and every block");
    Engine::new(&SPEC).decrypt(&mut ours[0x200..], 0x200, key);
    assert_eq!(ours, plain);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn halfwords_match_the_reference(key in any::<u16>(), addr in (0u32..0x0100_0000).prop_map(|a| a & !1),
                                      x in any::<u16>()) {
        let en = reft::en_table();
        let theirs = en[usize::from(x ^ key ^ reft::a_pt(addr))];
        prop_assert_eq!(encrypt_half(x, addr, key), theirs);
        prop_assert_eq!(decrypt_half(theirs, addr, key), x);
        prop_assert_eq!(reft::de(theirs) ^ reft::a_pt(addr) ^ key, x);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(6))]

    /// The round trip for TIKU, exhaustive over the halfword at each sampled address and key.
    #[test]
    fn every_halfword_round_trips(key in any::<u16>(), addr in any::<u32>()) {
        let addr = addr & !1;
        for x in 0..=u16::MAX {
            prop_assert_eq!(decrypt_half(encrypt_half(x, addr, key), addr, key), x);
        }
    }
}
