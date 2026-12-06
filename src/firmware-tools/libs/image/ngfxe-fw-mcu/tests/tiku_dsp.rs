// SPDX-License-Identifier: MPL-2.0

//! The TIKU readers on synthetic images built here, in code (never cut from firmware).
//!
//! - The DSP programs: a little-endian image with an A-DSP head and a C-DSP head at their pages, found with their slots
//!   and ends; the header's range ending the C-DSP's program at a page; the halfword exchange of the window.
//! - The hand-over: the vector record and the boot block at the MCU service's offsets, held to their shape.
//! - The walk: a boot block written with `ngfxe-isa-c55x`'s encoder in the loaders' idiom (the stack, the page
//!   pointers, a second stage copied out of the window with `RPT CSR; MOV *AR6+, *AR1+` and called, an opaque call to
//!   an undecodable target on the way, `B $`), whose second stage branches on the descriptor's mode word (unknown, so
//!   the walk forks) and copies a section on one path. The walk must find both loads, the second on one path of two.
//! - The section table: two rows, their XOR-16s checked against the window's words, a wrong one refused.
//! - The map: the hand-over's pieces, the loads, the rest unclaimed.

use ngfxe_fw_mcu::tiku::dsp::load::{Assumption, End, Limits};
use ngfxe_fw_mcu::tiku::dsp::{
    self, ADSP_SECTION_TABLE, ADSP_TABLE_BASE, Claim, DspError, PAGE, Rule, Slot, WINDOW_DATA, WINDOW_FLASH, Window,
};
use ngfxe_isa_c55x::encode::{encode, row_of};
use ngfxe_isa_c55x::table::Qual;

// ---------------------------------------------------------------------------------------------------------------
// A two-pass assembler (as `tests/dsp.rs`'s)

enum It {
    I(&'static str, Vec<(u8, u32)>, Vec<Qual>, Option<(u8, &'static str)>),
    Label(&'static str),
}

use It::{I, Label};

fn i(bits: &'static str, f: &[(u8, u32)]) -> It {
    I(bits, f.to_vec(), Vec::new(), None)
}

fn assemble(org: u32, items: &[It]) -> Vec<u8> {
    let enc = |it: &It, labels: &[(&str, u32)], at: u32| -> Vec<u8> {
        let I(bits, f, q, lab) = it else { return Vec::new() };
        let row = row_of(bits).unwrap_or_else(|| panic!("no row {bits}"));
        let mut fields = f.clone();
        let mut probe = fields.clone();
        if let Some((l, _)) = lab {
            probe.push((*l, 0));
        }
        let len0 = encode(row, &probe, false, None, q).unwrap().bytes().len() as u32;
        if let Some((letter, name)) = lab {
            let t = labels.iter().find(|(n, _)| n == name).map_or(0, |(_, a)| *a);
            let v = match letter {
                b'P' => t,
                _ => t.wrapping_sub(at + len0),
            };
            let w = ngfxe_isa_c55x::field::positions(&ngfxe_isa_c55x::ROWS[row], *letter).1;
            fields.push((*letter, v & ((1u32 << w) - 1)));
        }
        encode(row, &fields, false, None, q).unwrap().bytes().to_vec()
    };
    let mut labels = Vec::new();
    let mut at = org;
    for it in items {
        match it {
            Label(n) => labels.push((*n, at)),
            other => at += enc(other, &[], at).len() as u32,
        }
    }
    let mut out = Vec::new();
    let mut at = org;
    for it in items {
        if let Label(_) = it {
            continue;
        }
        let b = enc(it, &labels, at);
        at += b.len() as u32;
        out.extend_from_slice(&b);
    }
    out
}

const MOV_K16_SP: &str = "01111000 kkkkkkkk kkkkkkkk xxx1000x";
const MOV_K7_MDP05: &str = "0001011E xxxxxkkk kkkk0001";
const MOV_K7_MDP67: &str = "0001011E xxxxxkkk kkkk0010";
const MOV_K16_D: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
const MOV_TAX_CSR: &str = "0101001E SSSS1100";
const RPT_CSR: &str = "0100100E xxxxx000";
const MOV_XY: &str = "10000000 mmmmmmnn nnnn01xx";
const CALL_P24: &str = "01101100 PPPPPPPP PPPPPPPP PPPPPPPP";
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
const MOV_M_D: &str = "1010DDDD MMMMMMMM";
const BCC_L8: &str = "0000010E xCCCCCCC LLLLLLLL";
const RET: &str = "0100100E xxxxx100";

