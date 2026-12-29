// SPDX-License-Identifier: MPL-2.0

//! The A unit's rows, each checked against its SPRU374G page's operation text (not the page's worked example, which
//! `tests/examples.rs` runs).

mod support;

use ngfxe_cpu_c55x::status::Mode;
use ngfxe_cpu_c55x::{BusFault, Config, StackMode, Stop, Unmapped};
use ngfxe_emu_core::AddrSpace;
use ngfxe_isa_c55x::table::Qual;
use support::a_unit::{self, ABS23, ar, core, core_c54cm, dma, forget, set, step, stop, xy};
use support::{Asm, PORT16, core_with, run};

/// One instruction on the Lead3.
fn one(
    bits: &str,
    fields: &[(u8, u32)],
    ext: Option<u32>,
    q: &[Qual],
) -> (a_unit::Core, support::Recorder<ngfxe_cpu_c55x::BareBus>) {
    let mut a = Asm::default();
    a.ins(bits, fields, ext, q);
    core(Config::lead3(), &a)
}

/// Pokes data word `w`.
fn poke(c: &mut a_unit::Core, bus: &mut support::Recorder<ngfxe_cpu_c55x::BareBus>, w: u32, v: u16) {
    c.poke(bus, w, v).unwrap();
}

/// Peeks data word `w`.
fn peek(c: &mut a_unit::Core, bus: &mut support::Recorder<ngfxe_cpu_c55x::BareBus>, w: u32) -> u16 {
    c.peek(bus, w).unwrap()
}

// ---- the A-unit ALU ------------------------------------------------------------------------------------------------

#[test]
fn aadd_asub_amov_between_registers() {
    // AADD TAx, TAy: TAy + TAx, TAx signed (p. 5-3); both opcodes (the pair positions) do the same
    for bits in ["0001010E SSSSxxxx DDDD0000", "0001010E SSSSxxxx DDDD1000"] {
        let (mut c, mut bus) = one(bits, &[(b'S', 4), (b'D', 9)], None, &[]); // AADD T0, AR1
        (c.regs_mut().t[0], c.regs_mut().ar[1]) = (0xFFFE, 0x1000);
        step(&mut c, &mut bus);
        assert_eq!(c.regs().ar[1], 0x0FFE, "{bits}");
    }
    // ASUB T1, T0: T0 - T1 (p. 5-82), modulo 64K
    for bits in ["0001010E SSSSxxxx DDDD0010", "0001010E SSSSxxxx DDDD1010"] {
        let (mut c, mut bus) = one(bits, &[(b'S', 5), (b'D', 4)], None, &[]);
        (c.regs_mut().t[0], c.regs_mut().t[1]) = (5, 7);
        step(&mut c, &mut bus);
        assert_eq!(c.regs().t[0], 0xFFFE, "{bits}");
    }
    // AMOV AR2, T3 (p. 5-69)
    for bits in ["0001010E SSSSxxxx DDDD0001", "0001010E SSSSxxxx DDDD1001"] {
        let (mut c, mut bus) = one(bits, &[(b'S', 10), (b'D', 7)], None, &[]);
        c.regs_mut().ar[2] = 0xBEEF;
        step(&mut c, &mut bus);
        assert_eq!(c.regs().t[3], 0xBEEF, "{bits}");
    }
    // an accumulator is no TAx
    let (mut c, mut bus) = one("0001010E SSSSxxxx DDDD0000", &[(b'S', 0), (b'D', 9)], None, &[]);
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
}

#[test]
fn the_p8_forms_take_an_unsigned_constant() {
    // AADD P8, TAx (p. 5-5): AR1 = FFF0h + 200 = 00B8h; ASUB #1, T2 from 0: FFFFh; AMOV #80h, AR4: 0080h (p. 5-70)
    let run = |bits: &str, d: u32, p: u32, before: u16| {
        let (mut c, mut bus) = one(bits, &[(b'P', p), (b'D', d)], None, &[]);
        let r = c.regs_mut();
        (r.ar[1], r.t[2], r.ar[4]) = (before, before, before);
        step(&mut c, &mut bus);
        let r = c.regs();
        match d {
            9 => r.ar[1],
            6 => r.t[2],
            _ => r.ar[4],
        }
    };
    assert_eq!(run("0001010E PPPPPPPP DDDD0100", 9, 200, 0xFFF0), 0x00B8);
    assert_eq!(run("0001010E PPPPPPPP DDDD1100", 9, 200, 0xFFF0), 0x00B8); // not-a-model-name: an opcode bit pattern
    assert_eq!(run("0001010E PPPPPPPP DDDD0110", 6, 1, 0), 0xFFFF);
    assert_eq!(run("0001010E PPPPPPPP DDDD1110", 6, 0xFF, 0x0100), 0x0001); // not-a-model-name: an opcode bit pattern
    assert_eq!(run("0001010E PPPPPPPP DDDD0101", 12, 0x80, 0x1234), 0x0080);
    assert_eq!(run("0001010E PPPPPPPP DDDD1101", 12, 0xFF, 0x1234), 0x00FF); // not-a-model-name: an opcode bit pattern
    // AMOV D16, TAx (p. 5-71): the 16-bit constant
    let (mut c, mut bus) = one(
        "01110111 AAAAAAAA AAAAAAAA DDDDxxxx",
        &[(b'A', 0xFFFF), (b'D', 5)],
        None,
        &[],
    );
    step(&mut c, &mut bus);
    assert_eq!(c.regs().t[1], 0xFFFF);
}

#[test]
fn aadd_and_asub_move_a_circular_destination_inside_its_buffer() {
    // "If the destination register is an auxiliary register and ARnLC = 1, the circular buffer management controls
    // the result" (pp. 5-2, 5-81): BK03 = 10 (N = 4): 8 + 5 = 13 -> 3; 2 - 5 = -3 -> 7
    let run = |bits: &str, p: u32, from: u16, setup: &dyn Fn(&mut a_unit::Core)| {
        let (mut c, mut bus) = one(bits, &[(b'P', p), (b'D', 9)], None, &[]);
        set(&mut c, Mode::Ar1lc, true);
        (c.regs_mut().bk[0], c.regs_mut().ar[1]) = (10, from);
        setup(&mut c);
        step(&mut c, &mut bus);
        c.regs().ar[1]
    };
    assert_eq!(run("0001010E PPPPPPPP DDDD0100", 5, 8, &|_| {}), 3);
    assert_eq!(run("0001010E PPPPPPPP DDDD0110", 5, 2, &|_| {}), 7);
    // AMOV is not ("affected by none", p. 5-68)
    assert_eq!(run("0001010E PPPPPPPP DDDD0101", 13, 0, &|_| {}), 13);
    // with ARnLC clear the move is linear
    assert_eq!(
        run("0001010E PPPPPPPP DDDD0100", 5, 8, &|c| set(c, Mode::Ar1lc, false)),
        13
    );
    // AADD TAx, ARy: the source signed, the wrap downwards: 1 + (-3) -> 8
    let (mut c, mut bus) = one("0001010E SSSSxxxx DDDD0000", &[(b'S', 4), (b'D', 9)], None, &[]);
    set(&mut c, Mode::Ar1lc, true);
    let r = c.regs_mut();
    (r.bk[0], r.ar[1], r.t[0]) = (10, 1, 0xFFFD);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ar[1], 8);
    // C54CM = 1: BK03 for AR4-AR7 (p. 5-3): AR5 at 3 + 2 wraps in BK03 = 4, not BK47 = 100
    for (c54cm, want) in [(true, 1u16), (false, 5)] {
        let mut a = Asm::default();
        a.ins("0001010E PPPPPPPP DDDD0100", &[(b'P', 2), (b'D', 13)], None, &[]);
        let (mut c, mut bus) = core_c54cm(Config::lead3(), c54cm, &a);
        set(&mut c, Mode::Ar5lc, true);
        let r = c.regs_mut();
        (r.bk[0], r.bk[1], r.ar[5]) = (4, 100, 3);
        step(&mut c, &mut bus);
        assert_eq!(c.regs().ar[5], want, "C54CM {c54cm}");
    }
}

#[test]
fn the_reader_of_a_full_ring_steps_back_by_the_whole_buffer() {
    // L3-CIRC-STEP: a ring of 41 words keeps its write index and its fill; its reader finds the oldest word by
    // ASUB T0, AR4 with T0 the fill. Full, the fill is BK47 and the oldest word lies at the write index
    for cfg in [Config::lead3(), Config::rev2()] {
        for write in [0u16, 17, 40] {
            for fill in [0u16, 1, 40, 41] {
                let (mut c, mut bus) = asub_ar4(cfg, 41, write, fill);
                step(&mut c, &mut bus);
                assert_eq!(c.regs().ar[4], (write + 41 - fill) % 41, "write {write}, fill {fill}");
            }
        }
    }
    // a word more is beyond the rule and stops
    for write in [0, 17] {
        let (mut c, mut bus) = asub_ar4(Config::lead3(), 41, write, 42);
        assert!(
            matches!(stop(&mut c, &mut bus), Stop::Invalid(w) if w.contains("§6.11.2")),
            "a step of 42 in 41 words from {write}"
        );
    }
}

