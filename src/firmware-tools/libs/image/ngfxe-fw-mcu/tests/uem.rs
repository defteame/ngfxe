// SPDX-License-Identifier: MPL-2.0

//! The UEM table locator on synthetic images: the load decode, the bound check, the power-on walk, both row layouts and
//! every refusal. Every byte is written here (Thumb encodings from the ARM ARM); the landmarks' results are given, as
//! `locate_resolved` takes them (the resolution itself, over the corpus and the dies, is `corpus.rs`).

use ngfxe_fw_mcu::sig::{DCT4, DCT4_UEM, Kind, SigResult, SigSet, Status};
use ngfxe_fw_mcu::uem::{self, BootEntry, LDR_BITS_BYTE, LDR_BITS_WORD, LDR_BOOT, Layout, UemError, pack_row};

const BASE: u32 = 0x0100_0000;

/// Where the synthetic image puts things (offsets from `BASE`).
const CMP_AT: usize = 0x100;
const BITS_LDR_AT: usize = 0x110;
const BOOT_LDR_AT: usize = 0x120;
const BITS_LIT_AT: usize = 0x200;
const BOOT_LIT_AT: usize = 0x204;
const ROWS_AT: usize = 0x300;
const BOOT_AT: usize = 0x3A0;

fn put16(img: &mut [u8], off: usize, v: u16) {
    img[off..off + 2].copy_from_slice(&v.to_be_bytes());
}

fn put32(img: &mut [u8], off: usize, v: u32) {
    img[off..off + 4].copy_from_slice(&v.to_be_bytes());
}

/// Thumb `LDR Rd,[PC,#imm8×4]` at `at` loading the word at `lit`.
fn ldr_lit(rd: u16, at: usize, lit: usize) -> u16 {
    let pc = (at + 4) & !3;
    assert!(lit >= pc && (lit - pc).is_multiple_of(4) && (lit - pc) / 4 < 256);
    0x4800 | (rd << 8) | ((lit - pc) / 4) as u16
}

/// Thumb `BCC` at `at` to `to`.
fn bcc(at: usize, to: usize) -> u16 {
    let off = (to as i64 - (at as i64 + 4)) / 2;
    0xD300 | (off as i8 as u8 as u16)
}

/// A synthetic word-layout build: `cmp r5,#bound; bcc load` before the `uem_bits[]` load (when `bound` is given),
/// `rows` at `ROWS_AT`, the power-on table at `BOOT_AT`.
fn image(bound: Option<u8>, rows: &[[u8; 4]], boot: &[(u32, u16)]) -> Vec<u8> {
    let mut img = vec![0u8; 0x800];
    for off in (0..0x200).step_by(2) {
        put16(&mut img, off, 0x46C0); // mov r8,r8: filler that is none of the instructions looked for
    }
    if let Some(n) = bound {
        put16(&mut img, CMP_AT, 0x2D00 | u16::from(n)); // cmp r5,#n
        put16(&mut img, CMP_AT + 2, bcc(CMP_AT + 2, BITS_LDR_AT));
    }
    put16(&mut img, BITS_LDR_AT, ldr_lit(1, BITS_LDR_AT, BITS_LIT_AT));
    put16(&mut img, BOOT_LDR_AT, ldr_lit(5, BOOT_LDR_AT, BOOT_LIT_AT));
    put32(&mut img, BITS_LIT_AT, BASE + ROWS_AT as u32);
    put32(&mut img, BOOT_LIT_AT, BASE + BOOT_AT as u32);
    for (i, r) in rows.iter().enumerate() {
        img[ROWS_AT + 4 * i..ROWS_AT + 4 * i + 4].copy_from_slice(r);
    }
    for (i, (d, v)) in boot.iter().enumerate() {
        put32(&mut img, BOOT_AT + 8 * i, *d);
        put16(&mut img, BOOT_AT + 8 * i + 4, *v);
    }
    img
}

fn resolved(off: usize) -> SigResult {
    SigResult {
        status: Status::Resolved,
        variant: 0,
        nvalues: 1,
        hits: 1,
        value: BASE + off as u32,
    }
}

fn miss() -> SigResult {
    SigResult {
        status: Status::Miss,
        variant: 0,
        nvalues: 0,
        hits: 0,
        value: 0,
    }
}

/// 37 synthetic rows, `{width − 1, access class, shadow slot, register}`, all in range.
fn rows37() -> Vec<[u8; 4]> {
    (0..37u8).map(|i| [i % 16, i % 5, i % 20, i]).collect()
}

const BOOT: [(u32, u16); 3] = [(0x0009_00FF, 0), (0x0012_003F, 0x20), (0x0024_00FF, 0x38)];

