// SPDX-License-Identifier: MPL-2.0

//! The entry rule, the MCU span, the header and the checksum on synthetic images (`ngfxe_testkit::synth::mcu`, built
//! from the documented layouts, never cut from firmware), with the checksum's expected values (its synthetic tier; its
//! corpus tier is `corpus.rs`), and the derivation from an image before a machine is built.

use ngfxe_fw_mcu::checksum::{ChecksumError, ChecksumVerdict, mcu_checksum};
use ngfxe_fw_mcu::entry::{EntryError, EntryRule, decode_branch, entry_decode, entry_word};
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_mcu::ident::IdentError;
use ngfxe_fw_mcu::span::{SpanSource, mcu_bytes, mcu_span};
use ngfxe_fw_mcu::{DCT4_LINK_BASE, image_facts};
use ngfxe_testkit::reference;
use ngfxe_testkit::synth::mcu::{BASE, EndPtr, McuSpec, StoredSum, image};

#[test]
fn the_entry_rule() {
    // [C] rh20-04.08: word 0xEA023FBE -> 0x01090000; RH-19: 0xEA016BFE -> 0x0105B100
    assert_eq!(decode_branch(0xEA02_3FBE, 0x0100_0108), Some(0x0109_0000));
    assert_eq!(decode_branch(0xEA01_6BFE, 0x0100_0108), Some(0x0105_B100));
    // a backward branch sign-extends
    assert_eq!(decode_branch(0xEAFF_FFFE, 0x0100_0108), Some(0x0100_0100));
    // the ciphertext control's word at 0x01000100 is no branch [C]
    assert_eq!(decode_branch(0x7EAD_1BB6, 0x0100_0108), None);
    let img = image(&McuSpec::typical(1));
    assert_eq!(entry_decode(&img, BASE, EntryRule::DCT4), Ok(BASE + 0x1_0000));
    assert_eq!(entry_word(&img, BASE, EntryRule::DCT4).map(|w| w >> 24), Ok(0xEA));
    assert_eq!(
        entry_decode(&img[..0x103], BASE, EntryRule::DCT4),
        Err(EntryError::Short),
        "the image ends before the word"
    );
    assert_eq!(
        entry_decode(&img, 0x0200_0000, EntryRule::DCT4),
        Err(EntryError::BelowBase)
    );
    let mut cipher = img.clone();
    cipher[0x100..0x104].copy_from_slice(&0x7EAD_1BB6u32.to_be_bytes());
    assert_eq!(
        entry_decode(&cipher, BASE, EntryRule::DCT4),
        Err(EntryError::NotBranch { word: 0x7EAD_1BB6 })
    );
}

#[test]
fn the_span_rule_of_dieimg() {
    let img = image(&McuSpec::typical(2));
    let n = img.len() as u32;
    // a valid end pointer: the span is the file
    let s = mcu_span(&img, BASE);
    assert_eq!((s.bytes, s.source), (n, SpanSource::EndPointer));
    // a die: the same MCU inside 16 MiB of 0xFF keeps its span
    let mut die = vec![0xFFu8; 16 << 20];
    die[..img.len()].copy_from_slice(&img);
    assert_eq!(mcu_span(&die, BASE).bytes, n);
    // the launcher reads only the header: 0x100 bytes and the file's size
    assert_eq!(mcu_bytes(&die[..0x100], BASE, 16 << 20).bytes, n);
    // no usable end pointer: everything loaded is firmware
    for end in [EndPtr::Constant, EndPtr::Unset] {
        let img = image(&McuSpec {
            end_ptr: end,
            ..McuSpec::typical(3)
        });
        let s = mcu_span(&img, BASE);
        assert_eq!((s.bytes, s.source), (img.len() as u32, SpanSource::Loaded), "{end:?}");
    }
    // under 0x100 bytes loaded: all of it
    assert_eq!(mcu_bytes(&img[..0x80], BASE, 0x80).bytes, 0x80);
    // an end pointer below the base, or at or past what was loaded
    let mut odd = img.clone();
    odd[0xFC..0x100].copy_from_slice(&(BASE - 1).to_be_bytes());
    assert_eq!(mcu_span(&odd, BASE).source, SpanSource::Loaded);
    odd[0xFC..0x100].copy_from_slice(&(BASE + n).to_be_bytes());
    assert_eq!(mcu_span(&odd, BASE).source, SpanSource::Loaded);
    odd[0xFC..0x100].copy_from_slice(&(BASE + n - 1).to_be_bytes());
    assert_eq!(mcu_span(&odd, BASE).bytes, n);
}