/// `ASUB T0, AR4` on a core of `cfg`, AR4 circular in BK47 = `bk` words, at index `at` and with T0 = `t0`.
fn asub_ar4(cfg: Config, bk: u16, at: u16, t0: u16) -> (a_unit::Core, support::Recorder<ngfxe_cpu_c55x::BareBus>) {
    let mut a = Asm::default();
    a.ins("0001010E SSSSxxxx DDDD0010", &[(b'S', 4), (b'D', 12)], None, &[]);
    let (mut c, bus) = core(cfg, &a);
    set(&mut c, Mode::Ar4lc, true);
    let r = c.regs_mut();
    (r.bk, r.ar[4], r.t[0]) = ([10, bk, 0], at, t0);
    (c, bus)
}

#[test]
fn a_step_of_the_ring_and_two_words_steps_two_words_back() {
    // R2-CIRC-STEP: the filter of a music decoder moves four pointers in a ring of 400h words by ASUB with 402h, two
    // words back, and with 3FEh, two words on. Its 402h comes at the indices 2 to 3FEh of the ring
    for at in (2..=0x3FE).step_by(2) {
        let (mut c, mut bus) = asub_ar4(Config::rev2(), 0x400, at, 0x402);
        step(&mut c, &mut bus);
        assert_eq!(c.regs().ar[4], at - 2, "402h back from {at:X}h");
        let (mut c, mut bus) = asub_ar4(Config::rev2(), 0x400, at, 0x3FE);
        step(&mut c, &mut bus);
        assert_eq!(c.regs().ar[4], (at + 2) % 0x400, "3FEh back from {at:X}h");
    }
    // one comparison and one correction, whatever they leave of the ring: up from its last word to past its end, and
    // back from outside it with no correction (R2-CIRC-INDEX); the high bits are kept
    for (at, t0, want) in [
        (0x3FF, 0xFBFE, 0x401),
        (0x500, 0x402, 0x0FE),
        (0x2BFF, 0xFC00, 0x2BFF),
        (0x2860, 0x402, 0x285E),
    ] {
        let (mut c, mut bus) = asub_ar4(Config::rev2(), 0x400, at, t0);
        step(&mut c, &mut bus);
        assert_eq!(c.regs().ar[4], want, "{t0:04X} back from {at:04X}");
    }
    // an index the correction leaves below 0 or above its bits (7FFh here) stops, and any step of more than the ring
    // on the Lead3
    for (cfg, at, t0) in [
        (Config::rev2(), 0, 0x402),
        (Config::rev2(), 1, 0x402),
        (Config::rev2(), 0x7FF, 0xFBFE),
        (Config::lead3(), 0x60, 0x402),
    ] {
        let (mut c, mut bus) = asub_ar4(cfg, 0x400, at, t0);
        assert!(
            matches!(stop(&mut c, &mut bus), Stop::Invalid(w) if w.contains("§6.11.2")),
            "{:?}: {t0:04X} back from {at:04X}",
            cfg.page
        );
        assert_eq!(c.regs().ar[4], at);
    }
}

#[test]
fn a_pointer_at_its_rings_size_steps_back_into_it() {
    // R2-CIRC-INDEX's evidence, the filter of a music decoder: a ring of BK03 = 400h words, its place 3C0h, and AR3 set
    // to the place and 40h by a plain ADD, which is the ring's size; ASUB T2, AR3 takes the 40h off again
    for cfg in [Config::rev2(), Config::lead3()] {
        let mut a = Asm::default();
        a.ins("0001010E SSSSxxxx DDDD0010", &[(b'S', 6), (b'D', 11)], None, &[]);
        let (mut c, mut bus) = core(cfg, &a);
        set(&mut c, Mode::Ar3lc, true);
        let r = c.regs_mut();
        (r.bk, r.ar[3], r.t[2]) = ([0x400, 0x400, 0], 0x400, 0x40);
        step(&mut c, &mut bus);
        assert_eq!(c.regs().ar[3], 0x3C0, "{:?}", cfg.page);
    }
}

#[test]
fn aadd_k8_sp_moves_ssp_in_revision_2s_32_bit_stack_only() {
    // p. 5-6: SP + K8 sign-extended; SSP too in revision 2's 32-bit configuration. The Lead3 moves SP alone: its SSP
    // follows the stack operations only (the firmware's vector-9 and vector-10 handlers and main's large frame; a push
    // still moves both)
    let mut a = Asm::default();
    a.ins("0100111E KKKKKKKK", &[(b'K', 0xFD)], None, &[]); // AADD #-3, SP
    a.ins("0101000E SSSSx110", &[(b'S', 4)], None, &[]); // PSH T0
    for (cfg, stack, ssp) in [
        (Config::rev2(), StackMode::Single32, 0x1FFD_u16),
        (Config::rev2(), StackMode::DualSlow, 0x2000),
        (Config::lead3(), StackMode::Single32, 0x2000),
        (Config::lead3(), StackMode::DualSlow, 0x2000),
    ] {
        let (mut c, mut bus) = core(cfg, &a);
        let r = c.regs_mut();
        (r.stack, r.sp, r.ssp) = (stack, 0x1000, 0x2000);
        step(&mut c, &mut bus);
        assert_eq!((c.regs().sp, c.regs().ssp), (0x0FFD, ssp), "{:?} {stack:?}", cfg.page);
        step(&mut c, &mut bus);
        let pushed = if stack == StackMode::Single32 { ssp - 1 } else { ssp };
        assert_eq!(
            (c.regs().sp, c.regs().ssp),
            (0x0FFC, pushed),
            "a push after it, {:?} {stack:?}",
            cfg.page
        );
    }
}

#[test]
fn amar_modifies_without_an_access() {
    // AMAR *(AR3 + T0) (p. 5-54): AR3 + T0, no data access; AMAR @5 changes nothing
    let (mut c, mut bus) = one("10110100 MMMMMMMM", &[(b'M', ar(3, 0b0011))], None, &[]);
    (c.regs_mut().ar[3], c.regs_mut().t[0]) = (0x0100, 0x0010);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ar[3], bus.reads.len(), bus.writes.len()), (0x0110, 0, 0));
    let (mut c, mut bus) = one("10110100 MMMMMMMM", &[(b'M', dma(5))], None, &[]);
    let before = *c.regs();
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ar, c.regs().cdp, bus.reads.len()), (before.ar, before.cdp, 0));
    // AMAR *AR3+, *AR4-, *CDP+ (p. 5-57): three modifications in one cycle
    let (mut c, mut bus) = one(
        "10000101 mmmmmmnn nnnn10cc xxxxxxxx",
        &[(b'm', xy(3, 1)), (b'n', xy(4, 2)), (b'c', 1)],
        None,
        &[],
    );
    let r = c.regs_mut();
    (r.ar[3], r.ar[4], r.cdp) = (0x10, 0x20, 0x30);
    step(&mut c, &mut bus);
    let r = c.regs();
    assert_eq!((r.ar[3], r.ar[4], r.cdp, bus.reads.len()), (0x11, 0x1F, 0x31, 0));
}

#[test]
fn cmp_and_band_set_tcx() {
    // CMP Smem == K16, TCx (p. 5-135): equality with the signed constant; BAND Smem, k16, TCx (p. 5-89): a shared bit
    let tc = |bits: &str, letter: u8, k: u32, word: u16, m: Mode| {
        let (mut c, mut bus) = one(bits, &[(b'M', ar(3, 0)), (letter, k)], None, &[]);
        set(&mut c, Mode::Tc1, true);
        set(&mut c, Mode::Tc2, true);
        c.regs_mut().ar[3] = 0x0300;
        poke(&mut c, &mut bus, 0x0300, word);
        step(&mut c, &mut bus);
        (c.mode(m), c.mode(if m == Mode::Tc1 { Mode::Tc2 } else { Mode::Tc1 }))
    };
    let cmp1 = "11110000 MMMMMMMM KKKKKKKK KKKKKKKK";
    let cmp2 = "11110001 MMMMMMMM KKKKKKKK KKKKKKKK";
    assert_eq!(tc(cmp1, b'K', 0x8001, 0x8001, Mode::Tc1), (true, true));
    assert_eq!(tc(cmp1, b'K', 0x8000, 0x8001, Mode::Tc1), (false, true));
    assert_eq!(tc(cmp2, b'K', 0x0000, 0x0000, Mode::Tc2), (true, true));
    assert_eq!(tc(cmp2, b'K', 0x0001, 0x0000, Mode::Tc2), (false, true));
    let band1 = "11110010 MMMMMMMM kkkkkkkk kkkkkkkk";
    let band2 = "11110011 MMMMMMMM kkkkkkkk kkkkkkkk";
    assert_eq!(tc(band1, b'k', 0x0060, 0x0040, Mode::Tc1), (true, true));
    assert_eq!(tc(band1, b'k', 0x0020, 0x0040, Mode::Tc1), (false, true));
    assert_eq!(tc(band2, b'k', 0x8000, 0x8000, Mode::Tc2), (true, true));
    assert_eq!(tc(band2, b'k', 0x7FFF, 0x8000, Mode::Tc2), (false, true));
}