#[test]
fn word_rows_with_the_bound() {
    let rows = rows37();
    let words: Vec<u32> = rows.iter().map(|r| u32::from_be_bytes(*r)).collect();
    let mut img = image(Some(37), &[], &BOOT);
    for (i, w) in words.iter().enumerate() {
        put32(&mut img, ROWS_AT + 4 * i, *w);
    }
    let t = uem::locate_resolved(&img, BASE, resolved(BITS_LDR_AT), miss(), resolved(BOOT_LDR_AT)).unwrap();
    assert_eq!(t.layout, Layout::Word);
    assert_eq!(t.bits_ldr, BASE + BITS_LDR_AT as u32);
    assert_eq!(t.bits_va, BASE + ROWS_AT as u32);
    assert_eq!(t.bound, Some(37));
    assert_eq!(t.bits, words, "word rows are returned as stored");
    assert_eq!(t.boot_ldr, BASE + BOOT_LDR_AT as u32);
    assert_eq!(t.boot_va, BASE + BOOT_AT as u32);
    assert_eq!(t.boot, BOOT.map(|(descriptor, value)| BootEntry { descriptor, value }));
}

#[test]
fn byte_rows_are_packed() {
    let rows = rows37();
    let t = uem::locate_resolved(
        &image(Some(37), &rows, &BOOT),
        BASE,
        miss(),
        resolved(BITS_LDR_AT),
        resolved(BOOT_LDR_AT),
    )
    .unwrap();
    assert_eq!(t.layout, Layout::Byte);
    for (r, w) in rows.iter().zip(&t.bits) {
        assert_eq!(
            *w,
            (u32::from(r[0]) << 27) | (u32::from(r[1]) << 24) | (u32::from(r[2]) << 19) | (u32::from(r[3]) << 13)
        );
    }
}

#[test]
fn pack_row_is_the_word_form() {
    // cbus[0x1F], the row the UEM trial names: 16 bits, read-only, wire register 0x1F
    assert_eq!(pack_row([15, 1, 0, 0x1F]), Some(0x7903_E000));
    assert_eq!(pack_row([0, 0, 0, 0]), Some(0));
    assert_eq!(pack_row([31, 7, 31, 63]), Some(0xFFFF_E000));
    for wide in [[32, 0, 0, 0], [0, 8, 0, 0], [0, 0, 32, 0], [0, 0, 0, 64]] {
        assert_eq!(pack_row(wide), None, "{wide:?}");
    }
}

#[test]
fn without_a_bound_the_rows_are_the_ones_the_table_indexes() {
    let t = uem::locate_resolved(
        &image(None, &rows37(), &BOOT),
        BASE,
        miss(),
        resolved(BITS_LDR_AT),
        resolved(BOOT_LDR_AT),
    )
    .unwrap();
    assert_eq!(t.bound, None);
    assert_eq!(t.bits.len(), 0x25, "the highest index, 0x24, and every row below it");

    // an empty power-on table indexes nothing
    let t = uem::locate_resolved(
        &image(None, &rows37(), &[]),
        BASE,
        miss(),
        resolved(BITS_LDR_AT),
        resolved(BOOT_LDR_AT),
    )
    .unwrap();
    assert!(t.bits.is_empty() && t.boot.is_empty());
}

#[test]
fn the_bound_is_the_check_that_branches_to_the_load() {
    let locate = |img: &[u8]| {
        // word rows: any bound reads (the byte form would refuse the power-on table read as rows past 37)
        uem::locate_resolved(img, BASE, resolved(BITS_LDR_AT), miss(), resolved(BOOT_LDR_AT))
            .unwrap()
            .bound
    };
    // 8 bytes before the load, the release-candidate shape: cmp; bcc over an assert call
    let mut img = image(None, &rows37(), &BOOT);
    put16(&mut img, BITS_LDR_AT - 8, 0x2D25);
    put16(&mut img, BITS_LDR_AT - 6, bcc(BITS_LDR_AT - 6, BITS_LDR_AT));
    assert_eq!(locate(&img), Some(37));
    // a compare whose branch goes elsewhere is not the bound
    let mut img = image(None, &rows37(), &BOOT);
    put16(&mut img, BITS_LDR_AT - 8, 0x2D25);
    put16(&mut img, BITS_LDR_AT - 6, bcc(BITS_LDR_AT - 6, BITS_LDR_AT + 2));
    assert_eq!(locate(&img), None);
    // nor one farther back than BOUND_REACH
    let mut img = image(None, &rows37(), &BOOT);
    let far = BITS_LDR_AT - uem::BOUND_REACH as usize - 2;
    put16(&mut img, far, 0x2D25);
    put16(&mut img, far + 2, 0xE000); // not a bcc anyway; the reach alone must stop the search
    assert_eq!(locate(&img), None);
    // any register's compare counts; the nearest wins
    let mut img = image(Some(37), &rows37(), &BOOT);
    put16(&mut img, BITS_LDR_AT - 4, 0x2842); // cmp r0,#66
    put16(&mut img, BITS_LDR_AT - 2, bcc(BITS_LDR_AT - 2, BITS_LDR_AT));
    assert_eq!(locate(&img), Some(66));
}

#[test]
fn an_index_past_the_bound_is_refused() {
    let r = uem::locate_resolved(
        &image(Some(0x20), &rows37(), &BOOT),
        BASE,
        miss(),
        resolved(BITS_LDR_AT),
        resolved(BOOT_LDR_AT),
    );
    assert_eq!(
        r,
        Err(UemError::IndexPastBound {
            descriptor: 0x0024_00FF,
            bound: 0x20
        })
    );
}

