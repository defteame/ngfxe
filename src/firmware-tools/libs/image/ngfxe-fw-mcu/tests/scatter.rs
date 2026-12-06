// SPDX-License-Identifier: MPL-2.0

//! The RW record with its fixtures and expected values: exactly-one-or-refuse, the half-open ends of the
//! RAM ↔ flash translation over it (`support/translate.rs`), every near miss the scan must reject, and the reference
//! build's geometry. Every byte scanned is written here; the corpus leg is `corpus.rs`.

use ngfxe_fw_mcu::scatter::{self, LEN_MAX, LEN_MIN, MAX_HITS, REC_SIZE, RW_DST, ScatterError};

#[path = "support/translate.rs"]
mod translate;

use translate::{flash_in_range, flash_to_ram, ram_in_range, ram_to_flash};

const FB: u32 = 0x0100_0000;

/// One 12-byte record, big-endian, written longhand.
fn put_rec(img: &mut [u8], off: usize, src: u32, dst: u32, size: u32) {
    for (i, w) in [src, dst, size].into_iter().enumerate() {
        img[off + i * 4..off + i * 4 + 4].copy_from_slice(&w.to_be_bytes());
    }
}

const MINI_SIZE: usize = 0x400;
const MINI_REC_OFF: usize = 0x058;
const MINI_SRC_OFF: u32 = 0x180;
const MINI_LEN: u32 = 0x1000;

/// Fixture 1: the miniature with one good record and eight decoys.
fn build_mini() -> Vec<u8> {
    let mut img = vec![0u8; MINI_SIZE];
    put_rec(&mut img, 0x040, 0, RW_DST, 0); // leading zero record
    put_rec(&mut img, 0x04C, 0, RW_DST, 0); // ditto
    put_rec(&mut img, MINI_REC_OFF, FB + MINI_SRC_OFF, RW_DST, MINI_LEN); // <<<
    put_rec(&mut img, 0x064, FB + 0x200, 0x0300_0000, 0x0F28); // the SRAM copy
    put_rec(&mut img, 0x070, 0x0000_0004, RW_DST, MINI_LEN); // src below the image
    put_rec(&mut img, 0x07C, 0x0601_0000, RW_DST, MINI_LEN); // src past the end / MMIO
    put_rec(&mut img, 0x088, FB + MINI_SRC_OFF, RW_DST, LEN_MIN - 4); // just under the window
    put_rec(&mut img, 0x094, FB + MINI_SRC_OFF, RW_DST, LEN_MAX + 4); // just over the window
    put_rec(&mut img, 0x0A2, FB + MINI_SRC_OFF, RW_DST, MINI_LEN); // 2-byte misaligned
    for (i, b) in img.iter_mut().enumerate().skip(MINI_SRC_OFF as usize) {
        *b = (i & 0xFF) as u8; // payload, not zeros
    }
    img
}

#[test]
fn mini() {
    let mut img = build_mini();
    let scan = scatter::scan(&img, FB).unwrap();
    assert_eq!(scan.count, 1);
    assert!(!scan.truncated);
    assert_eq!(scan.flash_base, FB);
    assert_eq!(scan.image_size, MINI_SIZE as u32);

    let rec = scatter::resolve(&img, FB).unwrap();
    assert_eq!(rec.va, FB + MINI_REC_OFF as u32);
    assert_eq!(rec.src, FB + MINI_SRC_OFF);
    assert_eq!(rec.dst, RW_DST);
    assert_eq!(rec.size, MINI_LEN);

    // the size window's ends are inclusive: 0x800 <= len <= 0x40000
    for edge in [LEN_MIN, LEN_MAX] {
        put_rec(&mut img, MINI_REC_OFF, FB + MINI_SRC_OFF, RW_DST, edge);
        assert_eq!(scatter::resolve(&img, FB).unwrap().size, edge);
    }
    img = build_mini();

    // src at each end of the image: the first byte is in, one past the last byte is out
    put_rec(&mut img, MINI_REC_OFF, FB, RW_DST, MINI_LEN);
    assert!(scatter::resolve(&img, FB).is_ok());
    put_rec(&mut img, MINI_REC_OFF, FB + MINI_SIZE as u32, RW_DST, MINI_LEN);
    assert_eq!(scatter::resolve(&img, FB), Err(ScatterError::NotOne { count: 0 }));
}

#[test]
fn refusal() {
    // two records: refused, not a guess
    let mut img = build_mini();
    put_rec(&mut img, 0x0B0, FB + 0x1C0, RW_DST, MINI_LEN);
    assert_eq!(scatter::scan(&img, FB).unwrap().count, 2);
    assert_eq!(scatter::resolve(&img, FB), Err(ScatterError::NotOne { count: 2 }));

    // no record at all: the same refusal, a different count
    let zeros = [0u8; 64];
    assert_eq!(scatter::scan(&zeros, FB).unwrap().count, 0);
    assert_eq!(scatter::resolve(&zeros, FB), Err(ScatterError::NotOne { count: 0 }));

    // short and empty buffers must not read past the end
    let tiny = [0xFFu8; 8];
    assert_eq!(scatter::scan(&tiny, FB).unwrap().count, 0);
    assert_eq!(scatter::scan(&tiny[..0], FB).unwrap().count, 0);
    // exactly one record long: the loop runs once; src is now outside a 12-byte image
    let img = build_mini();
    assert_eq!(
        scatter::scan(&img[MINI_REC_OFF..MINI_REC_OFF + REC_SIZE], FB)
            .unwrap()
            .count,
        0
    );
}