// ---- CPU registers -------------------------------------------------------------------------------------------------

#[test]
fn the_tax_to_cpu_register_moves() {
    // MOV TAx, reg (Table 5-3, p. 5-277): SP and SSP loaded (noted written), BRC1 loads BRS1 too
    let cases: [(&str, u8); 6] = [
        ("0101001E SSSS1000", 0),
        ("0101001E SSSS1001", 1),
        ("0101001E SSSS1010", 2),
        ("0101001E SSSS1100", 3), // not-a-model-name: an opcode bit pattern
        ("0101001E SSSS1101", 4), // not-a-model-name: an opcode bit pattern
        ("0101001E SSSS1110", 5), // not-a-model-name: an opcode bit pattern
    ];
    for (bits, which) in cases {
        let (mut c, mut bus) = one(bits, &[(b'S', 11)], None, &[]); // AR3
        c.regs_mut().ar[3] = 0x4321;
        step(&mut c, &mut bus);
        let r = c.regs();
        let got = [r.sp, r.ssp, r.cdp, r.csr, r.brc[1], r.brc[0]][usize::from(which)];
        assert_eq!(got, 0x4321, "{bits}");
        if which == 4 {
            assert_eq!(r.brs1, 0x4321, "BRS1 follows BRC1");
        }
        if which < 2 {
            assert!(if which == 0 { r.sp_init } else { r.ssp_init });
        }
    }
    // in the 32-bit stack a load of SP leaves SSP (a load, not a move) [S]
    let (mut c, mut bus) = one("0101001E SSSS1000", &[(b'S', 4)], None, &[]);
    let r = c.regs_mut();
    (r.stack, r.t[0], r.ssp) = (StackMode::Single32, 0x0800, 0x0900);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().sp, c.regs().ssp), (0x0800, 0x0900));
    // an accumulator is no TAx
    let (mut c, mut bus) = one("0101001E SSSS1000", &[(b'S', 2)], None, &[]);
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
}

#[test]
fn the_cpu_register_to_tax_moves() {
    // MOV reg, TAx (Table 5-4, p. 5-279)
    let cases: [(&str, usize); 6] = [
        ("0100010E 1000DDDD", 0),
        ("0100010E 1001DDDD", 1),
        ("0100010E 1010DDDD", 2),
        ("0100010E 1100DDDD", 3), // not-a-model-name: an opcode bit pattern
        ("0100010E 1101DDDD", 4), // not-a-model-name: an opcode bit pattern
        ("0100010E 1110DDDD", 5), // not-a-model-name: an opcode bit pattern
    ];
    for (bits, which) in cases {
        let (mut c, mut bus) = one(bits, &[(b'D', 6)], None, &[]); // T2
        let r = c.regs_mut();
        (r.sp, r.ssp, r.cdp, r.brc, r.rptc) = (0x1111, 0x2222, 0x3333, [0x4444, 0x5555], 0x6666);
        step(&mut c, &mut bus);
        assert_eq!(
            c.regs().t[2],
            [0x1111, 0x2222, 0x3333, 0x4444, 0x5555, 0x6666][which],
            "{bits}"
        );
    }
}

#[test]
fn reta_and_cfct_to_and_from_a_long_word() {
    // MOV dbl(Lmem), RETA (p. 5-266): the high word's bits 15-8 to CFCT and 7-0 to RETA(23-16), the low word to
    // RETA(15-0); the pipeline flushed, 5 cycles
    let (mut c, mut bus) = one("11101101 MMMMMMMM xxxx011x", &[(b'M', ar(3, 0))], None, &[]);
    c.regs_mut().ar[3] = 0x0300;
    poke(&mut c, &mut bus, 0x0300, 0xAB12);
    poke(&mut c, &mut bus, 0x0301, 0x3456);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().cfct, c.regs().reta, c.cycles()), (0xAB, 0x12_3456, 5));
    // MOV RETA, dbl(Lmem) (p. 5-317): CFCT and RETA(23-16) to the high word, RETA(15-0) to the low; an odd address
    // takes the high word and its predecessor the low
    let (mut c, mut bus) = one("11101011 MMMMMMMM xxxx01xx", &[(b'M', ar(3, 0))], None, &[]);
    let r = c.regs_mut();
    (r.ar[3], r.cfct, r.reta) = (0x0301, 0xCD, 0x78_9ABC);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x0301, 0xCD78), (0x0300, 0x9ABC)]);
    assert_eq!(c.cycles(), 5);
}

// ---- revision 2's extended registers ------------------------------------------------------------------------------

/// One instruction on revision 2, where the extended-register rows decode (the Lead3 stops on them, `L3-XAR`).
fn one_rev2(
    bits: &str,
    fields: &[(u8, u32)],
    ext: Option<u32>,
) -> (a_unit::Core, support::Recorder<ngfxe_cpu_c55x::BareBus>) {
    let mut a = Asm::default();
    a.ins(bits, fields, ext, &[]);
    core(Config::rev2(), &a)
}

/// `MOV xsrc, xdst`.
const MOV_X_X: &str = "10010000 XXXXYYYY";
/// `AMAR Smem, XAdst` (and `AMOV k23, XAdst`, its `*(#k23)` form).
const AMAR_XA: &str = "11101100 MMMMMMMM YYYY1110"; // not-a-model-name: an opcode bit pattern

#[test]
fn mov_xsrc_xdst_moves_23_bit_registers() {
    // p. 5-280; the 23-bit registers are a page above a 16-bit part (SPRU371F §2.6: XARn = ARnH:ARn, XCDP = CDPH:CDP,
    // XDP = DPH:DP, XSP = SPH:SP, XSSP = SPH:SSP). AC0's bits 22-0 to XAR2
    let (mut c, mut bus) = one_rev2(MOV_X_X, &[(b'X', 0), (b'Y', 10)], None);
    c.regs_mut().ac[0] = 0xFF_FFD6_789A;
    step(&mut c, &mut bus);
    assert_eq!((c.regs().arh[2], c.regs().ar[2]), (0x56, 0x789A));
    // XAR3 zero-extended into AC1
    let (mut c, mut bus) = one_rev2(MOV_X_X, &[(b'X', 11), (b'Y', 1)], None);
    let r = c.regs_mut();
    (r.arh[3], r.ar[3], r.ac[1]) = (0x7F, 0x3456, 0xFF_FFFF_FFFF);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ac[1], 0x00_007F_3456);
    // XDP to XCDP
    let (mut c, mut bus) = one_rev2(MOV_X_X, &[(b'X', 6), (b'Y', 7)], None);
    let r = c.regs_mut();
    (r.dph, r.dp) = (0x13, 0x2468);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().cdph, c.regs().cdp), (0x13, 0x2468));
    // XAR0 to XSSP: SPH written too (SPRU371F Table 2-8's reading) [S]
    let (mut c, mut bus) = one_rev2(MOV_X_X, &[(b'X', 8), (b'Y', 5)], None);
    let r = c.regs_mut();
    (r.arh[0], r.ar[0], r.sph, r.sp) = (0x05, 0x1000, 0x00, 0x0800);
    step(&mut c, &mut bus);
    let r = c.regs();
    assert_eq!((r.sph, r.ssp, r.sp), (0x05, 0x1000, 0x0800));
    // two accumulators are MOV src, dst's encoding, never this row's
    let (mut c, mut bus) = one_rev2(MOV_X_X, &[(b'X', 0), (b'Y', 1)], None);
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
}

#[test]
fn amar_and_amov_load_a_23_bit_address() {
    // AMAR Smem, XAdst (p. 5-56): *AR1(#10h)'s address AR1H:(AR1 + 10h), the offset wrapping at 64K without a carry
    // into the page; nothing accessed, AR1 kept
    let (mut c, mut bus) = one_rev2(AMAR_XA, &[(b'M', ar(1, 0b0110)), (b'Y', 12)], Some(0x0010));
    let r = c.regs_mut();
    (r.arh[1], r.ar[1]) = (0x05, 0xFFF8);
    step(&mut c, &mut bus);
    assert!(bus.reads.is_empty() && bus.writes.is_empty());
    let r = c.regs();
    assert_eq!((r.arh[4], r.ar[4], r.ar[1]), (0x05, 0x0008, 0xFFF8));
    // AMOV k23, XAdst (p. 5-67), the *(#k23) form: the constant
    let (mut c, mut bus) = one_rev2(AMAR_XA, &[(b'M', ABS23), (b'Y', 15)], Some(0x12_3456));
    step(&mut c, &mut bus);
    assert_eq!((c.regs().arh[7], c.regs().ar[7]), (0x12, 0x3456));
    // a modifying operand is outside the row's forms [S]: it stops
    let (mut c, mut bus) = one_rev2(AMAR_XA, &[(b'M', ar(1, 0b0001)), (b'Y', 12)], None);
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
}