#[test]
fn the_header_fields() {
    let spec = McuSpec {
        ppm_window: (0x0155_0000, 0x0180_0000),
        ..McuSpec::typical(4)
    };
    let img = image(&spec);
    let h = McuHeader::parse(&img).unwrap();
    assert_eq!(h.magic, [0xAD, 0x7E, 0xB6, 0x1A]);
    assert_eq!(h.f81f, 0xF81F);
    assert!(h.has_peak());
    assert!(h.anchor_is_plain());
    assert_eq!(h.ppm_base(), 0x0155_0000);
    assert_eq!(h.range1, (0x0155_0000, 0x0180_0000));
    assert_eq!(h.anchor2, 0xFFFF_FFFF);
    assert!(h.end_pointer_is_last_byte(BASE, img.len() as u32));
    assert!(!h.end_pointer_is_last_byte(BASE, img.len() as u32 + 2));
    assert_eq!(h.stored_checksum, reference::mcu_checksum(&img));
    assert_eq!(McuHeader::parse(&img[..0x103]), None);
}

/// What the header reads in the clear: range 1 alone, its end inclusive when it ends in `FFFF`, none from `FFFFFFFF`.
#[test]
fn the_range_read_in_the_clear() {
    let clear = |window: (u32, u32), at: u32| {
        let img = image(&McuSpec {
            ppm_window: window,
            ..McuSpec::typical(4)
        });
        McuHeader::parse(&img).unwrap().reads_clear(at)
    };
    // the window's own base and what lies above it, up to the end
    let w = (0x0180_0000, 0x0200_0000);
    assert!(clear(w, 0x0180_0000) && clear(w, 0x01A4_0000) && clear(w, 0x01FF_FFFE));
    assert!(!clear(w, 0x017F_FFFE) && !clear(w, 0x0200_0000));
    // a pack laid below the range is enciphered as the image is
    assert!(!clear((0x0167_0000, 0x0180_0000), 0x0158_0000));
    // an end of FFFF is the range's last byte
    assert!(clear((0x0180_0000, 0x0180_FFFF), 0x0180_FFFF) && !clear((0x0180_0000, 0x0180_FFFF), 0x0181_0000));
    // no range
    assert!(!clear((0xFFFF_FFFF, 0xFFFF_FFFF), 0xFFFF_FFFF) && !clear((0xFFFF_FFFF, 0xFFFF_FFFF), 0x0180_0000));
    assert!(!clear((0x0180_0000, 0), 0x0180_0000));
}

/// The checksum's synthetic tier: the closed interval, the half-open trap, the guards.
#[test]
fn the_checksum() {
    let img = image(&McuSpec::typical(5));
    let c = mcu_checksum(&img, BASE).unwrap();
    assert_eq!(c.verdict, ChecksumVerdict::Match);
    assert_eq!(c.computed, c.stored);
    assert_eq!(
        c.range,
        (0x100, img.len() as u32 - 1),
        "the CLOSED interval [0x100, last]"
    );
    assert_eq!(
        c.computed,
        reference::mcu_checksum(&img),
        "the naive byte-pair loop agrees"
    );

    // the half-open reading drops exactly the final halfword, and agrees only when it is zero
    let last = u16::from_be_bytes([img[img.len() - 2], img[img.len() - 1]]);
    let open = ngfxe_digest::sum::be16_sum(&img[0x100..img.len() - 2]);
    assert_eq!(open.wrapping_add(last), c.computed);
    assert_eq!(open == c.stored, last == 0);

    // a single-byte corruption is caught
    let mut bad = img.clone();
    bad[0x400] ^= 0x01;
    let c = mcu_checksum(&bad, BASE).unwrap();
    assert_eq!(c.verdict, ChecksumVerdict::Mismatch);
    assert_ne!(c.computed, c.stored);

    // +0x26 lies below 0x100: changing it does not change the sum
    let mut other = img.clone();
    other[0x26..0x28].copy_from_slice(&0xDEADu16.to_be_bytes());
    assert_eq!(
        mcu_checksum(&other, BASE).unwrap().computed,
        reference::mcu_checksum(&img)
    );

    // a wrong stored value, and an unprogrammed FFFF
    let wrong = image(&McuSpec {
        stored_sum: StoredSum::Wrong,
        ..McuSpec::typical(6)
    });
    assert_eq!(mcu_checksum(&wrong, BASE).unwrap().verdict, ChecksumVerdict::Mismatch);
    let unset = image(&McuSpec {
        stored_sum: StoredSum::Unprogrammed,
        ..McuSpec::typical(7)
    });
    assert_eq!(
        mcu_checksum(&unset, BASE).unwrap().verdict,
        ChecksumVerdict::NotProgrammed
    );

    // a padded dump: the end pointer still names the MCU's last byte (the reference checksum warns and verifies)
    let mut padded = img.clone();
    padded.extend(std::iter::repeat_n(0xFF, 4096));
    let c = mcu_checksum(&padded, BASE).unwrap();
    assert_eq!(
        (c.verdict, c.span.source),
        (ChecksumVerdict::Match, SpanSource::EndPointer)
    );
}

