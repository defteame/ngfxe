// SPDX-License-Identifier: MPL-2.0

//! The laying, in process, on synthetic inputs: the laying's cases (sections 0–6) with their fixtures and expected
//! values, then every refusal with its exact words and exit status, and the two places the procedure has no defined
//! behaviour (D-2 in `ngfxe_fw_write::lay`).

use ngfxe_digest::sha256;
use ngfxe_fw_write::lay::{
    Content, DieBoard, Input, Laid, PPM_MAGICS, Refusal, Refused, Spec, lay, nor_out_line, stage,
};
use ngfxe_fw_write::layout::{Area, DieLayout, Nor};

#[path = "support/fixtures.rs"]
mod fixtures;

use fixtures::{
    BASE, BOARD, DIE_SIZE, IDENT, IDENT_OFF, MCU_SIZE, PMM_BASE, PMM_SIZE, PPM_BASE, PPM_WIN, PPMA_SIZE, PPMB_SIZE,
    is_erased, is_pattern_from, mcu_image, pattern, ppm_image,
};

fn refusal(spec: &Spec<'_>) -> Refusal {
    lay(&BOARD, spec).expect_err("refused").refusal
}

// ---------------------------------------------------------------------------------------------------------------
// The laying's cases, sections 0-6

#[test]
fn section_0_a_bare_image_is_laid_and_prints_nothing() {
    let mcu = mcu_image(MCU_SIZE, true);
    let laid = lay(&BOARD, &Spec::firmware("mcu.bin", &mcu)).unwrap();
    assert_eq!(laid.die.len(), DIE_SIZE);
    assert_eq!((laid.image_len, laid.mcu_bytes), (0x2000, 0x2000));
    assert!(laid.lines.is_empty(), "the span is the file: no flash line");
    assert_eq!(laid.pmm_on_die(&laid.die), Ok(None), "no --pmm, no `pmm on the die`");
    assert_eq!(&laid.die[..MCU_SIZE], &mcu[..]);
    assert!(is_erased(&laid.die, MCU_SIZE, DIE_SIZE - MCU_SIZE));
}

#[test]
fn section_1_the_pmm_reaches_the_die() {
    let (mcu, pmm) = (mcu_image(MCU_SIZE, true), pattern(PMM_SIZE, 101));
    let laid = lay(&BOARD, &Spec::firmware("mcu.bin", &mcu).with_pmm("pmm.bin", &pmm)).unwrap();
    assert_eq!(laid.lines, ["pmm       pmm.bin -> 0x01A00000 + 6144 bytes"]);
    assert_eq!(
        laid.pmm_on_die(&laid.die).unwrap().as_deref(),
        Some("pmm       on the die: 0x01A00000 + 6144 bytes == pmm.bin")
    );
    // the check compares the NOR with what was laid: a NOR that lost the PMM is refused, exit 4
    let mut blank = laid.die.clone();
    blank[(PMM_BASE - BASE) as usize] = 0xFF;
    let r = laid.pmm_on_die(&blank).unwrap_err();
    assert_eq!(r.to_string(), "--pmm did not reach the NOR die at 0x01A00000");
    assert!(r.is_internal());
}

#[test]
fn section_2_a_pmm_base_inside_the_mcu_is_refused() {
    let (mcu, pmm) = (mcu_image(MCU_SIZE, true), pattern(PMM_SIZE, 101));
    let r = refusal(
        &Spec::firmware("mcu.bin", &mcu)
            .with_pmm("pmm.bin", &pmm)
            .with_pmm_base(0x0100_1000),
    );
    assert!(!r.is_internal());
    assert_eq!(
        r.to_string(),
        "--pmm at 0x01001000 would overwrite the MCU image (ends 0x01002000)"
    );
}