/// `MOV Smem, MDP05` and `MOV Smem, MDP67`.
const MOV_SMEM_MDP: [&str; 2] = ["11011100 MMMMMMMM 1101xx10", "11011100 MMMMMMMM 1110xx10"]; // not-a-model-name: opcode bit patterns

#[test]
fn a_page_load_on_revision_2_sets_the_pointers_own_page_parts() {
    // the delta register's R2-MDP-LOAD [D]. A film decoder's order: MOV *AR0, MDP67, then the low half alone,
    // MOV *AR1, AR7, then the whole pointer, MOV XAR7, AC0, and a word through it, MOV *AR7, T0
    let mut a = Asm::default();
    a.ins(MOV_SMEM_MDP[1], &[(b'M', ar(0, 0))], None, &[]);
    a.ins(a_unit::MOV_SMEM_DST, &[(b'M', ar(1, 0)), (b'D', 15)], None, &[]);
    a.ins(MOV_X_X, &[(b'X', 15), (b'Y', 0)], None, &[]);
    a.ins(a_unit::MOV_SMEM_DST, &[(b'M', ar(7, 0)), (b'D', 4)], None, &[]);
    let (mut c, mut bus) = core(Config::rev2(), &a);
    let r = c.regs_mut();
    (r.arh, r.ar[0], r.ar[1], r.ar[6], r.ar[7]) = ([1, 1, 2, 3, 4, 5, 0x7F, 0x7F], 0x0300, 0x0301, 0x1111, 0x7777);
    poke(&mut c, &mut bus, 0x01_0300, 0xFF93); // the page's 7 bits: 13h
    poke(&mut c, &mut bus, 0x01_0301, 0x3456);
    poke(&mut c, &mut bus, 0x13_3456, 0xBEEF);
    step(&mut c, &mut bus);
    let r = c.regs();
    assert_eq!(r.arh, [1, 1, 2, 3, 4, 5, 0x13, 0x13], "AR6H and AR7H alone");
    assert_eq!((r.ar[6], r.ar[7]), (0x1111, 0x7777), "the low halves stay");
    assert_eq!((r.mdp05, r.mdp67), (0, 0), "no page register of the Lead3's");
    step(&mut c, &mut bus);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ac[0], 0x00_0013_3456, "the whole pointer");
    step(&mut c, &mut bus);
    assert_eq!(c.regs().t[0], 0xBEEF);
    // the pointer first and the page behind it, the same decoder's other order: the page moves the pointer set already
    let mut a = Asm::default();
    a.ins(a_unit::MOV_SMEM_DST, &[(b'M', ar(1, 0)), (b'D', 14)], None, &[]);
    a.ins(MOV_SMEM_MDP[1], &[(b'M', ar(0, 0))], None, &[]);
    a.ins(a_unit::MOV_SMEM_DST, &[(b'M', ar(6, 1)), (b'D', 4)], None, &[]);
    let (mut c, mut bus) = core(Config::rev2(), &a);
    let r = c.regs_mut();
    (r.arh, r.ar[0], r.ar[1]) = ([1; 8], 0x0300, 0x0301);
    poke(&mut c, &mut bus, 0x01_0300, 0x0013);
    poke(&mut c, &mut bus, 0x01_0301, 0x3456);
    poke(&mut c, &mut bus, 0x13_3456, 0xBEEF);
    for _ in 0..3 {
        step(&mut c, &mut bus);
    }
    assert_eq!((c.regs().t[0], c.regs().arh[6], c.regs().ar[6]), (0xBEEF, 0x13, 0x3457));
    // MOV *AR3+, MDP05: AR0H to AR5H, the operand's own pointer among them, which has moved in the page it had
    let (mut c, mut bus) = one_rev2(MOV_SMEM_MDP[0], &[(b'M', ar(3, 0b0001))], None);
    let r = c.regs_mut();
    (r.arh, r.ar[3]) = ([1; 8], 0x0300);
    poke(&mut c, &mut bus, 0x01_0300, 0x0005);
    step(&mut c, &mut bus);
    let r = c.regs();
    assert_eq!((r.arh, r.ar[3]), ([5, 5, 5, 5, 5, 5, 1, 1], 0x0301));
    // under the Lead3 the same bytes load the register that pages them (L3-MDP-LOAD)
    let (mut c, mut bus) = one(MOV_SMEM_MDP[0], &[(b'M', ar(3, 0))], None, &[]);
    let r = c.regs_mut();
    (r.arh, r.ar[3]) = ([1; 8], 0x0300);
    poke(&mut c, &mut bus, 0x0300, 0x0005);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().arh, c.regs().mdp05), ([1; 8], 5));
    // a constant and a store stay stops on revision 2: no code here has them
    for (bits, fields) in [
        ("0001011E xxxxxkkk kkkk0010", [(b'k', 0x40)]),
        ("11100101 MMMMMMMM 111010xx", [(b'M', ar(3, 0))]),
    ] {
        let (mut c, mut bus) = one_rev2(bits, &fields, None);
        assert!(matches!(stop(&mut c, &mut bus), Stop::NotInModel(_)), "{bits}");
    }
}

#[test]
fn a_23_bit_register_to_and_from_a_long_word() {
    // MOV dbl(Lmem), XAdst (p. 5-270): the long word's bits 22-0; *AR3+ steps by 2
    let (mut c, mut bus) = one_rev2("11101101 MMMMMMMM YYYY1111", &[(b'M', ar(3, 0b0001)), (b'Y', 9)], None);
    let r = c.regs_mut();
    (r.arh[3], r.ar[3]) = (0x01, 0x0300);
    poke(&mut c, &mut bus, 0x01_0300, 0xFF92);
    poke(&mut c, &mut bus, 0x01_0301, 0x3456);
    step(&mut c, &mut bus);
    let r = c.regs();
    assert_eq!((r.arh[1], r.ar[1], r.ar[3]), (0x12, 0x3456, 0x0302));
    // MOV XAsrc, dbl(Lmem) (p. 5-320): XCDP, its upper 9 bits 0
    let (mut c, mut bus) = one_rev2("11101101 MMMMMMMM XXXX0101", &[(b'M', ar(3, 0)), (b'X', 7)], None);
    let r = c.regs_mut();
    (r.arh[3], r.ar[3], r.cdph, r.cdp) = (0x01, 0x0300, 0x7F, 0xBEEF);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x01_0300, 0x007F), (0x01_0301, 0xBEEF)]);
}

#[test]
fn a_23_bit_register_stored_as_the_tools_write_it_loads_back() {
    // the delta register's R2-XA-STORE: MOV XAR3, dbl(*(#13466h)) as TI's assembler writes it, then MOV
    // dbl(*(#13466h)), XAR3
    let code = [0xEB, 0x31, 0xB5, 0x01, 0x34, 0x66, 0xED, 0x31, 0xBF, 0x01, 0x34, 0x66];
    let mut a = Asm::default();
    a.bytes.extend_from_slice(&code);
    let (mut c, mut bus) = core(Config::rev2(), &a);
    let r = c.regs_mut();
    (r.arh[3], r.ar[3], r.reta) = (0x01, 0x34C0, 0x02_7B53);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x01_3466, 0x0001), (0x01_3467, 0x34C0)]);
    let r = c.regs_mut();
    (r.arh[3], r.ar[3]) = (0, 0);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().arh[3], c.regs().ar[3]), (0x01, 0x34C0));
    // the low nibble 0100 is RETA's store under both readings
    let (mut c, mut bus) = one_rev2("11101011 MMMMMMMM xxxx01xx", &[(b'M', ar(3, 0))], None);
    let r = c.regs_mut();
    (r.arh[3], r.ar[3], r.reta, r.cfct) = (0x01, 0x0300, 0x02_7B53, 0);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x01_0300, 0x0002), (0x01_0301, 0x7B53)]);
}

#[test]
fn a_push_reads_its_operand_after_the_stack_pointer_moved() {
    // SPRU371F Figure 1-7: SP moves in the address phase, the operand is read after it: PSH mmap(@SP) (MMR 18h) pushes
    // the moved SP
    let (mut c, mut bus) = one("10110101 MMMMMMMM", &[(b'M', 0x18 << 1)], None, &[Qual::Mmap]);
    c.regs_mut().sp = 0x3000;
    step(&mut c, &mut bus);
    assert_eq!((c.regs().sp, peek(&mut c, &mut bus, 0x2FFF)), (0x2FFF, 0x2FFF));
}

