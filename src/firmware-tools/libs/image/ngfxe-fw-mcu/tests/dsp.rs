// SPDX-License-Identifier: MPL-2.0

//! The DSP image reader on synthetic images built here, in code (never cut from firmware): a DCT-4 flash with an MCU
//! entry branch, the vector table, a reset handler written with `ngfxe-isa-c55x`'s encoder in the boot idiom the
//! firmware uses (zero-fill and paint loops over two tables each, a copy loop over `(src, dst, len)` records handed to
//! a word-copy routine that pads an odd length, the vector pointers, `IER` cleared, two calls, `B $`), its tables and
//! its sections. The reader must find every table by walking that code, classify the vectors from their targets, and
//! refuse a corrupt record with its reason (the negative control of `ngfxe-tests`' `dsp_image`, which reads the real
//! dies).

use ngfxe_fw_mcu::dsp::boot::TOP_BANK;
use ngfxe_fw_mcu::dsp::{BootError, DspError, Range, VectorClass, dsp_image};
use ngfxe_isa_c55x::encode::{encode, row_of};
use ngfxe_isa_c55x::operand::direct as dma;
use ngfxe_isa_c55x::table::Qual;

/// One item of a program: an instruction (its row's bits, fields, extension, qualifiers, and a label field it takes
/// from a label: the letter and the label's name) or a label.
enum It {
    I(
        &'static str,
        Vec<(u8, u32)>,
        Option<u32>,
        Vec<Qual>,
        Option<(u8, &'static str)>,
    ),
    Label(&'static str),
}

use It::{I, Label};

fn i(bits: &'static str, f: &[(u8, u32)]) -> It {
    I(bits, f.to_vec(), None, Vec::new(), None)
}

/// A two-pass assembler: lengths first (they never depend on a label's value), then the labels. A signed or unsigned
/// relative label counts from the end of the instruction (no pairs here); `P` takes the absolute address.
fn assemble(org: u32, items: &[It]) -> (Vec<u8>, Vec<(&'static str, u32)>) {
    let enc = |it: &It, labels: &[(&str, u32)], at: u32| -> Vec<u8> {
        let I(bits, f, ext, q, lab) = it else { return Vec::new() };
        let row = row_of(bits).unwrap_or_else(|| panic!("no row {bits}"));
        let mut fields = f.clone();
        let len0 = encode(row, &fields_with(&fields, *lab, 0), false, *ext, q)
            .unwrap()
            .bytes()
            .len() as u32;
        if let Some((letter, name)) = lab {
            let t = labels.iter().find(|(n, _)| n == name).map_or(0, |(_, a)| *a);
            let v = match letter {
                b'P' => t,
                _ => t.wrapping_sub(at + len0),
            };
            let w = ngfxe_isa_c55x::field::positions(&ngfxe_isa_c55x::ROWS[row], *letter).1;
            fields.push((*letter, v & ((1u32 << w) - 1)));
        }
        encode(row, &fields, false, *ext, q).unwrap().bytes().to_vec()
    };
    fn fields_with(f: &[(u8, u32)], lab: Option<(u8, &str)>, v: u32) -> Vec<(u8, u32)> {
        let mut out = f.to_vec();
        if let Some((l, _)) = lab {
            out.push((l, v));
        }
        out
    }
    // pass 1: addresses
    let mut labels = Vec::new();
    let mut at = org;
    for it in items {
        match it {
            Label(n) => labels.push((*n, at)),
            other => at += enc(other, &[], at).len() as u32,
        }
    }
    // pass 2: bytes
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
    (out, labels)
}

const MOV_K16_D: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
const MOV_K4_D: &str = "0011110E kkkkDDDD";
const MOV_K7_MDP05: &str = "0001011E xxxxxkkk kkkk0001";
const MOV_K7_MDP67: &str = "0001011E xxxxxkkk kkkk0010";
const MOV_K7_DPH: &str = "0001011E xxxxxkkk kkkk0000";
const MOV_DBL_AC: &str = "11101101 MMMMMMMM xxdd100g";
const BCC_L8: &str = "0000010E xCCCCCCC LLLLLLLL";
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
const B_L7: &str = "0100101E 0LLLLLLL";
const CALL_L16: &str = "0000100E LLLLLLLL LLLLLLLL";
const CALL_P24: &str = "01101100 PPPPPPPP PPPPPPPP PPPPPPPP";
const AND_K16: &str = "01111101 kkkkkkkk kkkkkkkk DDDDSSSS";
const SUB_SD: &str = "0010011E SSSSDDDD";
const MOV_SD: &str = "0010001E SSSSDDDD";
const MOV_TAX_CSR: &str = "0101001E SSSS1100";
const SFTL_ACC: &str = "0001000E ddss0111 xxhhhhhh";
const SFTS_ACC: &str = "0001000E ddss0101 xxhhhhhh";
const SFTS_M1: &str = "0100010E 01x0DDDD";
const SFTL_M1: &str = "0101000E DDDDx001";
const MOV_M_MDP67: &str = "11011100 MMMMMMMM 1110xx10";
const MOV_M_MDP05: &str = "11011100 MMMMMMMM 1101xx10";
const RPT_CSR: &str = "0100100E xxxxx000";
const MOV_K16_M: &str = "11111011 MMMMMMMM KKKKKKKK KKKKKKKK";
const MOV_K8_M: &str = "11100110 MMMMMMMM KKKKKKKK";
const ADD_K4: &str = "0100000E kkkkDDDD";
const MOV_S_M: &str = "1100SSSS MMMMMMMM";
const MOV_M_D: &str = "1010DDDD MMMMMMMM";
const PSH: &str = "0101000E SSSSx110";
const POP: &str = "0101000E DDDDx010";
const BTST_BADDR: &str = "11101100 MMMMMMMM SSSS100q";
const SUB_K16: &str = "01111100 KKKKKKKK KKKKKKKK DDDDSSSS";
const MOV_XY: &str = "10000000 mmmmmmnn nnnn01xx";
const NOP: &str = "0010000E";
const BCC_L4: &str = "01100lll lCCCCCCC";
const OR_SD: &str = "0010101E SSSSDDDD";
const RET: &str = "0100100E xxxxx100";
const RETI: &str = "0100100E xxxxx101";
const IDLE: &str = "01111010 xxxxxxxx xxxxxxxx xxxx110x";

// registers (FSSS/FDDD) and conditions
const AC0: u32 = 0;
const AC1: u32 = 1;
const AC2: u32 = 2;
const AC3: u32 = 3;
const T0: u32 = 4;
const T1: u32 = 5;
const AR0: u32 = 8;
const AR1: u32 = 9;
const AR2: u32 = 10;
const AR3: u32 = 11;
const AR6: u32 = 14;
const AR7: u32 = 15;
const COND_AC0_EQ0: u32 = 0b000_0000;
const COND_NOT_TC1: u32 = 0b111_0100;
/// `*ARn(#K16)` / `*ARn+` / `*ARn` operand bytes.
const fn ar_k16(n: u32) -> u32 {
    (n << 5) | 0b0_1101
}
const fn ar_inc(n: u32) -> u32 {
    (n << 5) | 0b0_0011
}
const fn ar_plain(n: u32) -> u32 {
    (n << 5) | 0b0_0001
}

/// A fill loop: `[start, end]` pairs from the tables at words `ta`, `tb` (page `0x40`), `value` into each.
fn fill_loop(n: &'static str, out: &'static str, ta: u32, tb: u32, value: u32) -> Vec<It> {
    let k = |t: u32| (t & 0xFFFF) as u16 as u32; // AR0 starts at 0: the K16 offset is the table's low half
    vec![
        i(MOV_K4_D, &[(b'k', 0), (b'D', AR0)]),
        Label(n),
        i(MOV_K7_MDP05, &[(b'k', 0x40)]),
        I(
            MOV_DBL_AC,
            vec![(b'M', ar_k16(0)), (b'd', 0)],
            Some(k(ta)),
            vec![],
            None,
        ),
        I(
            MOV_DBL_AC,
            vec![(b'M', ar_k16(0)), (b'd', 1)],
            Some(k(tb)),
            vec![],
            None,
        ),
        I(BCC_L8, vec![(b'C', COND_AC0_EQ0)], None, vec![], Some((b'L', out))),
        i(AND_K16, &[(b'k', 0xFFFF), (b'S', AC0), (b'D', AR6)]),
        i(SUB_SD, &[(b'S', AC0), (b'D', AC1)]),
        i(MOV_SD, &[(b'S', AC1), (b'D', AR3)]),
        i(MOV_TAX_CSR, &[(b'S', AR3)]),
        i(SFTL_ACC, &[(b'd', 0), (b's', 0), (b'h', 0x30)]),
        i(AND_K16, &[(b'k', 0xFFFF), (b'S', AC0), (b'D', AR2)]),
        I(MOV_M_MDP67, vec![(b'M', dma(0x12))], None, vec![Qual::Mmap], None),
        i(RPT_CSR, &[]),
        I(MOV_K16_M, vec![(b'M', ar_inc(6)), (b'K', value)], None, vec![], None),
        i(ADD_K4, &[(b'k', 2), (b'D', AR0)]),
        I(B_L16, vec![], None, vec![], Some((b'L', n))),
        Label(out),
    ]
}

/// The word-copy routine: `(AC0 = src, AC1 = dst, AC2 = len)` bytes, an odd last byte padded with `0x20`.
fn copy_routine() -> Vec<It> {
    vec![
        Label("copy"),
        i(PSH, &[(b'S', AR7)]),
        i(MOV_SD, &[(b'S', AC0), (b'D', AC3)]),
        i(SFTS_M1, &[(b'D', AC3)]),
        i(AND_K16, &[(b'k', 0xFFFF), (b'S', AC3), (b'D', AR7)]),
        i(SFTS_ACC, &[(b'd', 0), (b's', 0), (b'h', 0x2F)]),
        i(AND_K16, &[(b'k', 0xFFFF), (b'S', AC0), (b'D', AR0)]),
        I(MOV_M_MDP67, vec![(b'M', dma(0x10))], None, vec![Qual::Mmap], None),
        i(MOV_SD, &[(b'S', AC1), (b'D', AC3)]),
        i(SFTS_M1, &[(b'D', AC3)]),
        i(AND_K16, &[(b'k', 0xFFFF), (b'S', AC3), (b'D', AR2)]),
        i(SFTS_ACC, &[(b'd', 1), (b's', 1), (b'h', 0x2F)]),
        i(AND_K16, &[(b'k', 0xFFFF), (b'S', AC1), (b'D', AR0)]),
        I(MOV_M_MDP05, vec![(b'M', dma(0x10))], None, vec![Qual::Mmap], None),
        i(BTST_BADDR, &[(b'M', dma(0)), (b'S', AC2), (b'q', 0)]),
        i(SFTL_M1, &[(b'D', AC2)]),
        i(SUB_K16, &[(b'K', 1), (b'S', AC2), (b'D', AR1)]),
        i(MOV_TAX_CSR, &[(b'S', AR1)]),
        i(RPT_CSR, &[]),
        i(MOV_XY, &[(b'm', (7 << 3) | 1), (b'n', (2 << 3) | 1)]),
        i(NOP, &[]),
        I(BCC_L4, vec![(b'C', COND_NOT_TC1)], None, vec![], Some((b'l', "skip"))),
        i(MOV_K16_D, &[(b'K', 0x20), (b'D', T0)]),
        i(MOV_M_D, &[(b'M', ar_plain(7)), (b'D', T1)]),
        i(AND_K16, &[(b'k', 0xFF00), (b'S', T1), (b'D', T1)]),
        i(OR_SD, &[(b'S', T1), (b'D', T0)]),
        i(MOV_S_M, &[(b'S', T0), (b'M', ar_plain(2))]),
        Label("skip"),
        i(MOV_K7_MDP05, &[(b'k', 0)]),
        i(MOV_K7_MDP67, &[(b'k', 0)]),
        i(POP, &[(b'D', AR7)]),
        i(RET, &[]),
    ]
}

/// A synthetic image and what it must read as.
struct Synth {
    image: Vec<u8>,
    sections: Vec<(u32, u32, u32)>,
    zero: Vec<(u32, u32)>,
}

const FLASH: u32 = 0x0100_0000;
const PROG: u32 = 0x0080_0000;
const REGION_END: u32 = 0x0101_0000; // the MCU entry: the region is 0x01000104..0x0100FFFF

/// Builds the image: `records` are the copy table's `(src, dst, len)` (the sources are the image's own bytes).
fn synth(corrupt: Option<(usize, u32, u32, u32)>) -> Synth {
    let mut img = vec![0xFFu8; (REGION_END - FLASH) as usize + 0x100];
    // the MCU entry branch at 0x01000100 (an ARM B to REGION_END)
    let imm = (REGION_END - (FLASH + 0x108)) >> 2;
    img[0x100..0x104].copy_from_slice(&(0xEA00_0000 | imm).to_be_bytes());
    img[0x104..0x106].copy_from_slice(&0x00FEu16.to_be_bytes());
    // the handler at 0x01002000 (XIP), the tables at 0x01004000 (data word 0x402000), section sources after them
    let handler = PROG + 0x2000;
    let tables = 0x0040_2000u32; // data words
    let ta = tables;
    let tb = tables + 0x10;
    let tc = tables + 0x20;
    let tcopy = tables + 0x30;
    // the sources: an internal-RAM section of odd length holding a live handler and a stub; the vector table's copy
    let isr_src = PROG + 0x6000; // flash 0x01006000
    let isr_dst = 0x0001_C000u32;
    let (isr, isr_labels) = assemble(
        isr_dst,
        &[
            Label("live"),
            i(MOV_K4_D, &[(b'k', 1), (b'D', AR0)]),
            i(RETI, &[]),
            Label("stub"),
            i(NOP, &[]),
            i(NOP, &[]),
            i(RETI, &[]),
            i(NOP, &[]), // an odd-length tail: 9 bytes
        ],
    );
    let live = isr_labels.iter().find(|l| l.0 == "live").unwrap().1;
    let stub = isr_labels.iter().find(|l| l.0 == "stub").unwrap().1;
    let off = |prog: u32| (prog - PROG) as usize;
    img[off(isr_src)..off(isr_src) + isr.len()].copy_from_slice(&isr);
    let mut records = vec![
        (PROG + 0x106, 0x0042_0100u32, 254u32),
        (isr_src, isr_dst, isr.len() as u32),
    ];
    if let Some((k, s, d, n)) = corrupt {
        records[k] = (s, d, n);
    }
    // the vectors: v0 the handler, v2 live, v3 a stub in the copied section, the rest the stub too
    for v in 0..32u32 {
        let t = match v {
            0 => handler,
            2 => live,
            _ => stub,
        };
        let at = 0x106 + 8 * v as usize;
        img[at] = 0x6A;
        img[at + 1..at + 4].copy_from_slice(&t.to_be_bytes()[1..]);
        img[at + 4..at + 8].copy_from_slice(&[0x20; 4]);
    }
    // the tables
    let put32 = |img: &mut Vec<u8>, word: u32, v: u32| {
        let b = (FLASH + 2 * (word - 0x40_0000) - FLASH) as usize;
        img[b..b + 4].copy_from_slice(&v.to_be_bytes());
    };
    let zero = vec![(0x80u32, 0x1FFu32), (0x2000u32, 0x2FFFu32)];
    let paint_end = [0x3FFu32, 0x3FFFu32];
    for (k, (s, e)) in zero.iter().enumerate() {
        put32(&mut img, ta + 2 * k as u32, *s);
        put32(&mut img, tb + 2 * k as u32, *e);
        put32(&mut img, tc + 2 * k as u32, paint_end[k]);
    }
    // each table ends in a zero entry, which the terminating iteration reads from all three
    for t in [ta, tb, tc] {
        put32(&mut img, t + 2 * zero.len() as u32, 0);
    }
    for (k, (s, d, n)) in records.iter().enumerate() {
        put32(&mut img, tcopy + 6 * k as u32, *s);
        put32(&mut img, tcopy + 6 * k as u32 + 2, *d);
        put32(&mut img, tcopy + 6 * k as u32 + 4, *n);
    }
    put32(&mut img, tcopy + 6 * records.len() as u32, 0);
    // main: an IDLE (the walker does not model it: the call is opaque)
    let main = PROG + 0x5000;
    let (m, _) = assemble(
        main,
        &[
            i(IDLE, &[]),
            I(B_L7, vec![], None, vec![], Some((b'L', "x"))),
            Label("x"),
        ],
    );
    img[off(main)..off(main) + m.len()].copy_from_slice(&m);
    // the handler
    let mut items = vec![
        i(MOV_K7_DPH, &[(b'k', 0)]),
        i(MOV_K7_MDP05, &[(b'k', 0)]),
        i(MOV_K7_MDP67, &[(b'k', 0)]),
    ];
    items.extend(fill_loop("z", "zo", ta, tb, 0));
    items.extend(fill_loop("p", "po", tb, tc, 0x951B));
    items.extend(vec![
        i(MOV_K4_D, &[(b'k', 0), (b'D', AR6)]),
        Label("c"),
        i(MOV_K7_MDP67, &[(b'k', 0x40)]),
        I(
            MOV_DBL_AC,
            vec![(b'M', ar_k16(6)), (b'd', 0)],
            Some(tcopy & 0xFFFF),
            vec![],
            None,
        ),
        i(ADD_K4, &[(b'k', 2), (b'D', AR6)]),
        I(
            MOV_DBL_AC,
            vec![(b'M', ar_k16(6)), (b'd', 1)],
            Some(tcopy & 0xFFFF),
            vec![],
            None,
        ),
        i(ADD_K4, &[(b'k', 2), (b'D', AR6)]),
        I(
            MOV_DBL_AC,
            vec![(b'M', ar_k16(6)), (b'd', 2)],
            Some(tcopy & 0xFFFF),
            vec![],
            None,
        ),
        i(ADD_K4, &[(b'k', 2), (b'D', AR6)]),
        I(BCC_L8, vec![(b'C', COND_AC0_EQ0)], None, vec![], Some((b'L', "co"))),
        i(MOV_K7_MDP67, &[(b'k', 0)]),
        I(CALL_L16, vec![], None, vec![], Some((b'L', "copy"))),
        I(B_L16, vec![], None, vec![], Some((b'L', "c"))),
        Label("co"),
        i(MOV_K16_D, &[(b'K', 0x4201), (b'D', AR0)]),
        I(
            MOV_S_M,
            vec![(b'S', AR0), (b'M', dma(0x49))],
            None,
            vec![Qual::Mmap],
            None,
        ),
        I(
            MOV_S_M,
            vec![(b'S', AR0), (b'M', dma(0x4A))],
            None,
            vec![Qual::Mmap],
            None,
        ),
        I(
            MOV_K8_M,
            vec![(b'M', dma(0x00)), (b'K', 0)],
            None,
            vec![Qual::Mmap],
            None,
        ),
        I(
            MOV_K8_M,
            vec![(b'M', dma(0x45)), (b'K', 0)],
            None,
            vec![Qual::Mmap],
            None,
        ),
        I(CALL_P24, vec![(b'P', 0x0001_E000)], None, vec![], None),
        I(CALL_P24, vec![(b'P', main)], None, vec![], None),
        Label("end"),
        I(B_L7, vec![], None, vec![], Some((b'L', "end"))),
    ]);
    items.extend(copy_routine());
    let (code, _) = assemble(handler, &items);
    img[off(handler)..off(handler) + code.len()].copy_from_slice(&code);
    Synth {
        image: img,
        sections: records,
        zero,
    }
}

#[test]
fn a_synthetic_image_reads_as_it_was_built() {
    let s = synth(None);
    let d = dsp_image(&s.image).unwrap();
    assert_eq!(
        (d.region.start, d.region.end, d.region.len()),
        (0x0100_0104, REGION_END, REGION_END - 0x0100_0104)
    );
    let b = &d.boot;
    assert_eq!(b.copy_table, 0x0040_2030);
    let got: Vec<(u32, u32, u32)> = b.sections.iter().map(|x| (x.src, x.dst, x.len)).collect();
    assert_eq!(got, s.sections);
    assert_eq!(
        b.sections.iter().map(|x| x.padded).collect::<Vec<_>>(),
        [false, true],
        "the odd section is padded"
    );
    assert_eq!(
        b.sections.iter().map(|x| x.pad).collect::<Vec<_>>(),
        [None, Some(0x20)],
        "with the routine's 0x20"
    );
    assert_eq!(b.fills.len(), 2);
    assert_eq!((b.fills[0].value, b.fills[0].tables), (0, (0x40_2000, 0x40_2010)));
    let zero: Vec<(u32, u32)> = b.fills[0].ranges.iter().map(|r| (r.start, r.end)).collect();
    assert_eq!(zero, s.zero);
    assert_eq!((b.fills[1].value, b.fills[1].tables), (0x951B, (0x40_2010, 0x40_2020)));
    assert_eq!(
        b.fills[1].ranges[1],
        Range {
            start: 0x2FFF,
            end: 0x3FFF
        }
    );
    assert_eq!((b.ivpd, b.ivph, b.ier_cleared), (Some(0x4201), Some(0x4201), true));
    assert_eq!((b.init, b.main), (Some(0x0001_E000), Some(PROG + 0x5000)));
    assert!(b.cinit.is_none());
    // the vectors, classified from their targets through the copied section
    assert_eq!(d.vectors[0].class, VectorClass::Reset);
    assert_eq!(d.vectors[2].class, VectorClass::Live);
    assert!(d.vectors.iter().skip(3).all(|v| v.class == VectorClass::Stub));
    assert_eq!(d.vectors[1].class, VectorClass::Stub);
}

#[test]
fn a_corrupt_copy_table_record_is_refused_with_its_reason() {
    // a record whose source lies outside the DSP region
    let s = synth(Some((1, PROG + 0x20_0000, 0x0001_C000, 8)));
    match dsp_image(&s.image) {
        Err(DspError::Boot(BootError::Record { index, why })) => {
            assert_eq!((index, why), (1, "the source lies outside the DSP region"));
        }
        other => panic!("not refused: {other:?}"),
    }
    // two destinations that overlap
    let s = synth(Some((1, PROG + 0x6000, 0x0042_0120, 8)));
    assert!(matches!(
        dsp_image(&s.image),
        Err(DspError::Boot(BootError::Record {
            index: 0 | 1,
            why: "two destinations overlap"
        }))
    ));
    // a destination in the flash window
    let s = synth(Some((1, PROG + 0x6000, PROG + 0x9000, 8)));
    assert!(matches!(
        dsp_image(&s.image),
        Err(DspError::Boot(BootError::Record {
            index: 1,
            why: "the destination lies in the flash window"
        }))
    ));
}

/// The top bank: a section copied to the last 8 KiB of the program space is read, and the walk says the program needs
/// the bank there; one that starts below it, in the flash window, is refused.
#[test]
fn a_section_copied_to_the_top_bank_is_read_and_reported() {
    let d = dsp_image(&synth(None).image).unwrap();
    assert!(
        !d.boot.copies_to_top_bank(),
        "the internal RAM and a small bank below the window"
    );
    let s = synth(Some((1, PROG + 0x6000, TOP_BANK.0, 8)));
    let d = dsp_image(&s.image).unwrap();
    assert_eq!((d.boot.sections[1].dst, d.boot.sections[1].len), (0x00FF_E000, 8));
    assert!(d.boot.copies_to_top_bank());
    let s = synth(Some((1, PROG + 0x6000, TOP_BANK.0 - 4, 8)));
    let r = dsp_image(&s.image);
    assert!(
        matches!(
            r,
            Err(DspError::Boot(BootError::Record {
                index: 1,
                why: "the destination lies in the flash window"
            }))
        ),
        "{r:?}"
    );
}

#[test]
fn an_image_without_an_entry_or_a_table_is_refused() {
    let mut s = synth(None);
    s.image[0x100] = 0x00; // no ARM B at the entry
    assert!(matches!(dsp_image(&s.image), Err(DspError::NoEntry)));
    let mut s = synth(None);
    s.image[0x105] = 0xFC; // a vector table of another size
    assert!(matches!(dsp_image(&s.image), Err(DspError::TableBytes(0x00FC))));
    // a handler that is not code: an unassigned head (88h: 8Ah-8Fh are the Lead3's soft-dual packets, the delta
    // register's L3-SD-FAMILY, 88h stays unassigned, L3-SD-88)
    let mut s = synth(None);
    s.image[0x2000] = 0x88;
    assert!(matches!(
        dsp_image(&s.image),
        Err(DspError::Boot(BootError::Undecoded {
            at: 0x0080_2000,
            head: 0x88
        }))
    ));
}