/// Section 3's die: MCU, PMM and PPM A.
fn die1() -> Vec<u8> {
    let (mcu, pmm, ppma) = (
        mcu_image(MCU_SIZE, true),
        pattern(PMM_SIZE, 101),
        ppm_image(PPMA_SIZE, 50),
    );
    let spec = Spec::firmware("mcu.bin", &mcu)
        .with_pmm("pmm.bin", &pmm)
        .with_ppm("ppma.bin", &ppma);
    let laid = lay(&BOARD, &spec).unwrap();
    assert_eq!(
        laid.lines,
        [
            "pmm       pmm.bin -> 0x01A00000 + 6144 bytes",
            "ppm       ppma.bin -> 0x01800000 + 12288 bytes (window erased first)",
        ]
    );
    laid.die
}

#[test]
fn section_3_the_die_holds_exactly_what_was_laid() {
    let d1 = die1();
    assert_eq!(d1.len(), DIE_SIZE);
    let (w, p) = ((PPM_BASE - BASE) as usize, (PMM_BASE - BASE) as usize);
    assert!(d1[0x100] == 0xEA && d1[0xFC] == 0x01, "entry, end pointer");
    assert!(is_pattern_from(&d1, 0x200, IDENT_OFF - 0x200, 7, 0x200));
    assert_eq!(&d1[IDENT_OFF..IDENT_OFF + IDENT.len()], IDENT);
    let after = IDENT_OFF + IDENT.len();
    assert!(is_pattern_from(&d1, after, MCU_SIZE - after, 7, after));
    assert!(is_erased(&d1, MCU_SIZE, w - MCU_SIZE));
    assert_eq!(&d1[w..w + 4], b"PPM\0");
    assert!(is_pattern_from(&d1, w + 4, PPMA_SIZE - 4, 50, 4));
    assert!(is_erased(&d1, w + PPMA_SIZE, PPM_WIN - PPMA_SIZE));
    assert!(is_pattern_from(&d1, p, PMM_SIZE, 101, 0));
    assert!(is_erased(&d1, p + PMM_SIZE, DIE_SIZE - p - PMM_SIZE));
}

#[test]
fn section_4_a_saved_die_round_trips_through_flash_and_the_mcu_span_is_the_image_only() {
    let d1 = die1();
    let laid = lay(&BOARD, &Spec::flash("die1.bin", &d1)).unwrap();
    assert_eq!(
        laid.lines,
        ["flash     die1.bin: 16777216 bytes; MCU span 0x01000000 + 8192 (header +0xFC)"]
    );
    assert!(laid.die == d1, "the die comes out byte-identical");
    assert_eq!(laid.mcu_bytes, 0x2000);
    // the MCU span (what the machine's C2 hashes) is the bare image, not 16 MiB of PPM and PMM
    let bare = mcu_image(MCU_SIZE, true);
    assert_eq!(sha256(laid.mcu()), sha256(&bare));
    assert_eq!(laid.mcu().len(), 8192);
}

#[test]
fn section_5_a_new_ppm_replaces_the_window() {
    let (d1, ppmb) = (die1(), ppm_image(PPMB_SIZE, 77));
    let laid = lay(&BOARD, &Spec::flash("die1.bin", &d1).with_ppm("ppmb.bin", &ppmb)).unwrap();
    let d3 = &laid.die;
    let w = (PPM_BASE - BASE) as usize;
    assert_eq!(&d3[w..w + 4], b"PPM\0");
    assert!(is_pattern_from(d3, w + 4, PPMB_SIZE - 4, 77, 4));
    assert!(
        is_erased(d3, w + PPMB_SIZE, PPM_WIN - PPMB_SIZE),
        "the old pack's tail is erased"
    );
    assert_eq!(&d3[..w], &d1[..w]);
    assert_eq!(&d3[w + PPM_WIN..], &d1[w + PPM_WIN..]);
    assert_eq!(sha256(laid.mcu()), sha256(&mcu_image(MCU_SIZE, true)));
}

#[test]
fn section_6_the_negative_controls() {
    let (mcu, pmm) = (mcu_image(MCU_SIZE, true), pattern(PMM_SIZE, 101));
    // --flash with an MCU image
    let r = refusal(&Spec::flash("mcu.bin", &mcu));
    assert_eq!(
        r.to_string(),
        "--flash mcu.bin is 8192 bytes; a whole die is exactly 16777216 (an MCU image goes to --firmware)"
    );
    assert!(!r.is_internal());
    // a window without the firmware's magic, as a data package container has
    let r = refusal(&Spec::firmware("mcu.bin", &mcu).with_ppm("pmm.bin", &pmm));
    assert_eq!(
        r.to_string(),
        "--ppm pmm.bin does not start \"PPM\\0\"/\"PPMV\" -- a Data Package container?  Flatten it first, or lay it with\n       \
         ngfxe-fw die lay --ppm pmm.bin (it takes the container)"
    );
    assert!(!r.is_internal());
}