#[test]
fn pshboth_and_popboth_use_both_stacks() {
    // PSHBOTH xsrc (p. 5-372): XAR6's bits 15-0 at SP - 1, its bits 31-16 at SSP - 1
    let (mut c, mut bus) = one_rev2("0101000E XXXX0101", &[(b'X', 14)], None);
    let r = c.regs_mut();
    (r.arh[6], r.ar[6], r.sph, r.sp, r.ssp) = (0x16, 0x1234, 0x00, 0x3000, 0x4000);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().sp, c.regs().ssp), (0x2FFF, 0x3FFF));
    assert_eq!(
        (peek(&mut c, &mut bus, 0x2FFF), peek(&mut c, &mut bus, 0x3FFF)),
        (0x1234, 0x0016)
    );
    // PSHBOTH XSSP: the pointers move in the address phase and the source is read after it (SPRU371F Figure 1-7): the
    // moved SSP is pushed
    let (mut c, mut bus) = one_rev2("0101000E XXXX0101", &[(b'X', 5)], None);
    let r = c.regs_mut();
    (r.sph, r.sp, r.ssp) = (0x00, 0x3000, 0x3800);
    step(&mut c, &mut bus);
    assert_eq!(
        (peek(&mut c, &mut bus, 0x2FFF), peek(&mut c, &mut bus, 0x37FF)),
        (0x37FF, 0x0000)
    );
    // POPBOTH xdst (p. 5-362): XAR7's page from the system stack's word (7 bits), its 16-bit part from the data stack's
    let (mut c, mut bus) = one_rev2("0101000E YYYY0100", &[(b'Y', 15)], None);
    let r = c.regs_mut();
    (r.sph, r.sp, r.ssp) = (0x00, 0x2FFF, 0x3FFF);
    poke(&mut c, &mut bus, 0x2FFF, 0xABCD);
    poke(&mut c, &mut bus, 0x3FFF, 0x00FF);
    step(&mut c, &mut bus);
    let r = c.regs();
    assert_eq!((r.arh[7], r.ar[7], r.sp, r.ssp), (0x7F, 0xABCD, 0x3000, 0x4000));
    // into AC2: bits 31-0, the guard bits kept
    let (mut c, mut bus) = one_rev2("0101000E YYYY0100", &[(b'Y', 2)], None);
    let r = c.regs_mut();
    (r.sph, r.sp, r.ssp, r.ac[2]) = (0x00, 0x2FFF, 0x3FFF, 0xA5_0000_0000);
    poke(&mut c, &mut bus, 0x2FFF, 0x5678);
    poke(&mut c, &mut bus, 0x3FFF, 0x1234);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ac[2], 0xA5_1234_5678);
}

// ---- data moves ----------------------------------------------------------------------------------------------------

#[test]
fn the_byte_loads() {
    // MOV [uns(]high_byte(Smem)[)], dst and low_byte (pp. 5-256, 5-258); the word 80F1h
    let load = |bits: &str, d: u32, uns: u32, sxmd: bool| {
        let (mut c, mut bus) = one(bits, &[(b'M', ar(3, 0)), (b'D', d), (b'u', uns)], None, &[]);
        set(&mut c, Mode::Sxmd, sxmd);
        c.regs_mut().ar[3] = 0x0300;
        c.regs_mut().ac[0] = 0xFF_FFFF_FFFF;
        poke(&mut c, &mut bus, 0x0300, 0x80F1);
        step(&mut c, &mut bus);
        (c.regs().t[0], c.regs().ac[0])
    };
    let hi = "11011111 MMMMMMMM DDDD000u";
    let lo = "11011111 MMMMMMMM DDDD001u";
    // into T0: sign-extended whatever SXMD, zero-extended with uns
    assert_eq!(load(hi, 4, 0, false).0, 0xFF80);
    assert_eq!(load(hi, 4, 1, true).0, 0x0080);
    assert_eq!(load(lo, 4, 0, false).0, 0xFFF1);
    assert_eq!(load(lo, 4, 1, true).0, 0x00F1);
    // into AC0: extended by SXMD, zero-extended with uns
    assert_eq!(load(hi, 0, 0, true).1, 0xFF_FFFF_FF80);
    assert_eq!(load(hi, 0, 0, false).1, 0x00_0000_0080);
    assert_eq!(load(hi, 0, 1, true).1, 0x00_0000_0080);
    assert_eq!(load(lo, 0, 0, true).1, 0xFF_FFFF_FFF1);
}

#[test]
fn the_byte_stores_keep_the_other_byte() {
    // MOV src, high_byte(Smem) / low_byte (pp. 5-313, 5-314): the source's bits 7-0 into that byte
    for (bits, want) in [
        ("11100101 MMMMMMMM SSSS01x0", 0xAB56_u16),
        ("11100101 MMMMMMMM SSSS01x1", 0x34AB),
    ] {
        let (mut c, mut bus) = one(bits, &[(b'M', ar(3, 0)), (b'S', 9)], None, &[]);
        (c.regs_mut().ar[3], c.regs_mut().ar[1]) = (0x0300, 0x12AB);
        poke(&mut c, &mut bus, 0x0300, 0x3456);
        step(&mut c, &mut bus);
        assert_eq!(peek(&mut c, &mut bus, 0x0300), want, "{bits}");
    }
}

#[test]
fn a_byte_of_an_mmr_is_a_bus_error() {
    // SPRU371F §6.7: no instruction reaches a byte of an MMR (BERRINT): a stop, or with `Unmapped::Berr` a read of 0
    // and BERRINTF set; a byte in I/O space stops [S]
    let mut a = Asm::default();
    a.ins("11011111 MMMMMMMM DDDD000u", &[(b'M', ar(3, 0)), (b'D', 4)], None, &[]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().ar[3], c.regs_mut().mdp05) = (0x0010, 0); // AR0's MMR
    assert_eq!(
        stop(&mut c, &mut bus),
        Stop::Unmapped {
            space: AddrSpace::Data,
            addr: 0x10,
            write: false,
            fault: BusFault::Refused
        }
    );
    let (mut c, mut bus) = core(
        Config {
            unmapped: Unmapped::Berr,
            ..Config::lead3()
        },
        &a,
    );
    let r = c.regs_mut();
    (r.ar[3], r.mdp05, r.t[0]) = (0x0010, 0, 0x5555);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().t[0], c.regs().ifr[1] & 0x100), (0, 0x100));
    let (mut c, mut bus) = one(
        "11011111 MMMMMMMM DDDD000u",
        &[(b'M', ar(3, 0)), (b'D', 4)],
        None,
        &[Qual::PortRead],
    );
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
}

#[test]
fn the_pair_moves() {
    // MOV dbl(Lmem), pair(TAx) (p. 5-264): the high word to TAx, the low to TA(x + 1); at an odd address the high
    // word is there and the low one at its predecessor
    let (mut c, mut bus) = one("11101101 MMMMMMMM DDDD111x", &[(b'M', ar(3, 0)), (b'D', 12)], None, &[]);
    c.regs_mut().ar[3] = 0x0301;
    poke(&mut c, &mut bus, 0x0300, 0x1111);
    poke(&mut c, &mut bus, 0x0301, 0x2222);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ar[4], c.regs().ar[5]), (0x2222, 0x1111));
    // MOV pair(T2), dbl(Lmem) (p. 5-315)
    let (mut c, mut bus) = one("11101011 MMMMMMMM SSSS1100", &[(b'M', ar(3, 0)), (b'S', 6)], None, &[]); // not-a-model-name: an opcode bit pattern
    let r = c.regs_mut();
    (r.ar[3], r.t[2], r.t[3]) = (0x0300, 0xAAAA, 0xBBBB);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x0300, 0xAAAA), (0x0301, 0xBBBB)]);
    // only AR0, AR2, AR4, AR6, T0 and T2 open a pair
    for d in [1u32, 5, 9, 15] {
        let (mut c, mut bus) = one("11101101 MMMMMMMM DDDD111x", &[(b'M', ar(3, 0)), (b'D', d)], None, &[]);
        assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)), "{d}");
    }
}

