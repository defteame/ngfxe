// SPDX-License-Identifier: MPL-2.0

//! The ladders on synthetic images: plaintext MCU images built by the testkit, encrypted by its slow reference (which
//! shares no code with this crate) under seeded keys, never a real basecode. Covered: the anchor, the verification
//! ladder and its outcomes, holes, the plaintext guard, the NPE-4 class (a key from elsewhere, proven by the checksum),
//! a TIKU region without its window, and the swapped-codebook failure (a round trip passes even with EN and DE
//! swapped). TIKU and WD2 themselves: `tests/tiku.rs`.

use std::sync::Arc;

use ngfxe_bytes::{Memory, Source, Sparse, SparseExtent};
use ngfxe_fw_core::{CheckKind, CipherId, Error, Guard, KeyMethod, KeyState, Outcome, Verdict};
use ngfxe_fw_crypt::ladder::Step;
use ngfxe_fw_crypt::{Candidates, Dispatch, ImageOracles, Key, Region, decrypt, dispatch};
use ngfxe_fw_kb::ciphers::{Oracle, RegionRole};
use ngfxe_testkit::Rng;
use ngfxe_testkit::reference::mcu_checksum;
use ngfxe_testkit::synth::crypt as refc;
use ngfxe_testkit::synth::mcu::{self, BASE, McuSpec};
use oracles::NoImageOracles;

#[path = "support/oracles.rs"]
mod oracles;

/// The image oracles a test needs, from the testkit's naive checksum (the product's are `ngfxe-fw-mcu`'s).
struct TestOracles;

impl ImageOracles for TestOracles {
    fn verdict(&self, oracle: Oracle, plain: &[u8], base: u32) -> Verdict {
        match oracle {
            Oracle::McuChecksum => {
                let stored = u16::from_be_bytes([plain[0x26], plain[0x27]]);
                if mcu_checksum(plain) == stored {
                    Verdict::Pass
                } else {
                    Verdict::Fail
                }
            }
            Oracle::EndPointer => {
                let end = u32::from_be_bytes(plain[0xFC..0x100].try_into().unwrap());
                if end == base + plain.len() as u32 - 1 {
                    Verdict::Pass
                } else {
                    Verdict::NotApplicable
                }
            }
            _ => Verdict::Unverifiable,
        }
    }
}

fn dct4() -> Dispatch {
    dispatch(Some(b"DCT4\0"), &[b"DCT4 ALGORITHM\0"]).0.unwrap()
}

fn seed() -> u64 {
    Rng::seed_from_env(0x5EED_0053)
}

/// A plaintext MCU image and its ciphertext under `key`, encrypted from `+0x84` by the reference.
fn mcu_pair(seed: u64, key: u16) -> (Vec<u8>, Vec<u8>) {
    let plain = mcu::image(&McuSpec {
        len: 128 * 1024,
        ..McuSpec::typical(seed)
    });
    let mut cipher = plain.clone();
    refc::encrypt(&mut cipher, BASE, key, 0x84, &[]);
    (plain, cipher)
}

fn flat(b: Vec<u8>) -> Source {
    Arc::new(Memory::new(b))
}

fn mcu_region(src: Source) -> Region {
    Region {
        src,
        base: BASE,
        role: RegionRole::Mcu,
    }
}

fn step(steps: &[Step], o: Oracle) -> Option<Verdict> {
    steps.iter().find(|s| s.oracle == o).map(|s| s.verdict)
}