const AR0: u32 = 8;
const AR1: u32 = 9;
const AR3: u32 = 11;
const AR6: u32 = 14;
/// `AR1 == #0`.
const COND_AR1_EQ0: u32 = 0b000_1001;
/// `*ARn` as a memory operand byte.
const fn ar_plain(n: u32) -> u32 {
    (n << 5) | 0b0_0001
}
/// A dual operand `*ARn+`.
const fn dual_inc(n: u32) -> u32 {
    (n << 3) | 1
}

/// A block copy of `words` words from window word `src` to data word `dst` (`RPT CSR; MOV *AR6+, *AR1+`).
fn copy(src: u32, dst: u32, words: u32) -> Vec<It> {
    vec![
        i(MOV_K7_MDP67, &[(b'k', src >> 16)]),
        i(MOV_K16_D, &[(b'K', src & 0xFFFF), (b'D', AR6)]),
        i(MOV_K7_MDP05, &[(b'k', dst >> 16)]),
        i(MOV_K16_D, &[(b'K', dst & 0xFFFF), (b'D', AR1)]),
        i(MOV_K16_D, &[(b'K', words - 1), (b'D', AR3)]),
        i(MOV_TAX_CSR, &[(b'S', AR3)]),
        i(RPT_CSR, &[]),
        i(MOV_XY, &[(b'm', dual_inc(6)), (b'n', dual_inc(1))]),
    ]
}

// ---------------------------------------------------------------------------------------------------------------
// The synthetic image

const ADSP: u32 = 0x0080_0000;
const CDSP: u32 = ADSP + 5 * PAGE;
const IMAGE: usize = 0x0090_0000;

/// Writes DSP-order bytes at flash `at` of a little-endian image (each halfword exchanged).
fn put(img: &mut [u8], at: u32, bytes: &[u8]) {
    for (k, b) in bytes.iter().enumerate() {
        img[(at as usize + k) ^ 1] = *b;
    }
}

/// Where the second stage and the section lie in the A-DSP's program, and their lengths in words.
const STAGE2_AT: u32 = 0x1000;
const STAGE2_WORDS: u32 = 0x40;
const SECTION_AT: u32 = 0x2000;
const SECTION_WORDS: u32 = 0x80;
/// Where the second stage runs (program byte) and the section lands (data word).
const STAGE2_RUN: u32 = 0x0002_0100;
const SECTION_DST: u32 = 0x0002_0080;

fn window_word(prog_off: u32) -> u32 {
    WINDOW_DATA + (ADSP - WINDOW_FLASH + prog_off) / 2
}

/// The A-DSP's boot block (at program `0x800100`) and its second stage (at `STAGE2_RUN`).
fn adsp_code() -> (Vec<u8>, Vec<u8>) {
    let mut boot = vec![
        Label("entry"),
        i(MOV_K16_SP, &[(b'k', 0x0D7E)]),
        // an opaque call: its target does not decode
        I(CALL_P24, vec![], vec![], Some((b'P', "bad"))),
    ];
    boot.extend(copy(window_word(STAGE2_AT), STAGE2_RUN / 2, STAGE2_WORDS));
    boot.extend([
        I(CALL_P24, vec![], vec![], Some((b'P', "stage2"))),
        Label("halt"),
        I(B_L16, vec![], vec![], Some((b'L', "halt"))),
        Label("bad"),
    ]);
    // the labels outside the block: the second stage's run address
    let mut boot_bytes = assemble(0x0080_0100, &with_label(boot, "stage2", STAGE2_RUN));
    boot_bytes.push(0xFF); // the "bad" target: an unassigned head
    let mut stage2 = vec![
        i(MOV_K7_MDP05, &[(b'k', 0x40)]),
        i(MOV_K16_D, &[(b'K', 0xFF82), (b'D', AR0)]),
        i(MOV_M_D, &[(b'M', ar_plain(0)), (b'D', AR1)]),
        I(BCC_L8, vec![(b'C', COND_AR1_EQ0)], vec![], Some((b'L', "skip"))),
    ];
    stage2.extend(copy(window_word(SECTION_AT), SECTION_DST, SECTION_WORDS));
    stage2.extend([Label("skip"), i(RET, &[])]);
    (boot_bytes, assemble(STAGE2_RUN, &stage2))
}