// ---------------------------------------------------------------------------------------------------------------
// The stage, the NOR

#[test]
fn the_image_is_staged_as_recorded() {
    let input = |content| Input { name: "img", content };
    let err = |content| stage(&input(content)).unwrap_err();
    assert_eq!(err(Content::CannotOpen).to_string(), "cannot open img");
    assert_eq!(
        err(Content::Bytes(&[])).to_string(),
        "img is 0 bytes; expected 1..67108864"
    );
    assert_eq!(
        err(Content::Unread(0x0400_0001)).to_string(),
        "img is 67108865 bytes; expected 1..67108864"
    );
    // the length is a 32-bit `long` (kept): -1 past 2 GiB
    assert_eq!(
        err(Content::Unread(0x8000_0000)).to_string(),
        "img is -1 bytes; expected 1..67108864"
    );
    assert_eq!(err(Content::Unread(4096)).to_string(), "short read on img");
    assert!(!err(Content::CannotOpen).is_internal());
    assert_eq!(stage(&input(Content::Bytes(&[0x42]))), Ok(&[0x42u8][..]));
    // the bound itself is accepted
    let max = vec![0u8; 0x0400_0000];
    assert!(stage(&input(Content::Bytes(&max))).is_ok());
    // and lay() stages first
    let spec = Spec {
        image: input(Content::CannotOpen),
        ..Spec::firmware("img", &[])
    };
    assert_eq!(
        lay(&BOARD, &spec).unwrap_err().refusal,
        Refusal::ImageCannotOpen { name: "img".into() }
    );
}

#[test]
fn an_image_larger_than_the_nor_is_refused_and_a_whole_die_may_go_to_firmware() {
    let big = vec![0u8; DIE_SIZE + 1];
    let r = refusal(&Spec::firmware("big.bin", &big));
    assert_eq!(
        r.to_string(),
        "big.bin is 16777217 bytes; board rh20-0901's NOR is 16777216"
    );
    // --firmware takes a whole die too: the span from its header, and the line saying so
    let d1 = die1();
    let laid = lay(&BOARD, &Spec::firmware("die1.bin", &d1)).unwrap();
    assert!(laid.die == d1);
    assert_eq!(
        laid.lines,
        ["flash     die1.bin: 16777216 bytes; MCU span 0x01000000 + 8192 (header +0xFC)"]
    );
    // a die of another size is not a whole die of this board
    let r = refusal(&Spec::flash("short.bin", &d1[..DIE_SIZE - 2]));
    assert_eq!(
        r,
        Refusal::FlashNotWholeDie {
            name: "short.bin".into(),
            len: 16_777_214,
            flash_size: 16_777_216
        }
    );
}

#[test]
fn an_image_with_no_usable_end_pointer_is_all_firmware() {
    // shorter than the header's end pointer: the span is the file
    let tiny = pattern(0xFF, 3);
    let laid = lay(&BOARD, &Spec::firmware("tiny.bin", &tiny)).unwrap();
    assert_eq!(laid.mcu_bytes, 0xFF);
    // an end pointer past what was loaded: the span is the file
    let mut img = mcu_image(MCU_SIZE, true);
    img[0xFC..0x100].copy_from_slice(&0x0100_2000u32.to_be_bytes());
    assert_eq!(lay(&BOARD, &Spec::firmware("m", &img)).unwrap().mcu_bytes, 0x2000);
    // one inside it: the span is the header's, and the flash line says so
    img[0xFC..0x100].copy_from_slice(&0x0100_0FFFu32.to_be_bytes());
    let laid = lay(&BOARD, &Spec::firmware("m", &img)).unwrap();
    assert_eq!(laid.mcu_bytes, 0x1000);
    assert_eq!(
        laid.lines,
        ["flash     m: 8192 bytes; MCU span 0x01000000 + 4096 (header +0xFC)"]
    );
}