#[test]
fn the_anchor_recovers_the_key_and_the_ladder_proves_it() {
    let mut r = Rng::seeded(seed());
    for _ in 0..8 {
        let key = r.u16();
        let (plain, cipher) = mcu_pair(r.u64(), key);
        let d = decrypt(&mcu_region(flat(cipher)), &dct4(), &Candidates::default(), &TestOracles).unwrap();
        assert_eq!(d.plain, plain);
        assert_eq!(d.key, Key::new(key));
        assert_eq!(d.report.key, KeyState::Recovered(KeyMethod::Anchor4));
        assert_eq!(d.report.outcome, Outcome::Supported);
        assert_eq!(step(&d.report.steps, Oracle::Anchor4), Some(Verdict::Pass));
        assert_eq!(step(&d.report.steps, Oracle::McuChecksum), Some(Verdict::Pass));
        assert_eq!(step(&d.report.steps, Oracle::RoundTrip), Some(Verdict::Pass));
        assert_eq!(d.report.steps.last().map(|s| s.oracle), Some(Oracle::RoundTrip));
        assert!(d.report.checks.iter().any(|c| c.kind == CheckKind::McuChecksum));
        assert!(
            !format!("{:?}", d.report).contains(&format!("{key:04X}")),
            "no key in the report"
        );
    }
}

#[test]
fn without_image_oracles_a_decrypt_is_partial_never_supported() {
    let (plain, cipher) = mcu_pair(seed(), 0x1357);
    let d = decrypt(
        &mcu_region(flat(cipher)),
        &dct4(),
        &Candidates::default(),
        &NoImageOracles,
    )
    .unwrap();
    assert_eq!(d.plain, plain);
    // anchor and round trip pass, and still no plaintext-constraining oracle spoke (the swapped codebooks' failure)
    assert!(matches!(&d.report.outcome, Outcome::Partial { missing } if missing[0].what.as_ref() == "DecryptOracle"));
}

#[test]
fn holes_above_the_crypt_start_stay_holes() {
    let (plain, cipher) = mcu_pair(seed() ^ 1, 0x2468);
    let data = flat(cipher);
    // the MCU's 56-byte hole below the crypt start, and a gap well above it
    let ext = |a: u64, b: u64, i: u32| SparseExtent {
        range: a..b,
        src: data.clone(),
        src_off: a,
        seg: i,
    };
    let len = plain.len() as u64;
    let sparse: Source = Arc::new(
        Sparse::new(
            vec![ext(0, 0x2C, 0), ext(0x64, 0x8000, 1), ext(0x9000, len, 2)],
            0xFF,
            len,
        )
        .unwrap(),
    );
    // the checksum covers the gap: build the expected image and let the oracle judge the flattened bytes
    let mut want = plain.clone();
    want[0x2C..0x64].fill(0xFF);
    want[0x8000..0x9000].fill(0xFF);
    let d = decrypt(&mcu_region(sparse), &dct4(), &Candidates::default(), &NoImageOracles).unwrap();
    assert_eq!(
        d.plain, want,
        "fill after decryption: the gap reads 0xFF, not DE(0xFFFF)"
    );
}

#[test]
fn the_plaintext_guard_refuses_a_decrypted_image() {
    let (plain, _) = mcu_pair(seed() ^ 2, 0x0F0F);
    let e = decrypt(
        &mcu_region(flat(plain.clone())),
        &dct4(),
        &Candidates::default(),
        &TestOracles,
    )
    .unwrap_err();
    assert!(matches!(
        e.error,
        Error::Rejected {
            guard: Guard::PlaintextGuard,
            ..
        }
    ));
    assert_eq!(
        e.report.outcome,
        Outcome::Rejected {
            guard: Guard::PlaintextGuard
        }
    );
    assert_eq!(e.report.diagnostics[0].code.to_string(), "CRY0002");
}

#[test]
fn a_file_that_is_not_dct4crypt_is_refused_not_destroyed() {
    // random bytes behind a DCT-4 header: the anchor does not confirm, nothing else proves a key
    let (plain, _) = mcu_pair(seed() ^ 3, 0);
    let mut noise = Rng::seeded(seed() ^ 4).bytes(plain.len());
    noise[..0x84].copy_from_slice(&plain[..0x84]);
    let e = decrypt(&mcu_region(flat(noise)), &dct4(), &Candidates::default(), &TestOracles).unwrap_err();
    let tried = vec![KeyMethod::Anchor4, KeyMethod::Statistical, KeyMethod::User];
    assert!(
        matches!(&e.error, Error::Encrypted { cipher: Some(CipherId::DCT4CRYPT), key: KeyState::NotRecovered { tried: t }, .. } if *t == tried)
    );
    assert!(matches!(e.report.outcome, Outcome::Encrypted { .. }));
}