/// `items` with a label `name` resolved to the absolute address `at` (a label outside the assembled block).
fn with_label(mut items: Vec<It>, name: &'static str, at: u32) -> Vec<It> {
    // an absolute label: the assembler resolves `P` fields to the label's address, so a far label is given by
    // replacing the item's label with its value
    for it in &mut items {
        if let I(_, f, _, lab) = it
            && let Some((b'P', n)) = lab
            && *n == name
        {
            f.push((b'P', at));
            *lab = None;
        }
    }
    items
}

/// The synthetic image: both heads, the A-DSP's hand-over and code, its section table.
fn image() -> Vec<u8> {
    let mut img = vec![0xFFu8; IMAGE];
    // A-DSP head: 256 bytes of 0xFF, a word, the count 0x0008 and the reset record at +0x106
    put(&mut img, ADSP + 0x100, &[0x12, 0x34, 0x00, 0x00, 0x00, 0x08]);
    put(
        &mut img,
        ADSP + 0x106,
        &[0x6A, 0x80, 0x01, 0x00, 0x20, 0x20, 0x20, 0x20],
    );
    let (boot, stage2) = adsp_code();
    assert!(boot.len() <= 0x500);
    put(&mut img, ADSP + 0x206, &boot);
    put(&mut img, ADSP + STAGE2_AT, &stage2);
    // a section's content
    let section: Vec<u8> = (0..SECTION_WORDS * 2).map(|k| (k * 7 + 3) as u8).collect();
    put(&mut img, ADSP + SECTION_AT, &section);
    // C-DSP head: 00 FF FF sixteen times; its boot vector one page and 0xC0 in
    let pat: Vec<u8> = (0..48).map(|k| if k % 3 == 0 { 0x00 } else { 0xFF }).collect();
    put(&mut img, CDSP, &pat);
    put(
        &mut img,
        CDSP + PAGE + 0xC0,
        &[0x6A, 0x80, 0x00, 0xC0, 0x20, 0x20, 0x20, 0x20],
    );
    let mut boot = vec![0x20u8; 0x500];
    boot[..2].copy_from_slice(&[0x48, 0x04]);
    put(&mut img, CDSP + PAGE + 0xCA, &boot);
    put(&mut img, CDSP + 0x3000, &[0x12; 0x40]);
    img
}

// ---------------------------------------------------------------------------------------------------------------
// The DSP programs

#[test]
fn programs_are_found_by_their_heads() {
    let img = image();
    let p = dsp::programs(&img);
    assert_eq!(p.len(), 2);
    // each program ends at its last byte that is not 0xFF: the A-DSP's before the C-DSP's start
    assert_eq!(
        (p[0].slot, p[0].start, p[0].end, p[0].rule),
        (Slot::Adsp, ADSP, ADSP + SECTION_AT + SECTION_WORDS * 2, Rule::Heads)
    );
    assert_eq!(p[0].page(), 0);
    assert_eq!((p[1].slot, p[1].start, p[1].page()), (Slot::Cdsp, CDSP, 5));
    assert_eq!(p[1].end, CDSP + PAGE + 0xCA + 0x500);
}

#[test]
fn the_header_range_ends_the_c_dsp_program_at_a_page() {
    let mut img = image();
    put(&mut img, CDSP + 0x5_0000, &[0x55; 0x10]);
    assert_eq!(dsp::programs(&img)[1].end, CDSP + 0x5_0010);
    // the range names the C-DSP's start and ends inside its first page: the program ends at that page's end (and
    // less its trailing 0xFF)
    img[0x190..0x194].copy_from_slice(&CDSP.to_le_bytes());
    img[0x194..0x198].copy_from_slice(&(CDSP + 0x1000).to_le_bytes());
    assert_eq!(dsp::programs(&img)[1].end, CDSP + 0x3040);
}