/// The 17 archive builds with no end pointer at `+0xFC` (`0x0299C6B2` in 13, `FFFFFFFF` in 4): the reference checksum
/// rejects them (the repository's `tests/golden/python-defects.md`); the rule takes the image length and they verify.
#[test]
fn builds_without_an_end_pointer_verify_on_the_image_length() {
    for end in [EndPtr::Constant, EndPtr::Unset] {
        let img = image(&McuSpec {
            end_ptr: end,
            ..McuSpec::typical(8)
        });
        let c = mcu_checksum(&img, BASE).unwrap();
        assert_eq!(c.verdict, ChecksumVerdict::Match, "{end:?}");
        assert_eq!(c.span.source, SpanSource::Loaded);
        assert_eq!(c.range.1, img.len() as u32 - 1);
    }
}

#[test]
fn the_checksum_guards() {
    // the real RH-12 value at 0x01000100 [C]: ciphertext must not yield a number
    let mut cipher = image(&McuSpec::typical(9));
    cipher[0x100..0x104].copy_from_slice(&0x7EAD_1BB6u32.to_be_bytes());
    assert_eq!(
        mcu_checksum(&cipher, BASE),
        Err(ChecksumError::NotDecrypted { word: 0x7EAD_1BB6 })
    );
    // a truncated file
    assert_eq!(
        mcu_checksum(&[0u8; 0x40], BASE),
        Err(ChecksumError::TooSmall { len: 0x40 })
    );
    // an odd span cannot come from a valid container
    let mut odd = image(&McuSpec::typical(10));
    odd.push(0xFF);
    let end = BASE + odd.len() as u32 - 1;
    odd[0xFC..0x100].copy_from_slice(&end.to_be_bytes());
    assert!(matches!(mcu_checksum(&odd, BASE), Err(ChecksumError::OddSpan { .. })));
}

#[test]
fn the_entry_only_derivation() {
    let banner = "V 01.02\n03-04-05\nZZ-1\n(c) Test";
    let img = image(&McuSpec {
        banner: Some((0x2000, banner.into())),
        ..McuSpec::typical(11)
    });
    let f = image_facts(&img);
    assert_eq!(f.loaded, img.len() as u32);
    assert_eq!(f.span.bytes, img.len() as u32);
    let id = f.identity.as_ref().unwrap();
    assert_eq!(
        (id.va, id.version.as_str(), id.date.as_str(), id.product.as_str()),
        (DCT4_LINK_BASE + 0x2004, "01.02", "03-04-05", "ZZ-1")
    );
    assert_eq!(f.entry, Ok(BASE + 0x1_0000));
    assert!(f.entry_word.is_some());
    assert_eq!(f.ppm_base, Some(0x0180_0000));

    // a die: a second banner past the MCU span (the PPM window's) never decides
    let mut die = vec![0xFFu8; 16 << 20];
    die[..img.len()].copy_from_slice(&img);
    let ppm = b"PPM\0V 09.09\n01-01-01\nXX-9\n";
    die[0x80_0000..0x80_0000 + ppm.len()].copy_from_slice(ppm);
    let f = image_facts(&die);
    assert_eq!(f.span.bytes, img.len() as u32);
    assert_eq!(f.identity.as_ref().unwrap().product, "ZZ-1");
    assert_eq!(f.mcu_ref_len(&die), img.len());

    // ciphertext: no identity, the word read, no entry
    let mut cipher = img.clone();
    cipher[0x100..0x104].copy_from_slice(&0x7EAD_1BB6u32.to_be_bytes());
    cipher[0x2004] = b'W';
    let f = image_facts(&cipher);
    assert_eq!(f.identity, Err(IdentError::NotFound));
    assert_eq!(f.entry_word, Some(0x7EAD_1BB6));
    assert_eq!(f.entry, Err(EntryError::NotBranch { word: 0x7EAD_1BB6 }));
}

/// A tiny extension so the test can name the span slice's length.
trait McuLen {
    fn mcu_ref_len(&self, stage: &[u8]) -> usize;
}

impl McuLen for ngfxe_fw_mcu::ImageFacts {
    fn mcu_ref_len(&self, stage: &[u8]) -> usize {
        self.mcu(stage).len()
    }
}