#[test]
fn swapped_codebooks_never_pass_fm01() {
    // "encrypted" with DE where EN belongs: a transform that round-trips with its own inverse but is not DCT4Crypt
    let (plain, _) = mcu_pair(seed() ^ 5, 0);
    let key = 0x7777u16;
    let de = refc::de_table();
    let mut wrong = plain.clone();
    for o in (0x84..wrong.len()).step_by(2) {
        let pt = u16::from_be_bytes([wrong[o], wrong[o + 1]]);
        let ct = de[usize::from(pt ^ key)] ^ refc::a(BASE + o as u32);
        wrong[o..o + 2].copy_from_slice(&ct.to_be_bytes());
    }
    let e = decrypt(&mcu_region(flat(wrong)), &dct4(), &Candidates::default(), &TestOracles);
    assert!(e.is_err(), "the anchor refuses what the wrong codebook made");
}

#[test]
fn a_key_from_elsewhere_recovers_an_image_whose_anchor_differs_pd16() {
    // the NPE-4 class: the plaintext at +0x84 is not FFFF, so the anchor cannot recover the key
    let mut plain = mcu::image(&McuSpec {
        len: 128 * 1024,
        ..McuSpec::typical(seed() ^ 6)
    });
    plain[0x84..0x8C].copy_from_slice(&[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0]);
    let sum = mcu_checksum(&plain);
    plain[0x26..0x28].copy_from_slice(&sum.to_be_bytes());
    let key = 0x4242u16;
    let encrypt = |plain: &[u8]| {
        let mut cipher = plain.to_vec();
        refc::encrypt(&mut cipher, BASE, key, 0x84, &[]);
        mcu_region(flat(cipher))
    };
    let cand = Candidates {
        user: Some(Key::new(key)),
    };
    // the anchor recovers nothing; the key found after it is proven by the checksum, the anchor's miss not held
    // against it
    let d = decrypt(&encrypt(&plain), &dct4(), &cand, &TestOracles).unwrap();
    assert_eq!(d.plain, plain);
    assert!(matches!(d.report.key, KeyState::Recovered(m) if m != KeyMethod::Anchor4));
    assert_eq!(step(&d.report.steps, Oracle::Anchor4), Some(Verdict::NotApplicable));
    assert_eq!(d.report.outcome, Outcome::Supported);
    // without the checksum's proof the same key is refused and nothing is output
    let mut unsummed = plain.clone();
    unsummed[0x27] ^= 1;
    assert!(decrypt(&encrypt(&unsummed), &dct4(), &cand, &TestOracles).is_err());
}

#[test]
fn a_tiku_region_without_its_window_is_refused() {
    // TIKU decrypts (tests/tiku.rs); an image without the window descriptor at +0x174 is not one
    let t = dispatch(Some(b"TIKU BT2"), &[b"TIKU ALGORITHM"]).0.unwrap();
    let reg = Region {
        src: flat(vec![0x5A; 0x1000]),
        base: 0,
        role: RegionRole::Mcu,
    };
    let e = decrypt(&reg, &t, &Candidates::default(), &TestOracles).unwrap_err();
    assert!(matches!(e.error, Error::InvalidArg { .. }));
    assert_eq!(e.report.cipher, CipherId::TIKU_MCU);
}

#[test]
fn an_mcu_region_must_start_at_the_flash_base() {
    let (_, cipher) = mcu_pair(seed() ^ 10, 0x0101);
    let reg = Region {
        src: flat(cipher),
        base: 0x0180_0000,
        role: RegionRole::Mcu,
    };
    let e = decrypt(&reg, &dct4(), &Candidates::default(), &TestOracles).unwrap_err();
    assert!(matches!(e.error, Error::InvalidArg { .. }));
}