#[test]
fn heads_of_one_shape_are_told_apart_by_place() {
    let mut img = image();
    // the A-DSP's head of the C-DSP's shape
    img[ADSP as usize..ADSP as usize + 0x200].fill(0xFF);
    let pat: Vec<u8> = (0..48).map(|k| if k % 3 == 0 { 0x00 } else { 0xFF }).collect();
    put(&mut img, ADSP, &pat);
    let p = dsp::programs(&img);
    assert_eq!((p[0].slot, p[0].rule), (Slot::Adsp, Rule::HeadsByPlace));
    assert_eq!(p[1].slot, Slot::Cdsp);
}

#[test]
fn the_window_exchanges_each_halfword() {
    let mut img = vec![0u8; IMAGE];
    img[WINDOW_FLASH as usize..WINDOW_FLASH as usize + 4].copy_from_slice(&[0x34, 0x12, 0x78, 0x56]);
    let w = Window::of(&img);
    assert_eq!(&w.bytes()[..4], &[0x12, 0x34, 0x56, 0x78]);
    assert_eq!(w.word(WINDOW_DATA), Some(0x1234));
    assert_eq!(w.word(WINDOW_DATA + 1), Some(0x5678));
    assert_eq!(w.at_flash(WINDOW_FLASH + 2).map(|b| b[0]), Some(0x56));
    assert_eq!(Window::flash_of_word(WINDOW_DATA + 1), WINDOW_FLASH + 2);
    assert_eq!(Window::word_of_flash(WINDOW_FLASH + 2), WINDOW_DATA + 1);
    assert_eq!(w.word(WINDOW_DATA - 1), None);
}

// ---------------------------------------------------------------------------------------------------------------
// The hand-over

#[test]
fn the_handover_is_read_and_held_to_its_shape() {
    let img = image();
    let w = Window::of(&img);
    let p = dsp::programs(&img);
    let h = dsp::handover(&w, &p[0]).unwrap();
    assert_eq!(
        (h.vector_at, h.reset, h.boot_at, h.boot_dst, h.page),
        (ADSP + 0x106, 0x80_0100, ADSP + 0x206, 0x80_0100, 0)
    );
    let c = dsp::handover(&w, &p[1]).unwrap();
    assert_eq!(
        (c.vector_at, c.reset, c.boot_at, c.boot_dst, c.page),
        (CDSP + PAGE + 0xC0, 0x80_00C0, CDSP + PAGE + 0xCA, 0x80_00C0, 5)
    );
    // a record of another shape, a target outside the boot block
    let mut bad = img.clone();
    put(&mut bad, ADSP + 0x106, &[0x6B]);
    assert!(matches!(
        dsp::handover(&Window::of(&bad), &p[0]),
        Err(DspError::Vector(..))
    ));
    let mut far = img.clone();
    put(&mut far, ADSP + 0x106, &[0x6A, 0x80, 0x07, 0x00]);
    assert!(matches!(
        dsp::handover(&Window::of(&far), &p[0]),
        Err(DspError::Target(..))
    ));
}

// ---------------------------------------------------------------------------------------------------------------
// The walk