#[test]
fn refusals() {
    let img = image(Some(37), &rows37(), &BOOT);
    let ambiguous = SigResult {
        status: Status::Ambiguous,
        nvalues: 2,
        hits: 2,
        ..miss()
    };
    let go = |w, b, t| uem::locate_resolved(&img, BASE, w, b, t);
    assert_eq!(
        go(resolved(BITS_LDR_AT), resolved(BITS_LDR_AT), resolved(BOOT_LDR_AT)),
        Err(UemError::BothLayouts)
    );
    assert_eq!(
        go(miss(), ambiguous, resolved(BOOT_LDR_AT)),
        Err(UemError::NoBitsLoad {
            word: Status::Miss,
            byte: Status::Ambiguous
        })
    );
    assert_eq!(
        go(resolved(BITS_LDR_AT), miss(), ambiguous),
        Err(UemError::NoBootLoad {
            status: Status::Ambiguous
        })
    );
    // a resolved address that holds no PC-relative load
    assert_eq!(
        go(resolved(CMP_AT), miss(), resolved(BOOT_LDR_AT)),
        Err(UemError::NotLiteralLoad {
            va: BASE + CMP_AT as u32
        })
    );
    // a load past the image's end, and a table address outside it
    assert_eq!(
        go(resolved(0x7FF), miss(), resolved(BOOT_LDR_AT)),
        Err(UemError::Outside { va: BASE + 0x7FF })
    );
    let mut img2 = img.clone();
    put32(&mut img2, BITS_LIT_AT, 0x0200_0000);
    assert_eq!(
        uem::locate_resolved(&img2, BASE, resolved(BITS_LDR_AT), miss(), resolved(BOOT_LDR_AT)),
        Err(UemError::Outside { va: 0x0200_0000 })
    );
    // an address below the image
    let low = SigResult {
        value: BASE - 2,
        ..resolved(0)
    };
    assert_eq!(
        go(low, miss(), resolved(BOOT_LDR_AT)),
        Err(UemError::Outside { va: BASE - 2 })
    );
}

#[test]
fn an_unterminated_power_on_table_is_refused() {
    let mut img = image(Some(37), &rows37(), &[]);
    for i in 0..uem::BOOT_MAX {
        put32(&mut img, BOOT_AT + 8 * i - 0x100, 0x0001_00FF); // no zero descriptor within BOOT_MAX entries
    }
    put32(&mut img, BOOT_LIT_AT, BASE + BOOT_AT as u32 - 0x100);
    // the rows overlap the table here; the walk refuses before they are read
    let r = uem::locate_resolved(&img, BASE, resolved(BITS_LDR_AT), miss(), resolved(BOOT_LDR_AT));
    assert_eq!(
        r,
        Err(UemError::Unterminated {
            va: BASE + BOOT_AT as u32 - 0x100
        })
    );
}

#[test]
fn a_byte_row_too_wide_is_refused() {
    let mut rows = rows37();
    rows[5] = [32, 0, 0, 0];
    let r = uem::locate_resolved(
        &image(Some(37), &rows, &BOOT),
        BASE,
        miss(),
        resolved(BITS_LDR_AT),
        resolved(BOOT_LDR_AT),
    );
    assert_eq!(
        r,
        Err(UemError::RowRange {
            index: 5,
            va: BASE + ROWS_AT as u32 + 20
        })
    );
}

#[test]
fn locate_needs_the_three_landmarks() {
    let set = SigSet::from_def(&DCT4).unwrap();
    assert_eq!(
        uem::locate(&image(Some(37), &rows37(), &BOOT), &set),
        Err(UemError::NoLandmark { name: LDR_BITS_WORD })
    );
}

#[test]
fn the_builtin_set() {
    let set = SigSet::from_def(&DCT4_UEM).unwrap();
    let shape: Vec<(&str, usize)> = set.sigs.iter().map(|s| (s.name.as_str(), s.variants.len())).collect();
    assert_eq!(shape, [(LDR_BITS_WORD, 3), (LDR_BITS_BYTE, 2), (LDR_BOOT, 2)]);
    for s in &set.sigs {
        assert_eq!(s.kind, Kind::Code, "{}", s.name);
        for v in &s.variants {
            assert!(v.significant_bits() >= 64, "{}", s.name);
            // the load sits at the addend: its opcode and register kept, its immediate wild
            let at = usize::try_from(v.addend).unwrap();
            assert_eq!((v.mask[at] & 0xF8, v.mask[at + 1]), (0xF8, 0x00), "{}", s.name);
        }
    }
    // a synthetic image resolves none of them
    let res = set.resolve_all(&image(Some(37), &rows37(), &BOOT));
    assert!(res.iter().all(|r| r.status == Status::Miss));
    assert!(matches!(
        uem::locate(&image(Some(37), &rows37(), &BOOT), &set),
        Err(UemError::NoBitsLoad { .. })
    ));
}
