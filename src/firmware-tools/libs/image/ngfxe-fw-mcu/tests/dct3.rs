// SPDX-License-Identifier: MPL-2.0

//! The DCT-3 image facts (`ngfxe_fw_mcu::dct3`) on images from the testkit's builders, which share no code with the
//! reader: the version block at `0x1FC` and deep in an older image, the fw id, the language pack header, and hostile
//! images (never a panic, never a block that is not there).

use ngfxe_fw_mcu::dct3::{Found, Identity, VERSION_LEN, VERSION_OFFSET, fw_id, identify, ppm_header, version};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::dct3::{mcu_image, version_block};
use proptest::prelude::*;

#[test]
fn the_version_block_and_its_fw_id() {
    let block = version_block("91.23", "01-02-03", "NSE-91");
    let img = mcu_image(0x1_0000, &block, VERSION_OFFSET, 1);
    let v = version(&img).unwrap();
    assert_eq!(
        (
            v.offset,
            v.found,
            v.version.as_str(),
            v.date.as_str(),
            v.product.as_str(),
            v.copyright
        ),
        (VERSION_OFFSET, Found::Fixed, "91.23", "01-02-03", "NSE-91", true)
    );
    assert_eq!(v.window, block);
    // FNV-1a-32 over the 32 bytes, computed here from the published constants
    let want = block
        .iter()
        .fold(0x811C_9DC5u32, |h, &b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    assert_eq!(v.fw_id(), want);
    assert_eq!(fw_id(&block), want);
    assert!(matches!(identify(&img, 0), Some(Identity::Mcu(_))));
}

#[test]
fn an_older_image_holds_its_block_elsewhere() {
    let block = version_block(" 5.31", "08-03-02", "NHE-9");
    let img = mcu_image(0xA_0000, &block, 0x9_B5EC, 2);
    let v = version(&img).unwrap();
    assert_eq!((v.offset, v.found), (0x9_B5EC, Found::Searched));
    assert_eq!((v.version.as_str(), v.normalised().as_str()), ("5.31", "05.31"));
    assert_eq!(v.product, "NHE-9");
    // the same block twice: one answer; a second product: none
    let mut twice = img.clone();
    twice[0x4000..0x4000 + VERSION_LEN].copy_from_slice(&block);
    assert_eq!(version(&twice).unwrap().offset, 0x4000);
    let mut other = img;
    other[0x4000..0x4000 + VERSION_LEN].copy_from_slice(&version_block(" 5.31", "08-03-02", "NHE-10"));
    assert!(version(&other).is_none());
}

#[test]
fn the_older_and_the_tdma_builds_spell_their_blocks_otherwise() {
    // a 1999 build's one-digit version with three decimals, a TDMA build's month name (both measured)
    for (field, date, want) in [("4.100", "13-08-99", "4.100"), ("07.14", "22-Apr-02", "07.14")] {
        let block = version_block(field, date, "NSE-91");
        let img = mcu_image(0x2_0000, &block, 0x1_2340, 5);
        let v = version(&img).unwrap();
        assert_eq!(
            (v.found, v.version.as_str(), v.date.as_str(), v.product.as_str()),
            (Found::Searched, want, date, "NSE-91")
        );
        assert_eq!(v.normalised(), want);
    }
    // not a date: refused
    for date in ["22-apr-02", "22-APR-02", "2-Apr-02"] {
        let img = mcu_image(0x2_0000, &version_block("07.14", date, "NSE-91"), 0x1_2340, 5);
        assert!(version(&img).is_none(), "{date}");
    }
    // a language pack's banner in the TDMA form
    let mut pack = b"PPM\0".to_vec();
    pack.extend_from_slice(&version_block("07.14", "22-Apr-02", "NSE-91"));
    pack.extend_from_slice(&[0xFF; 4]);
    pack.extend_from_slice(b"A\0\xFF\xFF");
    let h = ppm_header(&pack).unwrap();
    assert_eq!(
        (h.version.as_str(), h.date.as_str(), h.letter.as_str()),
        ("07.14", "22-Apr-02", "A")
    );
}

#[test]
fn a_language_pack_header_names_its_letter() {
    let mut r = Rng::seeded(4);
    let banner = version_block("05.84", "13-07-01", "NSM-5");
    // the 36-byte banner: the version block, padded with 0xFF
    let mut pack = b"PPM\0".to_vec();
    pack.extend_from_slice(&banner);
    pack.extend_from_slice(&[0xFF; 4]);
    pack.extend_from_slice(b"B\0\xFF\xFF");
    pack.extend(r.bytes(0x400));
    let h = ppm_header(&pack).unwrap();
    assert_eq!(
        (
            h.version.as_str(),
            h.date.as_str(),
            h.product.as_str(),
            h.letter.as_str()
        ),
        ("05.84", "13-07-01", "NSM-5", "B")
    );
    // at its base inside a flash image
    let mut flash = vec![0xFFu8; 0x1000];
    flash.extend(&pack);
    assert!(matches!(
        identify(&flash, 0x1000),
        Some(Identity::Ppm { offset: 0x1000, .. })
    ));
    assert!(identify(&flash, 0x800).is_none());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn random_images_never_panic_and_never_invent_a_block(
        seed in any::<u64>(),
        len in 0usize..0x3000,
        at in any::<usize>(),
        flips in prop::collection::vec((0usize..VERSION_LEN, any::<u8>()), 0..4),
    ) {
        let mut img = Rng::seeded(seed).bytes(len);
        let mut block = version_block("91.23", "01-02-03", "NSE-91");
        for (i, x) in flips {
            block[i] ^= x;
        }
        if len >= VERSION_LEN {
            let at = at % (len - VERSION_LEN + 1);
            img[at..at + VERSION_LEN].copy_from_slice(&block);
        }
        if let Some(v) = version(&img) {
            prop_assert!(img[v.offset..].starts_with(b"V "));
            prop_assert!(v.date.len() == 8 || v.date.len() == 9);
        }
        let _ = ppm_header(&img);
        let _ = identify(&img, at % (len + 1));
    }
}