#[test]
fn the_walk_finds_every_load_and_forks_on_the_mode() {
    let img = image();
    let w = Window::of(&img);
    let p = dsp::programs(&img);
    let h = dsp::handover(&w, &p[0]).unwrap();
    let walk = dsp::walk(&w, &h, &Limits::DEFAULT).unwrap();
    assert_eq!(walk.paths, 2, "the mode word is unknown: two paths");
    assert!(walk.ends.iter().all(|e| matches!(e, End::Halt(_))), "{:?}", walk.ends);
    // the second stage: on both paths
    let s2 = walk
        .loads
        .iter()
        .find(|l| l.flash() == Some(ADSP + STAGE2_AT))
        .expect("the second stage's load");
    assert_eq!(
        (s2.words, s2.dst_program(), s2.paths, s2.io),
        (STAGE2_WORDS, STAGE2_RUN, 2, false)
    );
    // the section: on one path, from the second stage's copy
    let sec = walk
        .loads
        .iter()
        .find(|l| l.flash() == Some(ADSP + SECTION_AT))
        .expect("the section's load");
    assert_eq!((sec.words, sec.dst, sec.paths), (SECTION_WORDS, SECTION_DST, 1));
    assert!(sec.site >= STAGE2_RUN && sec.site < STAGE2_RUN + STAGE2_WORDS * 2);
    assert_eq!(walk.loads.len(), 2);
    assert_eq!(walk.loaded_bytes(), u64::from((STAGE2_WORDS + SECTION_WORDS) * 2));
    // the undecodable call was made opaque, the walk went on
    assert!(walk.assumptions.iter().any(|a| matches!(
        a,
        Assumption::Opaque {
            why: End::Unmodelled(_),
            ..
        }
    )));
    assert!(walk.calls.contains(&STAGE2_RUN));
}

#[test]
fn the_map_gives_every_byte_its_claim() {
    let img = image();
    let w = Window::of(&img);
    let p = dsp::programs(&img);
    let h = dsp::handover(&w, &p[0]).unwrap();
    let walk = dsp::walk(&w, &h, &Limits::DEFAULT).unwrap();
    let map = dsp::map(&p[0], &h, &walk);
    let claim_at = |a: u32| map.iter().find(|r| r.start <= a && a < r.end).map(|r| r.claim);
    assert_eq!(claim_at(ADSP + 0x106), Some(Claim::Vector));
    assert_eq!(claim_at(ADSP + 0x300), Some(Claim::BootBlock));
    assert!(matches!(
        claim_at(ADSP + STAGE2_AT),
        Some(Claim::Load { always: true, .. })
    ));
    assert!(matches!(
        claim_at(ADSP + SECTION_AT + 4),
        Some(Claim::Load { always: false, .. })
    ));
    assert_eq!(claim_at(ADSP + 0x1800), Some(Claim::Unclaimed));
    // the runs tile the program
    assert_eq!(map.first().unwrap().start, p[0].start);
    assert_eq!(map.last().unwrap().end, p[0].end);
    assert!(map.windows(2).all(|r| r[0].end == r[1].start));
}

// ---------------------------------------------------------------------------------------------------------------
// The section table

#[test]
fn the_section_table_is_checked_row_by_row() {
    let mut img = image();
    let w0 = Window::of(&img);
    let xor = |at: u32, words: u32| (0..words).fold(0u16, |a, k| a ^ w0.word(window_word(at) + k).unwrap());
    let row = |src: u32, dst: u32, len: u32, flags: u16, x: u16| {
        let mut r = Vec::new();
        for v in [src, dst, len] {
            r.extend_from_slice(&v.to_be_bytes());
        }
        r.extend_from_slice(&flags.to_be_bytes());
        r.extend_from_slice(&x.to_be_bytes());
        r
    };
    let mut t = 2u32.to_be_bytes().to_vec();
    t.extend(row(
        ADSP_TABLE_BASE + SECTION_AT,
        0x40100,
        SECTION_WORDS * 2,
        1,
        xor(SECTION_AT, SECTION_WORDS),
    ));
    t.extend(row(ADSP_TABLE_BASE + STAGE2_AT, 0x20100, 7, 1, 0x1234));
    put(&mut img, ADSP + ADSP_SECTION_TABLE, &t);
    let w = Window::of(&img);
    let p = dsp::programs(&img);
    let s = dsp::checked_sections(&w, &p[0], ADSP_SECTION_TABLE).unwrap();
    assert_eq!(s.len(), 2);
    assert_eq!(
        (s[0].flash, s[0].dst, s[0].len, s[0].flags, s[0].verified),
        (ADSP + SECTION_AT, 0x40100, SECTION_WORDS * 2, 1, true)
    );
    // an odd length counts its last word whole; a stored XOR that differs is not verified
    assert_eq!((s[1].len, s[1].verified), (7, false));
    // no table: a zero count
    assert!(dsp::checked_sections(&w, &p[0], 0x3000).is_none());
}