// ---------------------------------------------------------------------------------------------------------------
// --pmm

/// `--firmware <mcu> --pmm p.flat --pmm-base <base>`.
fn with_pmm(mcu: &[u8], content: Content<'_>, base: u32) -> Result<Laid, Refused> {
    let spec = Spec {
        pmm: Some(Input {
            name: "p.flat",
            content,
        }),
        pmm_base: base,
        ..Spec::firmware("mcu.bin", mcu)
    };
    lay(&BOARD, &spec)
}

#[test]
fn every_pmm_refusal_has_its_recorded_words() {
    let (mcu, pmm) = (mcu_image(MCU_SIZE, true), pattern(PMM_SIZE, 101));
    let pmm = &pmm[..];
    let with = |content: Content<'_>, base: u32| with_pmm(&mcu, content, base);
    let text = |r: Result<Laid, Refused>| r.unwrap_err().refusal.to_string();
    assert_eq!(text(with(Content::CannotOpen, PMM_BASE)), "cannot open p.flat");
    assert_eq!(
        text(with(Content::Bytes(&[]), PMM_BASE)),
        "p.flat (0 bytes) does not fit at 0x01A00000"
    );
    // below the flash base
    assert_eq!(
        text(with(Content::Bytes(pmm), 0x00FF_FFFF)),
        "p.flat (6144 bytes) does not fit at 0x00FFFFFF"
    );
    // past the NOR by one byte; and exactly to its end
    let end = BASE + DIE_SIZE as u32 - PMM_SIZE as u32;
    assert_eq!(
        text(with(Content::Bytes(pmm), end + 1)),
        "p.flat (6144 bytes) does not fit at 0x01FFE801"
    );
    let laid = with(Content::Bytes(pmm), end).unwrap();
    assert_eq!(&laid.die[DIE_SIZE - PMM_SIZE..], pmm);
    // at the MCU span's end exactly: laid (only `poff < mcu_bytes` is refused)
    let laid = with(Content::Bytes(pmm), BASE + MCU_SIZE as u32).unwrap();
    assert_eq!(&laid.die[MCU_SIZE..MCU_SIZE + PMM_SIZE], pmm);
    // one byte inside it: refused
    assert_eq!(
        text(with(Content::Bytes(pmm), BASE + MCU_SIZE as u32 - 1)),
        "--pmm at 0x01001FFF would overwrite the MCU image (ends 0x01002000)"
    );
    // the size is checked before the read: a short read is refused only where it would have been laid
    assert_eq!(text(with(Content::Unread(6144), PMM_BASE)), "short read on p.flat");
    assert_eq!(
        text(with(Content::Unread(0x0100_0000), PMM_BASE)),
        "p.flat (16777216 bytes) does not fit at 0x01A00000"
    );
    assert_eq!(
        text(with(Content::Unread(0x8000_0000), PMM_BASE)),
        "p.flat (-1 bytes) does not fit at 0x01A00000"
    );
    // Where the 32-bit sum wraps (16 MiB + 16 at 0xFFFFFFF0 sums to 0) the check passes, and what the reference
    // implementation then answered is a short read; the Rust answers the same without the write
    let huge = vec![0x11u8; 0x0100_0010];
    for content in [Content::Unread(0x0100_0010), Content::Bytes(&huge)] {
        assert_eq!(text(with(content, 0xFFFF_FFF0)), "short read on p.flat");
    }
    // one byte short of the wrap: the sum is 0xFFFFFFFF, past the NOR
    assert_eq!(
        text(with(Content::Unread(0x0100_000F), 0xFFFF_FFF0)),
        "p.flat (16777231 bytes) does not fit at 0xFFFFFFF0"
    );
}