#[test]
fn memory_to_memory_moves_copy_the_data() {
    // MOV Xmem, Ymem, MOV dbl(Xmem), dbl(Ymem), MOV Cmem, Smem, MOV Smem, Cmem, MOV Cmem, dbl(Lmem),
    // MOV dbl(Lmem), Cmem (pp. 5-282 to 5-287)
    let (mut c, mut bus) = one(a_unit::MOV_X_Y, &[(b'm', xy(2, 0)), (b'n', xy(3, 0))], None, &[]);
    (c.regs_mut().ar[2], c.regs_mut().ar[3]) = (0x0300, 0x0400);
    poke(&mut c, &mut bus, 0x0300, 0x1234);
    step(&mut c, &mut bus);
    assert_eq!(peek(&mut c, &mut bus, 0x0400), 0x1234);
    let (mut c, mut bus) = one(a_unit::MOV_DBL_X_Y, &[(b'm', xy(2, 0)), (b'n', xy(3, 0))], None, &[]);
    (c.regs_mut().ar[2], c.regs_mut().ar[3]) = (0x0300, 0x0401);
    poke(&mut c, &mut bus, 0x0300, 0x1111);
    poke(&mut c, &mut bus, 0x0301, 0x2222);
    step(&mut c, &mut bus);
    assert_eq!(
        (peek(&mut c, &mut bus, 0x0401), peek(&mut c, &mut bus, 0x0400)),
        (0x1111, 0x2222)
    );
    for (bits, long, from_cmem) in [
        ("11101111 MMMMMMMM xxxx00cc", false, true),
        ("11101111 MMMMMMMM xxxx01cc", false, false),
        ("11101111 MMMMMMMM xxxx10cc", true, true),
        ("11101111 MMMMMMMM xxxx11cc", true, false),
    ] {
        let (mut c, mut bus) = one(bits, &[(b'M', ar(3, 0)), (b'c', 0)], None, &[]);
        let r = c.regs_mut();
        (r.ar[3], r.cdp, r.mdp05, r.dph) = (0x0300, 0x0500, 0, 0);
        poke(&mut c, &mut bus, 0x0300, 0x5A5A);
        poke(&mut c, &mut bus, 0x0301, 0x6B6B);
        poke(&mut c, &mut bus, 0x0500, 0x7C7C);
        poke(&mut c, &mut bus, 0x0501, 0x8D8D);
        step(&mut c, &mut bus);
        let (from, to) = if from_cmem { (0x0500, 0x0300) } else { (0x0300, 0x0500) };
        let n = if long { 2 } else { 1 };
        for i in 0..n {
            let (src, dst) = (from + i, to + i);
            let want = [0x5A5A, 0x6B6B, 0x7C7C, 0x8D8D][if src >= 0x0500 { 2 } else { 0 } + (src & 1) as usize];
            assert_eq!(peek(&mut c, &mut bus, dst), want, "{bits}: {dst:04X}");
        }
    }
}

#[test]
fn delay_copies_to_the_next_word() {
    // DELAY Smem (p. 5-150): the word to Smem + 1, the word itself kept
    let (mut c, mut bus) = one("10110110 MMMMMMMM", &[(b'M', ar(3, 0b0001))], None, &[]);
    c.regs_mut().ar[3] = 0x0300;
    poke(&mut c, &mut bus, 0x0300, 0x1234);
    poke(&mut c, &mut bus, 0x0301, 0x5678);
    step(&mut c, &mut bus);
    assert_eq!(
        (
            peek(&mut c, &mut bus, 0x0300),
            peek(&mut c, &mut bus, 0x0301),
            c.regs().ar[3]
        ),
        (0x1234, 0x1234, 0x0301)
    );
    // at a circular buffer's end Smem + 1 lies outside it (p. 5-150): BSA23 = 300h, BK03 = 4, AR3 = 3
    let (mut c, mut bus) = one("10110110 MMMMMMMM", &[(b'M', ar(3, 0b0001))], None, &[]);
    set(&mut c, Mode::Ar3lc, true);
    let r = c.regs_mut();
    (r.ar[3], r.bsa[1], r.bk[0]) = (3, 0x0300, 4);
    poke(&mut c, &mut bus, 0x0303, 0x9999);
    forget(&mut bus);
    step(&mut c, &mut bus);
    assert_eq!(
        (bus.reads.clone(), bus.writes.clone(), c.regs().ar[3]),
        (vec![0x0303], vec![(0x0304, 0x9999)], 0)
    );
    // Smem + 1 is formed by an ARAU (p. 5-150): at a page's last word it wraps to the page's first, revision 2's 05
    // 0000h, not 06 0000h; under the Lead3's map that word is MMR 00h, IER0
    let (mut c, mut bus) = one_rev2("10110110 MMMMMMMM", &[(b'M', ar(3, 0))], None);
    let r = c.regs_mut();
    (r.ar[3], r.arh[3]) = (0xFFFF, 0x05);
    poke(&mut c, &mut bus, 0x05_FFFF, 0x0A5C);
    forget(&mut bus);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, vec![(0x05_0000, 0x0A5C)]);
    let (mut c, mut bus) = one("10110110 MMMMMMMM", &[(b'M', ar(3, 0))], None, &[]);
    let r = c.regs_mut();
    (r.ar[3], r.mdp05, r.ier[0]) = (0xFFFF, 0x05, 0);
    poke(&mut c, &mut bus, 0x05_FFFF, 0x0A5C);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ier[0], 0x0A5C);
    // no I/O access (SPRU371F Table 6-25): BERRINT, a stop under the default `Unmapped::Stop`
    let (mut c, mut bus) = one("10110110 MMMMMMMM", &[(b'M', ar(3, 0))], None, &[Qual::PortRead]);
    c.regs_mut().ar[3] = 0x0100;
    assert!(matches!(
        stop(&mut c, &mut bus),
        Stop::Unmapped {
            space: AddrSpace::Io,
            fault: BusFault::Refused,
            ..
        }
    ));
}

#[test]
fn every_swap_code() {
    // SPRU374G Table 6-2's swap codes (pp. 5-493 to 5-503): the registers each exchanges
    #[derive(Clone, Copy)]
    enum R {
        Ac(usize),
        T(usize),
        Ar(usize),
    }
    use R::{Ac, Ar, T};
    let codes: [(u32, &[(R, R)]); 17] = [
        (0x00, &[(Ac(0), Ac(2))]),
        (0x01, &[(Ac(1), Ac(3))]),
        (0x04, &[(T(0), T(2))]),
        (0x05, &[(T(1), T(3))]),
        (0x08, &[(Ar(0), Ar(2))]),
        (0x09, &[(Ar(1), Ar(3))]),
        (0x0C, &[(Ar(4), T(0))]),
        (0x0D, &[(Ar(5), T(1))]),
        (0x0E, &[(Ar(6), T(2))]),
        (0x0F, &[(Ar(7), T(3))]),
        (0x10, &[(Ac(0), Ac(2)), (Ac(1), Ac(3))]),
        (0x14, &[(T(0), T(2)), (T(1), T(3))]),
        (0x18, &[(Ar(0), Ar(2)), (Ar(1), Ar(3))]),
        (0x1C, &[(Ar(4), T(0)), (Ar(5), T(1))]),
        (0x1E, &[(Ar(6), T(2)), (Ar(7), T(3))]),
        (0x2C, &[(Ar(4), T(0)), (Ar(5), T(1)), (Ar(6), T(2)), (Ar(7), T(3))]),
        (0x38, &[(Ar(0), Ar(1))]),
    ];
    let get = |r: &ngfxe_cpu_c55x::Regs, x: R| match x {
        Ac(n) => r.ac[n],
        T(n) => u64::from(r.t[n]),
        Ar(n) => u64::from(r.ar[n]),
    };
    for (code, pairs) in codes {
        let (mut c, mut bus) = one("0101111E 00zzzzzz", &[(b'z', code)], None, &[]);
        let r = c.regs_mut();
        r.ac = [0x01_0000_0001, 0x02_0000_0002, 0x03_0000_0003, 0x04_0000_0004];
        r.t = [0x10, 0x11, 0x12, 0x13];
        r.ar = [0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27];
        let before = *c.regs();
        step(&mut c, &mut bus);
        let after = *c.regs();
        let mut touched = Vec::new();
        for &(a, b) in pairs {
            assert_eq!(get(&after, a), get(&before, b), "code {code:02X}");
            assert_eq!(get(&after, b), get(&before, a), "code {code:02X}");
            touched.push(a);
            touched.push(b);
        }
        // nothing else moved
        let all: Vec<R> = (0..4).map(Ac).chain((0..4).map(T)).chain((0..8).map(Ar)).collect();
        for x in all {
            let moved = touched.iter().any(|t| match (t, x) {
                (Ac(a), Ac(b)) | (T(a), T(b)) | (Ar(a), Ar(b)) => *a == b,
                _ => false,
            });
            if !moved {
                assert_eq!(get(&after, x), get(&before, x), "code {code:02X}");
            }
        }
    }
    // a reserved code stops
    let (mut c, mut bus) = one("0101111E 00zzzzzz", &[(b'z', 0x02)], None, &[]);
    assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
}

const MOV_K16: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";