#[test]
fn truncation_reports_the_true_total() {
    let mut img = vec![0u8; MINI_SIZE];
    let n = MAX_HITS + 3;
    for i in 0..n {
        put_rec(&mut img, i * REC_SIZE, FB + MINI_SRC_OFF, RW_DST, MINI_LEN);
    }
    let scan = scatter::scan(&img, FB).unwrap();
    assert_eq!(scan.count as usize, n, "the total, not the cap");
    assert!(scan.truncated);
    assert_eq!(scan.hits.len(), MAX_HITS);
    assert_eq!(scan.hits[MAX_HITS - 1].va, FB + ((MAX_HITS - 1) * REC_SIZE) as u32);
}

#[test]
fn big_endian_only() {
    // byte-swap every word: 0x00000200 becomes 0x00020000, not a legal dst, so nothing is found
    let mut img = build_mini();
    for w in img.chunks_exact_mut(4) {
        w.reverse();
    }
    assert_eq!(scatter::scan(&img, FB).unwrap().count, 0);
}

// Fixture 2: the reference build's geometry (its measured numbers are the fixture's input)
const REF_IMAGE_SIZE: usize = 0x006F_1000;
const REF_REC_OFF: usize = 0x006E_27D8;
const REF_SRC: u32 = 0x016E_29B4;
const REF_LEN: u32 = 0x0000_DBB0;

#[test]
fn reference_geometry_and_the_round_trip() {
    let mut img = vec![0u8; REF_IMAGE_SIZE];
    // the three all-zero records __scatterload skips, the RW record, the two size-0 declarations and the SRAM copy
    put_rec(&mut img, REF_REC_OFF - 3 * 12, 0, 0, 0);
    put_rec(&mut img, REF_REC_OFF - 2 * 12, 0, 0, 0);
    put_rec(&mut img, REF_REC_OFF - 12, 0, 0, 0);
    put_rec(&mut img, REF_REC_OFF, REF_SRC, RW_DST, REF_LEN);
    put_rec(&mut img, REF_REC_OFF + 12, 0x016F_0564, 0x0006_38D0, 0);
    put_rec(&mut img, REF_REC_OFF + 2 * 12, 0x016F_0564, 0x0300_0000, 0x0F28);

    let rec = scatter::resolve(&img, FB).unwrap();
    assert_eq!(rec.va, FB + REF_REC_OFF as u32);
    assert_eq!(rec.src, REF_SRC);
    assert_eq!(rec.size, REF_LEN);

    // ram_to_flash(0x24F8) is where the corpus run found the `delay` prologue
    let flash = ram_to_flash(&rec, 0x24F8).unwrap();
    assert_eq!(flash, REF_SRC + 0x24F8 - RW_DST);
    assert_eq!(flash, 0x016E_4CAC);
    assert_eq!(flash_to_ram(&rec, flash), Some(0x24F8));

    // round-trip every 64th byte, both directions
    for off in (0..rec.size).step_by(64) {
        let f = ram_to_flash(&rec, rec.dst + off).unwrap();
        assert_eq!(f, rec.src + off);
        assert_eq!(flash_to_ram(&rec, f), Some(rec.dst + off));
    }

    // both ends, and one past both ends
    assert_eq!(ram_to_flash(&rec, rec.dst), Some(rec.src));
    assert_eq!(ram_to_flash(&rec, rec.dst + rec.size - 1), Some(rec.src + rec.size - 1));
    assert_eq!(ram_to_flash(&rec, rec.dst + rec.size), None);
    assert_eq!(ram_to_flash(&rec, rec.dst - 1), None);
    assert_eq!(flash_to_ram(&rec, rec.src + rec.size), None);
    assert_eq!(flash_to_ram(&rec, rec.src - 1), None);
    // 0 and 0xFFFFFFFF: what a subtraction-before-compare range test gets wrong
    assert_eq!(ram_to_flash(&rec, 0), None);
    assert_eq!(ram_to_flash(&rec, 0xFFFF_FFFF), None);
    assert_eq!(flash_to_ram(&rec, 0), None);
    assert_eq!(flash_to_ram(&rec, 0xFFFF_FFFF), None);

    assert!(!ram_in_range(&rec, rec.dst - 1));
    assert!(ram_in_range(&rec, rec.dst));
    assert!(!flash_in_range(&rec, rec.src + rec.size));
    assert!(flash_in_range(&rec, rec.src));
}