#[test]
fn a_pmm_is_laid_over_a_whole_die_without_an_erase() {
    let d1 = die1();
    let small = pattern(0x100, 9);
    let laid = lay(
        &BOARD,
        &Spec::flash("die1.bin", &d1)
            .with_pmm("p", &small)
            .with_pmm_base(PMM_BASE + 0x80),
    )
    .unwrap();
    let p = (PMM_BASE - BASE) as usize;
    assert_eq!(&laid.die[p + 0x80..p + 0x180], &small[..]);
    assert_eq!(&laid.die[..p + 0x80], &d1[..p + 0x80], "nothing before it moves");
    assert_eq!(&laid.die[p + 0x180..], &d1[p + 0x180..], "nothing after it is erased");
}

#[test]
fn the_pmm_goes_first_and_the_window_erases_what_of_it_lies_there() {
    let (mcu, ppm) = (mcu_image(MCU_SIZE, true), ppm_image(0x100, 50));
    let pmm = pattern(PPM_WIN + 0x1000, 101); // from the window's base to 4 KiB past its end
    let laid = lay(
        &BOARD,
        &Spec::firmware("mcu.bin", &mcu)
            .with_pmm("p", &pmm)
            .with_pmm_base(PPM_BASE)
            .with_ppm("w", &ppm),
    )
    .unwrap();
    let w = (PPM_BASE - BASE) as usize;
    assert_eq!(&laid.die[w..w + 0x100], &ppm[..]);
    assert!(
        is_erased(&laid.die, w + 0x100, PPM_WIN - 0x100),
        "the PMM inside the window is erased"
    );
    assert!(
        is_pattern_from(&laid.die, w + PPM_WIN, 0x1000, 101, PPM_WIN),
        "the PMM past it stays"
    );
    // and the check after the attach compares with the die as laid, so it holds
    assert!(laid.pmm_on_die(&laid.die).unwrap().is_some());
}

// ---------------------------------------------------------------------------------------------------------------
// --ppm

#[test]
fn every_ppm_refusal_has_its_recorded_words() {
    let mcu = mcu_image(MCU_SIZE, true);
    let text = |content: Content<'_>| {
        let spec = Spec {
            ppm: Some(Input { name: "w.win", content }),
            ..Spec::firmware("mcu.bin", &mcu)
        };
        lay(&BOARD, &spec).unwrap_err().refusal.to_string()
    };
    assert_eq!(
        text(Content::CannotOpen),
        "--ppm w.win: cannot read (0 bytes; the window is 2097152)"
    );
    assert_eq!(
        text(Content::Bytes(&[])),
        "--ppm w.win: does not fit (0 bytes; the window is 2097152)"
    );
    let over = ppm_image(PPM_WIN + 1, 50);
    assert_eq!(
        text(Content::Bytes(&over)),
        "--ppm w.win: does not fit (2097153 bytes; the window is 2097152)"
    );
    assert_eq!(
        text(Content::Unread(100)),
        "--ppm w.win: cannot read (0 bytes; the window is 2097152)"
    );
    assert_eq!(
        text(Content::Unread(0x8000_0000)),
        "--ppm w.win: does not fit (0 bytes; the window is 2097152)"
    );
    assert_eq!(
        text(Content::Unread(0x0300_0000)),
        "--ppm w.win: does not fit (50331648 bytes; the window is 2097152)"
    );
    // shorter than the magic: the erased cells after it fail the test
    assert!(text(Content::Bytes(b"PPM")).contains("does not start \"PPM\\0\"/\"PPMV\""));
    // a window inside the MCU span
    let big = mcu_image(0x90_0000, true);
    let spec = Spec::firmware("big.bin", &big).with_ppm("w.win", &over[..16]);
    let r = lay(&BOARD, &spec).unwrap_err().refusal;
    assert_eq!(
        r.to_string(),
        "the PPM window 0x01800000 lies inside the MCU image (ends 0x01900000)"
    );
    assert!(!r.is_internal());
}