#[test]
fn the_moves_the_handler_needs() {
    // MOV #-0D0h, port(#0) (K16 into a port); MOV #5803h, AR0; MOV #0, port(*AR0) (K8 through the port qualifier)
    let mut a = Asm::default();
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', PORT16), (b'K', 0xFF30)],
        Some(0),
        &[],
    );
    a.ins(MOV_K16, &[(b'K', 0x5803), (b'D', 8)], None, &[]);
    a.ins(
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', 0x01), (b'K', 0)],
        None,
        &[Qual::PortWrite],
    );
    // MOV K16 into an accumulator by SXMD; MOV -k4; AADD K8, SP moves SP alone on the Lead3
    a.ins(MOV_K16, &[(b'K', 0x8000), (b'D', 1)], None, &[]);
    a.ins("0011111E kkkkDDDD", &[(b'k', 2), (b'D', 2)], None, &[]);
    a.ins("0100111E KKKKKKKK", &[(b'K', 0xFE)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.regs_mut().sp = 0x3000;
    c.regs_mut().ssp = 0x3800;
    run(&mut c, &mut bus, 6);
    let ports = bus.ports();
    assert_eq!((ports[&0x0000].value, ports[&0x5803].value), (0xFF30, 0));
    let r = c.regs();
    assert_eq!(r.ar[0], 0x5803);
    assert_eq!(r.ac[1], 0xFF_FFFF_8000, "SXMD = 1: sign-extended");
    assert_eq!(r.ac[2], 0xFF_FFFF_FFFE, "-2 in 40 bits");
    assert_eq!((r.sp, r.ssp), (0x2FFE, 0x3800));
    assert_eq!(c.cycles(), 6);
}

// ---- the stack -----------------------------------------------------------------------------------------------------

#[test]
fn long_words_on_the_stack() {
    // PSH dbl(Lmem) (p. 5-371): SP - 2, the high word at SP, the low at SP + 1; an odd Lmem holds the high word and
    // its predecessor the low (the "reverse order")
    let (mut c, mut bus) = one("10110111 MMMMMMMM", &[(b'M', ar(3, 0))], None, &[]);
    let r = c.regs_mut();
    (r.ar[3], r.sp, r.stack) = (0x0301, 0x1000, StackMode::DualSlow);
    poke(&mut c, &mut bus, 0x0301, 0xAAAA);
    poke(&mut c, &mut bus, 0x0300, 0xBBBB);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().sp, 0x0FFE);
    assert_eq!(
        (peek(&mut c, &mut bus, 0x0FFE), peek(&mut c, &mut bus, 0x0FFF)),
        (0xAAAA, 0xBBBB)
    );
    // POP dbl(Lmem) (p. 5-361): the high word from SP to Lmem, the low from SP + 1, SP + 2
    let (mut c, mut bus) = one("10111000 MMMMMMMM", &[(b'M', ar(3, 0))], None, &[]);
    let r = c.regs_mut();
    (r.ar[3], r.sp, r.stack) = (0x0301, 0x0FFE, StackMode::DualSlow);
    poke(&mut c, &mut bus, 0x0FFE, 0x1111);
    poke(&mut c, &mut bus, 0x0FFF, 0x2222);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().sp, 0x1000);
    assert_eq!(
        (peek(&mut c, &mut bus, 0x0301), peek(&mut c, &mut bus, 0x0300)),
        (0x1111, 0x2222)
    );
}

#[test]
fn an_accumulator_s_long_word_on_the_stack() {
    // PSH dbl(AC2) (p. 5-369): SP - 2, AC2(31-16) at SP, AC2(15-0) at SP + 1, the guard bits not pushed; in the
    // 32-bit stack SSP moves with SP
    for (stack, ssp) in [(StackMode::DualSlow, 0x2000u16), (StackMode::Single32, 0x1FFE)] {
        let (mut c, mut bus) = one("0101000E xxssx111", &[(b's', 2)], None, &[]);
        let r = c.regs_mut();
        (r.ac[2], r.sp, r.ssp, r.stack) = (0xA5_1234_5678, 0x1000, 0x2000, stack);
        step(&mut c, &mut bus);
        assert_eq!((c.regs().sp, c.regs().ssp), (0x0FFE, ssp), "{stack:?}");
        assert_eq!(
            (peek(&mut c, &mut bus, 0x0FFE), peek(&mut c, &mut bus, 0x0FFF)),
            (0x1234, 0x5678),
            "{stack:?}"
        );
    }
    // POP dbl(AC1) (p. 5-359): AC1(31-16) from SP, AC1(15-0) from SP + 1, AC1(39-32) kept, SP + 2
    let (mut c, mut bus) = one("0101000E xxddx011", &[(b'd', 1)], None, &[]);
    let r = c.regs_mut();
    (r.ac[1], r.sp, r.stack) = (0x7F_FFFF_FFFF, 0x0FFE, StackMode::DualSlow);
    poke(&mut c, &mut bus, 0x0FFE, 0xABCD);
    poke(&mut c, &mut bus, 0x0FFF, 0x0123);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ac[1], c.regs().sp), (0x7F_ABCD_0123, 0x1000));
}

#[test]
fn a_register_and_a_word_on_the_stack() {
    // PSH src, Smem (p. 5-368): SP - 2, src at SP, the word at SP + 1; 32-bit stack: SSP moves with SP
    let (mut c, mut bus) = one("11100100 MMMMMMMM SSSSx0xx", &[(b'M', ar(3, 0)), (b'S', 9)], None, &[]);
    let r = c.regs_mut();
    (r.ar[3], r.ar[1], r.sp, r.ssp, r.stack) = (0x0300, 0xCAFE, 0x1000, 0x2000, StackMode::Single32);
    poke(&mut c, &mut bus, 0x0300, 0xF00D);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().sp, c.regs().ssp), (0x0FFE, 0x1FFE));
    assert_eq!(
        (peek(&mut c, &mut bus, 0x0FFE), peek(&mut c, &mut bus, 0x0FFF)),
        (0xCAFE, 0xF00D)
    );
    // POP dst, Smem (p. 5-358): dst from SP (an accumulator's bits 39-16 kept), the word at SP + 1 to Smem
    let (mut c, mut bus) = one("11100100 MMMMMMMM DDDDx1xx", &[(b'M', ar(3, 0)), (b'D', 0)], None, &[]);
    let r = c.regs_mut();
    (r.ar[3], r.ac[0], r.sp, r.stack) = (0x0300, 0x12_3456_789A, 0x0FFE, StackMode::DualSlow);
    poke(&mut c, &mut bus, 0x0FFE, 0x1111);
    poke(&mut c, &mut bus, 0x0FFF, 0x2222);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ac[0], c.regs().sp), (0x12_3456_1111, 0x1000));
    assert_eq!(peek(&mut c, &mut bus, 0x0300), 0x2222);
}

#[test]
fn a_popped_word_s_address_is_formed_before_the_pop() {
    // POP *SP(1) with CPL = 1 [S]: the operand's SP is the one before the pop moves it
    let (mut c, mut bus) = one("10111011 MMMMMMMM", &[(b'M', dma(1))], None, &[]);
    set(&mut c, Mode::Cpl, true);
    let r = c.regs_mut();
    (r.sp, r.sph, r.stack) = (0x0FFE, 0, StackMode::DualSlow);
    poke(&mut c, &mut bus, 0x0FFE, 0x4242);
    forget(&mut bus);
    step(&mut c, &mut bus);
    assert_eq!(bus.writes, [(0x0FFF, 0x4242)]);
    assert_eq!(c.regs().sp, 0x0FFF);
}

// ---- bits ----------------------------------------------------------------------------------------------------------

/// Runs one `Baddr` row on register `s`, the bit address in AR2: the register after, TC1, TC2.
fn baddr(bits: &str, s: u32, addr: u16, value: u64, extra: &[(u8, u32)]) -> (u64, bool, bool) {
    let mut fields = vec![(b'M', ar(2, 0)), (b'S', s)];
    fields.extend_from_slice(extra);
    let (mut c, mut bus) = one(bits, &fields, None, &[]);
    set(&mut c, Mode::Tc1, true);
    set(&mut c, Mode::Tc2, true);
    let r = c.regs_mut();
    r.ar[2] = addr;
    match s {
        0..=3 => r.ac[s as usize] = value,
        4..=7 => r.t[(s - 4) as usize] = value as u16,
        _ => r.ar[(s - 8) as usize] = value as u16,
    }
    step(&mut c, &mut bus);
    let r = c.regs();
    let v = match s {
        0..=3 => r.ac[s as usize],
        4..=7 => u64::from(r.t[(s - 4) as usize]),
        _ => u64::from(r.ar[(s - 8) as usize]),
    };
    (v, c.mode(Mode::Tc1), c.mode(Mode::Tc2))
}

#[test]
fn register_bits_of_accumulators_and_ta_registers() {
    // BSET/BCLR/BNOT Baddr, src (pp. 5-100, 5-108, 5-110): an accumulator bit is the address's 6 LSBs, 0-39 only (40-63
    // change nothing); a T or AR bit the 4 LSBs
    let bset = "11101100 MMMMMMMM SSSS000x";
    let bclr = "11101100 MMMMMMMM SSSS001x";
    let bnot = "11101100 MMMMMMMM SSSS011x";
    assert_eq!(baddr(bset, 1, 39, 0, &[]).0, 1 << 39);
    assert_eq!(baddr(bset, 1, 40, 0, &[]).0, 0, "bit 40 is no bit");
    assert_eq!(baddr(bset, 1, 0x47, 0, &[]).0, 1 << 7, "71: its 6 LSBs, 7");
    assert_eq!(baddr(bset, 1, 0x68, 0, &[]).0, 0, "104: its 6 LSBs, 40: no bit");
    assert_eq!(baddr(bclr, 1, 32, 0xFF_FFFF_FFFF, &[]).0, 0xFE_FFFF_FFFF);
    assert_eq!(baddr(bnot, 1, 0, 0x00_0000_0003, &[]).0, 0x00_0000_0002);
    assert_eq!(baddr(bset, 5, 0x13, 0, &[]).0, 1 << 3, "T1: the 4 LSBs");
    assert_eq!(baddr(bnot, 12, 15, 0x8000, &[]).0, 0, "AR4 bit 15");
    // BTST Baddr, src, TCx (p. 5-115): the bit to TCx, 0 past an accumulator's bit 39
    let btst = "11101100 MMMMMMMM SSSS100q";
    assert!(baddr(btst, 1, 39, 1 << 39, &[(b'q', 0)]).1);
    assert!(!baddr(btst, 1, 39, 0, &[(b'q', 1)]).2);
    assert!(
        !baddr(btst, 1, 50, 0xFF_FFFF_FFFF, &[(b'q', 1)]).2,
        "bit 50 is no bit: 0"
    );
    assert!(baddr(btst, 6, 0x1F, 0x8000, &[(b'q', 0)]).1, "T2 bit 15");
    // BTSTP Baddr, src (p. 5-122): bits Baddr and Baddr + 1 to TC1, TC2; the top bit alone at its own address; past it
    // 0 and 0
    let btstp = "11101100 MMMMMMMM SSSS010x";
    let top2 = 0b11 << 38;
    assert_eq!(baddr(btstp, 1, 38, 1 << 39, &[]), (1 << 39, false, true));
    assert_eq!(baddr(btstp, 1, 39, top2, &[]), (top2, true, false));
    assert_eq!(baddr(btstp, 1, 45, 0xFF_FFFF_FFFF, &[]), (0xFF_FFFF_FFFF, false, false));
    assert_eq!(baddr(btstp, 9, 14, 0x4000, &[]), (0x4000, true, false));
    assert_eq!(baddr(btstp, 9, 15, 0xC000, &[]), (0xC000, true, false));
}

#[test]
fn btstp_steps_its_pointer_by_two() {
    // a bit-pair operation moves the pointer by 2 (SPRU371F §6.8.2.2)
    let (mut c, mut bus) = one(
        "11101100 MMMMMMMM SSSS010x",
        &[(b'M', ar(2, 0b0001)), (b'S', 4)],
        None,
        &[],
    );
    c.regs_mut().ar[2] = 4;
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ar[2], 6);
}

#[test]
fn memory_bits() {
    // BSET/BCLR/BNOT src, Smem (pp. 5-101, 5-109, 5-111): the bit src(3-0) names; BTST src, Smem, TCx (p. 5-118)
    let mem = |bits: &str, s: u32, sv: u16, word: u16, extra: &[(u8, u32)]| {
        let mut fields = vec![(b'M', ar(3, 0)), (b'S', s)];
        fields.extend_from_slice(extra);
        let (mut c, mut bus) = one(bits, &fields, None, &[]);
        set(&mut c, Mode::Tc1, false);
        set(&mut c, Mode::Tc2, false);
        let r = c.regs_mut();
        r.ar[3] = 0x0300;
        match s {
            0..=3 => r.ac[s as usize] = u64::from(sv),
            _ => r.ar[(s - 8) as usize] = sv,
        }
        poke(&mut c, &mut bus, 0x0300, word);
        step(&mut c, &mut bus);
        (peek(&mut c, &mut bus, 0x0300), c.mode(Mode::Tc1), c.mode(Mode::Tc2))
    };
    assert_eq!(mem("11100011 MMMMMMMM SSSS1100", 9, 0x0013, 0x0000, &[]).0, 0x0008); // not-a-model-name: an opcode bit pattern
    assert_eq!(mem("11100011 MMMMMMMM SSSS1101", 9, 0x001F, 0xFFFF, &[]).0, 0x7FFF); // not-a-model-name: an opcode bit pattern
    assert_eq!(mem("11100011 MMMMMMMM SSSS111x", 0, 0x0001, 0x0003, &[]).0, 0x0001);
    assert!(mem("11100000 MMMMMMMM SSSSxxxq", 0, 0x0003, 0x0008, &[(b'q', 0)]).1);
    assert!(!mem("11100000 MMMMMMMM SSSSxxxq", 0, 0x0002, 0x0008, &[(b'q', 1)]).2);
    // BTSTSET/BTSTCLR/BTSTNOT k4, Smem, TCx (pp. 5-124, 5-120, 5-121): the old bit to TCx, then the change
    let k4 = |bits: &str, k: u32, word: u16| {
        let (mut c, mut bus) = one(bits, &[(b'M', ar(3, 0)), (b'k', k)], None, &[]);
        set(&mut c, Mode::Tc1, false);
        set(&mut c, Mode::Tc2, false);
        c.regs_mut().ar[3] = 0x0300;
        poke(&mut c, &mut bus, 0x0300, word);
        step(&mut c, &mut bus);
        (peek(&mut c, &mut bus, 0x0300), c.mode(Mode::Tc1), c.mode(Mode::Tc2))
    };
    assert_eq!(k4("11100011 MMMMMMMM kkkk000x", 15, 0x0000), (0x8000, false, false));
    assert_eq!(k4("11100011 MMMMMMMM kkkk001x", 15, 0x8000), (0x8000, false, true));
    assert_eq!(k4("11100011 MMMMMMMM kkkk010x", 0, 0x0001), (0x0000, true, false));
    assert_eq!(k4("11100011 MMMMMMMM kkkk011x", 0, 0x0000), (0x0000, false, false));
    assert_eq!(k4("11100011 MMMMMMMM kkkk100x", 6, 0x0040), (0x0000, true, false));
    assert_eq!(k4("11100011 MMMMMMMM kkkk101x", 6, 0x0000), (0x0040, false, false));
    // BTST k4, Smem, TCx (p. 5-119): no change
    assert_eq!(k4("11011100 MMMMMMMM kkkkxx01", 1, 0x0002), (0x0002, false, true));
}

// ---- the moves' corners --------------------------------------------------------------------------------------------

#[test]
fn register_loads_extend_by_the_rules() {
    // MOV Smem, AC0 (p. 5-255): sign-extended by SXMD; into AR1: the word
    for (sxmd, want) in [(true, 0xFF_FFFF_8001_u64), (false, 0x00_0000_8001)] {
        let (mut c, mut bus) = one(a_unit::MOV_SMEM_DST, &[(b'M', ar(3, 0)), (b'D', 0)], None, &[]);
        set(&mut c, Mode::Sxmd, sxmd);
        c.regs_mut().ar[3] = 0x0300;
        poke(&mut c, &mut bus, 0x0300, 0x8001);
        step(&mut c, &mut bus);
        assert_eq!(c.regs().ac[0], want, "SXMD {sxmd}");
    }
    // MOV -k4, AC1 (p. 5-262): sign-extended to 40 bits; MOV k4, T0 zero-extended
    let (mut c, mut bus) = one("0011111E kkkkDDDD", &[(b'k', 3), (b'D', 1)], None, &[]);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ac[1], 0xFF_FFFF_FFFD);
    // MOV Smem, DPH/MDP05/PDP: cut to the register's width (p. 5-265)
    let (mut c, mut bus) = one("11011100 MMMMMMMM 1111xx10", &[(b'M', ar(3, 0))], None, &[]);
    c.regs_mut().ar[3] = 0x0300;
    poke(&mut c, &mut bus, 0x0300, 0xFFFF);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().pdp, 0x01FF);
}

#[test]
fn a_stores_register_source_is_read_after_the_address_phase() {
    // SPRU371F Figure 1-7: the address phase reads and modifies the address registers, the execute phase reads the
    // others, so MOV AR1, *AR1+ stores AR1 + 1
    let (mut c, mut bus) = one("1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ar(1, 0b0001))], None, &[]); // not-a-model-name: an opcode bit pattern
    c.regs_mut().ar[1] = 0x0300;
    step(&mut c, &mut bus);
    assert_eq!((peek(&mut c, &mut bus, 0x0300), c.regs().ar[1]), (0x0301, 0x0301));
}

#[test]
fn a_cpu_registers_store_reads_it_after_the_address_phase() {
    // SPRU371F Figure 1-7, as for MOV src, Smem: MOV CDP, *CDP+ stores CDP + 1
    let (mut c, mut bus) = one("11100101 MMMMMMMM 000110xx", &[(b'M', 0x91)], None, &[]);
    c.regs_mut().cdp = 0x0300;
    step(&mut c, &mut bus);
    assert_eq!((peek(&mut c, &mut bus, 0x0300), c.regs().cdp), (0x0301, 0x0301));
}