#[test]
fn both_magics_are_taken_and_a_whole_window_fits() {
    let mcu = mcu_image(MCU_SIZE, true);
    for magic in PPM_MAGICS {
        let mut w = pattern(PPM_WIN, 5);
        w[..4].copy_from_slice(&magic);
        let laid = lay(&BOARD, &Spec::firmware("mcu.bin", &mcu).with_ppm("w", &w)).unwrap();
        let at = (PPM_BASE - BASE) as usize;
        assert_eq!(&laid.die[at..at + PPM_WIN], &w[..]);
        assert_eq!(
            laid.lines,
            ["ppm       w -> 0x01800000 + 2097152 bytes (window erased first)"]
        );
    }
}

#[test]
fn a_window_off_the_nor_is_refused_rather_than_overrun() {
    // No board has a NOR that ends inside the window; an unbounded erase would run past it
    let small = DieBoard {
        id: "small",
        nor: Nor {
            base: BASE,
            size: 0x0090_0000,
        },
    };
    let mcu = mcu_image(MCU_SIZE, true);
    let r = lay(&small, &Spec::firmware("mcu.bin", &mcu).with_ppm("w", b"PPM\0")).unwrap_err();
    assert_eq!(
        r.refusal.to_string(),
        "the PPM window 0x01800000 + 2097152 does not lie on board small's NOR (0x01000000 + 9437184)"
    );
}

#[test]
fn a_refusal_carries_the_lines_printed_before_it() {
    let d1 = die1();
    let pmm = pattern(PMM_SIZE, 101);
    // --flash, then a PMM that does not fit: the flash line was printed
    let r = lay(
        &BOARD,
        &Spec::flash("d", &d1).with_pmm("p", &pmm).with_pmm_base(0x01FF_F000),
    )
    .unwrap_err();
    assert_eq!(
        r.printed,
        ["flash     d: 16777216 bytes; MCU span 0x01000000 + 8192 (header +0xFC)"]
    );
    // then a PMM laid and a window refused: both lines were printed
    let r = lay(&BOARD, &Spec::flash("d", &d1).with_pmm("p", &pmm).with_ppm("w", &pmm)).unwrap_err();
    assert_eq!(r.printed.len(), 2);
    assert_eq!(r.printed[1], "pmm       p -> 0x01A00000 + 6144 bytes");
    assert!(matches!(r.refusal, Refusal::PpmNoMagic { .. }));
}

#[test]
fn every_status_is_the_recorded_one() {
    use Refusal::*;
    let s = String::new;
    for (r, want) in [
        (ImageCannotOpen { name: s() }, 2),
        (ImageSize { name: s(), len: 0 }, 2),
        (OutOfMemory, 4),
        (ImageShortRead { name: s() }, 2),
        (PmmNotOnDie { base: 0 }, 4),
    ] {
        // the reference implementation's exit status: 4 for an internal failure, 2 for an input
        assert_eq!(if r.is_internal() { 4 } else { 2 }, want, "{r:?}");
    }
    assert_eq!(OutOfMemory.to_string(), "out of memory");
    assert_eq!(nor_out_line("x.nor", 16_777_216), "nor-out   x.nor (16777216 bytes)");
}

// ---------------------------------------------------------------------------------------------------------------
// The layout and a content image

/// The synthetic image naming the window `base` at header `+0x8C`.
fn mcu_naming(base: u32) -> Vec<u8> {
    let mut mcu = mcu_image(MCU_SIZE, true);
    mcu[0x8C..0x90].copy_from_slice(&base.to_be_bytes());
    mcu
}

#[test]
fn the_window_is_where_the_image_s_header_puts_it() {
    let ppma = ppm_image(PPMA_SIZE, 50);
    // the default base named: the default die and line
    let record = lay(
        &BOARD,
        &Spec::firmware("mcu.bin", &mcu_naming(0x0180_0000)).with_ppm("ppma.bin", &ppma),
    )
    .unwrap();
    let pattern_named = lay(
        &BOARD,
        &Spec::firmware("mcu.bin", &mcu_image(MCU_SIZE, true)).with_ppm("ppma.bin", &ppma),
    );
    assert_eq!(
        record.lines,
        ["ppm       ppma.bin -> 0x01800000 + 12288 bytes (window erased first)"]
    );
    assert_eq!(record.layout, DieLayout::RECORD);
    assert_eq!(
        pattern_named.unwrap().lines,
        record.lines,
        "a header naming no window on the die: the record's"
    );
    // another base: the window there, nothing at the default base
    let later = lay(
        &BOARD,
        &Spec::firmware("mcu.bin", &mcu_naming(0x0182_0000)).with_ppm("ppma.bin", &ppma),
    )
    .unwrap();
    assert_eq!(
        later.lines,
        ["ppm       ppma.bin -> 0x01820000 + 12288 bytes (window erased first)"]
    );
    let at = (0x0182_0000 - BASE) as usize;
    assert_eq!(&later.die[at..at + PPMA_SIZE], &ppma[..]);
    assert!(is_erased(&later.die, (PPM_BASE - BASE) as usize, 0x2_0000));
}

#[test]
fn a_content_image_is_laid_at_its_own_address() {
    let mcu = mcu_naming(0x0182_0000);
    let content = pattern(0x3000, 77);
    let pmm = pattern(PMM_SIZE, 101);
    // in its area (the layout's): the area erased, a PMM laid into it erased with it, the image at its base
    let layout = DieLayout {
        content: Some(Area {
            base: 0x01A4_0000,
            bytes: 0x0042_0000,
        }),
        ..DieLayout::of_image(&mcu, BOARD.nor)
    };
    let spec = Spec::firmware("mcu.bin", &mcu)
        .with_pmm("pmm.bin", &pmm)
        .with_pmm_base(0x01A4_8000)
        .with_content("content.img", &content, 0x01A4_1000)
        .with_layout(layout);
    let laid = lay(&BOARD, &spec).unwrap();
    assert_eq!(
        laid.lines,
        [
            "pmm       pmm.bin -> 0x01A48000 + 6144 bytes",
            "content   content.img -> 0x01A41000 + 12288 bytes (area 0x01A40000 + 4325376 erased first)"
        ]
    );
    let at = (0x01A4_1000 - BASE) as usize;
    assert_eq!(&laid.die[at..at + content.len()], &content[..]);
    assert!(is_erased(&laid.die, (0x01A4_0000 - BASE) as usize, 0x1000));
    assert!(
        is_erased(&laid.die, (0x01A4_8000 - BASE) as usize, PMM_SIZE),
        "the PMM erased with the area"
    );
    assert_eq!(
        laid.content.as_ref().map(|c| (c.base, c.len)),
        Some((0x01A4_1000, 0x3000))
    );
    // with no area of its own: its span
    let bare = lay(
        &BOARD,
        &Spec::firmware("mcu.bin", &mcu).with_content("c", &content, 0x01A4_0000),
    )
    .unwrap();
    assert_eq!(
        bare.lines,
        ["content   c -> 0x01A40000 + 12288 bytes (area 0x01A40000 + 12288 erased first)"]
    );
    // refusals: outside its area, off the NOR, inside the MCU, empty
    let r = |s: &Spec<'_>| lay(&BOARD, s).unwrap_err().refusal.to_string();
    assert_eq!(
        r(&Spec::firmware("mcu.bin", &mcu)
            .with_content("c", &content, 0x01E5_F000)
            .with_layout(layout)),
        "the content image c (12288 bytes at 0x01E5F000) does not fit its area 0x01A40000 + 4325376 on the NOR"
    );
    assert_eq!(
        r(&Spec::firmware("mcu.bin", &mcu).with_content("c", &content, 0x01FF_E000)),
        "the content image c (12288 bytes at 0x01FFE000) does not fit its area 0x01FFE000 + 12288 on the NOR"
    );
    assert_eq!(
        r(&Spec::firmware("mcu.bin", &mcu).with_content("c", &content, 0x0100_1000)),
        "the content image's area 0x01001000 lies inside the MCU image (ends 0x01002000)"
    );
    assert_eq!(
        r(&Spec::firmware("mcu.bin", &mcu).with_content("c", &[], 0x01A4_0000)),
        "the content image c (0 bytes at 0x01A40000) does not fit its area 0x01A40000 + 0 on the NOR"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// D-3: an 8 MiB die whose header names its window

/// An 8 MiB NOR at the flash base.
const BOARD_8M: DieBoard<'static> = DieBoard {
    id: "eight",
    nor: Nor {
        base: BASE,
        size: 0x0080_0000,
    },
};

/// The window the 3100's header names, and the permanent memory its containers put right above the window.
const WINDOW_8M: u32 = 0x0155_0000;
const STORE_8M: u32 = 0x0168_0000;

#[test]
fn a_header_window_of_the_default_size_over_the_store_is_refused() {
    let (mcu, ppm, pmm) = (mcu_naming(WINDOW_8M), ppm_image(0x100, 50), pattern(PMM_SIZE, 101));
    let spec = Spec::firmware("mcu.bin", &mcu)
        .with_pmm("pmm.bin", &pmm)
        .with_pmm_base(STORE_8M)
        .with_ppm("ppm.bin", &ppm);
    let r = lay(&BOARD_8M, &spec).unwrap_err();
    assert_eq!(
        r.refusal,
        Refusal::PpmWindowOverPmm {
            window: WINDOW_8M,
            window_size: 0x0020_0000,
            pmm_base: STORE_8M,
            pmm_len: PMM_SIZE as u32,
        }
    );
    assert_eq!(
        r.refusal.to_string(),
        "the PPM window 0x01550000 + 2097152, the default size at the image header's base, would erase the PMM laid \
         at 0x01680000 + 6144 bytes: lay the die by its containers' areas (ngfxe-fw die lay with the language pack's \
         container)"
    );
    assert!(!r.refusal.is_internal(), "an input's refusal");
    assert_eq!(r.printed, ["pmm       pmm.bin -> 0x01680000 + 6144 bytes"]);
    // a store clear of the window is laid, and so is a window with no store
    let clear = Spec::firmware("mcu.bin", &mcu)
        .with_pmm("pmm.bin", &pmm)
        .with_pmm_base(0x0178_0000)
        .with_ppm("ppm.bin", &ppm);
    assert!(lay(&BOARD_8M, &clear).is_ok());
    assert!(lay(&BOARD_8M, &Spec::firmware("mcu.bin", &mcu).with_ppm("ppm.bin", &ppm)).is_ok());
}

#[test]
fn the_containers_layout_keeps_the_store_above_the_window() {
    use ngfxe_fw_write::layout::{ContainerAreas, Placed};
    let (mcu, ppm, pmm) = (mcu_naming(WINDOW_8M), ppm_image(0x100, 50), pattern(PMM_SIZE, 101));
    // the pack's erase area is the window, the MCU container's next one the permanent memory
    let window_areas = [(WINDOW_8M, STORE_8M - 1)];
    let mcu_areas = [(0x0100_0000, 0x0100_FFFF), (STORE_8M, 0x017E_FFFF)];
    let layout = DieLayout::of_image(&mcu, BOARD_8M.nor)
        .with_areas(&ContainerAreas {
            mcu: &mcu_areas,
            window: Some(Placed {
                base: WINDOW_8M,
                len: ppm.len() as u32,
                areas: &window_areas,
            }),
            content: None,
        })
        .unwrap();
    assert_eq!(
        (layout.window, layout.pmm),
        (
            Area {
                base: WINDOW_8M,
                bytes: STORE_8M - WINDOW_8M
            },
            Area {
                base: STORE_8M,
                bytes: 0x0017_0000
            }
        )
    );
    let spec = Spec::firmware("mcu.bin", &mcu)
        .with_pmm("pmm.bin", &pmm)
        .with_pmm_base(STORE_8M)
        .with_ppm("ppm.bin", &ppm)
        .with_layout(layout);
    let laid = lay(&BOARD_8M, &spec).unwrap();
    let (w, p) = ((WINDOW_8M - BASE) as usize, (STORE_8M - BASE) as usize);
    assert_eq!(&laid.die[w..w + ppm.len()], &ppm[..]);
    assert!(
        is_erased(&laid.die, w + ppm.len(), p - w - ppm.len()),
        "the window's rest erased"
    );
    assert!(is_pattern_from(&laid.die, p, PMM_SIZE, 101, 0), "the store kept");
    assert!(laid.pmm_on_die(&laid.die).unwrap().is_some());
}
