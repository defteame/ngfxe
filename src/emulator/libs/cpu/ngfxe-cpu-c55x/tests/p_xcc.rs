// SPDX-License-Identifier: MPL-2.0

//! Conditional execution, hand-derived from SPRU374G pp. 5-507 to 5-513 and SPRU371F Table 1-4: `XCC` controls its
//! instruction from the address phase (false: not read at all), `XCCPART` from the execute phase (false: the address
//! phase still runs). Opcode positions: `0x96` alone; `0x9E` second of a pair, conditioning the first (the delta
//! register's `L3-XCC-9E`); `0x9F` and an enable-bit-paired `0x96` unknown.

mod support;

use ngfxe_cpu_c55x::{Config, Mode, Stop, Trip};
use support::p_unit::{ar, set, stop_of};
use support::{Asm, CODE, core_with, run};

const XCC96: &str = "10010110 0CCCCCCC";
const XCCPART96: &str = "10010110 1CCCCCCC";
const XCC9E: &str = "10011110 0CCCCCCC";
const XCCPART9E: &str = "10011110 1CCCCCCC";
const TC1: u32 = 0x64;
const MOV_SMEM: &str = "1010DDDD MMMMMMMM";
const MOV_K4: &str = "0011110E kkkkDDDD";

/// A conditional instruction, its fields, and what to read back: (got, want) when its address phase ran.
type Case = (&'static str, Vec<(u8, u32)>, fn(&ngfxe_cpu_c55x::Regs) -> (u32, u32));

/// Runs `a` for `steps` bundles with TC1 = `tc1`, AR2 = 2000h: the registers after.
fn go(a: &Asm, tc1: bool, steps: usize) -> ngfxe_cpu_c55x::Regs {
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    set(&mut c, Mode::Tc1, tc1);
    let r = c.regs_mut();
    r.ar = [0; 8];
    r.ar[2] = 0x2000;
    r.sp = 0x3000;
    r.ssp = 0x3800;
    bus.load(0x2000 * 2, &[0x12, 0x34, 0x56, 0x78]);
    run(&mut c, &mut bus, steps);
    *c.regs()
}

#[test]
fn a_standalone_xcc_controls_the_next_bundle() {
    // XCC TC1; MOV *AR2+, AR3: true, loaded and incremented; false, not read at all
    for (xcc, tc1, ar2, ar3) in [
        (XCC96, true, 0x2001, 0x1234),
        (XCC96, false, 0x2000, 0),
        // XCCPART false keeps the address phase: AR2 incremented (p. 5-513, example 2), nothing loaded
        (XCCPART96, true, 0x2001, 0x1234),
        (XCCPART96, false, 0x2001, 0),
    ] {
        let mut a = Asm::default();
        a.ins(xcc, &[(b'C', TC1)], None, &[]);
        a.ins(MOV_SMEM, &[(b'D', 11), (b'M', ar(2, 0b0001))], None, &[]);
        let r = go(&a, tc1, 2);
        assert_eq!((r.ar[2], r.ar[3], r.pc), (ar2, ar3, CODE + 4), "{xcc} TC1 {tc1}");
    }
    // a pair as the conditional: both halves go together
    for tc1 in [false, true] {
        let mut a = Asm::default();
        a.ins(XCC96, &[(b'C', TC1)], None, &[]);
        a.ins(MOV_K4, &[(b'k', 1), (b'D', 9)], None, &[]);
        a.par(MOV_K4, &[(b'k', 2), (b'D', 12)]);
        let r = go(&a, tc1, 2);
        assert_eq!((r.ar[1], r.ar[4]), if tc1 { (1, 2) } else { (0, 0) }, "TC1 {tc1}");
    }
}

#[test]
fn a_false_xccpart_runs_the_address_phase_only() {
    // wholly address-phase instructions run (AADD, MOV k12 to BRC0: their pages' Pipeline column); a push moves SP
    // without writing; a long operand's pointer steps by 2; under a false XCC none of it happens
    let cases: [Case; 4] = [
        ("0100111E KKKKKKKK", vec![(b'K', 0xFE)], |r| {
            (u32::from(r.sp), 0x3000 - 2)
        }),
        ("0001011E kkkkkkkk kkkk1001", vec![(b'k', 5)], |r| {
            (u32::from(r.brc[0]), 5)
        }),
        ("0101000E SSSSx110", vec![(b'S', 9)], |r| (u32::from(r.sp), 0x2FFF)),
        (
            "11101101 MMMMMMMM xxdd100g",
            vec![(b'M', ar(2, 0b0001)), (b'd', 0)],
            |r| (u32::from(r.ar[2]), 0x2002),
        ),
    ];
    for (bits, fields, check) in cases {
        let mut a = Asm::default();
        a.ins(XCCPART96, &[(b'C', TC1)], None, &[]);
        a.ins(bits, &fields, None, &[]);
        let r = go(&a, false, 2);
        let (got, want) = check(&r);
        assert_eq!(got, want, "XCCPART false: {bits}");
        assert_eq!(r.ac[0], 0, "{bits}: nothing loaded");
        let mut a = Asm::default();
        a.ins(XCC96, &[(b'C', TC1)], None, &[]);
        a.ins(bits, &fields, None, &[]);
        let r = go(&a, false, 2);
        let (got, want) = check(&r);
        assert_ne!(got, want, "XCC false: {bits} not read");
    }
}

/// An instruction, its fields, and AR2, AR3 and CDP after its address phase alone.
type PointerCase = (&'static str, Vec<(u8, u32)>, [u16; 3]);

#[test]
fn a_false_xccpart_modifies_dual_and_coefficient_pointers() {
    // SPRU371F Figure 1-7: the address phase modifies every operand's pointer: Xmem's and Ymem's (by 2 for dbl(Xmem),
    // dbl(Ymem)), Cmem's CDP, and a single operand's beside its Cmem; nothing is read
    let cases: [PointerCase; 3] = [
        // MAC *AR2+, *CDP+, AC0 :: MAC *AR3+, *CDP+, AC1
        (
            "10000011 mmmmmmnn nnnn00cc uwddbbgr",
            vec![(b'm', 2 << 3 | 1), (b'n', 3 << 3 | 1), (b'c', 1), (b'b', 1)],
            [0x2001, 1, 1],
        ),
        // MOV dbl(*AR2+), dbl(*AR3+)
        (
            "10000000 mmmmmmnn nnnn00xx",
            vec![(b'm', 2 << 3 | 1), (b'n', 3 << 3 | 1)],
            [0x2002, 2, 0],
        ),
        // MAC *AR2+, *CDP+, AC0
        (
            "11010000 MMMMMMMM Urddxxcc",
            vec![(b'M', ar(2, 0b0001)), (b'c', 1)],
            [0x2001, 0, 1],
        ),
    ];
    for (bits, fields, [ar2, ar3, cdp]) in cases {
        let mut a = Asm::default();
        a.ins(XCCPART96, &[(b'C', TC1)], None, &[]);
        a.ins(bits, &fields, None, &[]);
        let r = go(&a, false, 2);
        assert_eq!((r.ar[2], r.ar[3], r.cdp), (ar2, ar3, cdp), "XCCPART false: {bits}");
        assert_eq!((r.ac[0], r.ac[1], r.pc), (0, 0, CODE + a.bytes.len() as u32), "{bits}");
    }
}

#[test]
fn a_false_xccpart_steps_a_register_bit_pointer_as_its_bit_operation() {
    // SPRU371F §6.8: a Baddr operand's pointer steps by 1, by 2 for BTSTP's bit pair; a false XCCPART keeps that step
    for (bits, step) in [("11101100 MMMMMMMM SSSS100q", 1u16), ("11101100 MMMMMMMM SSSS010x", 2)] {
        let mut a = Asm::default();
        a.ins(XCCPART96, &[(b'C', TC1)], None, &[]);
        a.ins(bits, &[(b'M', ar(2, 0b0001)), (b'S', 0)], None, &[]);
        let r = go(&a, false, 2);
        assert_eq!(r.ar[2], 0x2000 + step, "{bits}");
    }
}

#[test]
fn a_false_xccpart_moves_both_stack_pointers_for_pshboth_and_popboth() {
    // SPRU371F Figure 1-7: SP (and SSP) move in the address phase; PSHBOTH and POPBOTH move both by one (pp. 5-372,
    // 5-362), even under a false XCCPART, which writes nothing
    for (bits, field, sp, ssp) in [
        ("0101000E XXXX0101", b'X', 0x2FFF, 0x37FF),
        ("0101000E YYYY0100", b'Y', 0x3001, 0x3801),
    ] {
        let mut a = Asm::default();
        a.ins(XCCPART96, &[(b'C', TC1)], None, &[]);
        a.ins(bits, &[(field, 9)], None, &[]);
        let (mut c, mut bus) = core_with(Config::rev2(), &a.bytes);
        set(&mut c, Mode::Tc1, false);
        let r = c.regs_mut();
        (r.sp, r.ssp, r.ar[1]) = (0x3000, 0x3800, 0x1234);
        run(&mut c, &mut bus, 2);
        let r = c.regs();
        assert_eq!((r.sp, r.ssp, r.ar[1]), (sp, ssp, 0x1234), "{bits}");
    }
}

#[test]
fn a_false_xccpart_runs_the_address_register_swaps_not_the_accumulator_swaps() {
    // Table 4-1's Pipe column: SWAP AC1, AC3 (code 01h) runs in X on DU_SWAP, SWAP AR0, AR2 (08h) in AD on AU_SWAP (pp.
    // 5-493, 5-494): under a false XCCPART only the second happens
    for (code, swapped) in [(0x01u32, false), (0x08, true)] {
        let mut a = Asm::default();
        a.ins(XCCPART96, &[(b'C', TC1)], None, &[]);
        a.ins("0101111E 00zzzzzz", &[(b'z', code)], None, &[]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        set(&mut c, Mode::Tc1, false);
        let r = c.regs_mut();
        (r.ac[1], r.ac[3], r.ar[0], r.ar[2]) = (1, 3, 0x10, 0x20);
        run(&mut c, &mut bus, 2);
        let r = c.regs();
        let (acs, ars) = ((r.ac[1], r.ac[3]), (r.ar[0], r.ar[2]));
        match code {
            0x01 => assert_eq!(acs, if swapped { (3, 1) } else { (1, 3) }, "SWAP AC1, AC3"),
            _ => assert_eq!(ars, if swapped { (0x20, 0x10) } else { (0x10, 0x20) }, "SWAP AR0, AR2"),
        }
    }
}

#[test]
fn the_9e_form_conditions_the_instruction_before_it() {
    // MOV #1, AR1 || XCC TC1 (encoded MOV, then 9Eh); MOV #3, AR4 after it runs whatever TC1 is
    for (xcc, tc1, ar1) in [(XCC9E, true, 1), (XCC9E, false, 0), (XCCPART9E, false, 0)] {
        let mut a = Asm::default();
        a.ins(MOV_K4, &[(b'k', 1), (b'D', 9)], None, &[]);
        a.ins(xcc, &[(b'C', TC1)], None, &[]);
        a.ins(MOV_K4, &[(b'k', 3), (b'D', 12)], None, &[]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        set(&mut c, Mode::Tc1, tc1);
        run(&mut c, &mut bus, 1);
        assert_eq!((c.regs().pc, c.instret()), (CODE + 4, 2), "one bundle of two");
        run(&mut c, &mut bus, 1);
        assert_eq!((c.regs().ar[1], c.regs().ar[4]), (ar1, 3), "{xcc} TC1 {tc1}");
    }
    // MOV *AR2+, AR3 || XCCPART TC1 false: the pointer still moves
    let mut a = Asm::default();
    a.ins(MOV_SMEM, &[(b'D', 11), (b'M', ar(2, 0b0001))], None, &[]);
    a.ins(XCCPART9E, &[(b'C', TC1)], None, &[]);
    let r = go(&a, false, 1);
    assert_eq!((r.ar[2], r.ar[3]), (0x2001, 0));
    // the firmware's shape: MOV || XCCPART; B: the branch is not conditional (it could not be)
    let mut a = Asm::default();
    a.ins(MOV_K4, &[(b'k', 1), (b'D', 9)], None, &[]);
    a.ins(XCCPART9E, &[(b'C', TC1)], None, &[]);
    a.ins("0100101E 0LLLLLLL", &[(b'L', 0x10)], None, &[]);
    let r = go(&a, false, 2);
    assert_eq!((r.ar[1], r.pc), (0, CODE + 6 + 0x10));
    // a 9Eh entered on its own conditions nothing and trips (a branch into its pair)
    let mut a = Asm::default();
    a.ins(MOV_K4, &[(b'k', 1), (b'D', 9)], None, &[]);
    a.ins(XCC9E, &[(b'C', TC1)], None, &[]);
    a.ins(MOV_K4, &[(b'k', 3), (b'D', 12)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.force_pc(CODE + 2);
    set(&mut c, Mode::Tc1, false);
    run(&mut c, &mut bus, 2);
    assert_eq!((c.regs().ar[1], c.regs().ar[4]), (0, 3));
    assert_eq!(c.tripwires().count(Trip::PairSecondAlone), 1);
    // ... and with an enable-bit partner after it the two run as a pair, nothing conditioned
    let mut a = Asm::default();
    a.ins(MOV_K4, &[(b'k', 1), (b'D', 9)], None, &[]);
    a.ins(XCC9E, &[(b'C', TC1)], None, &[]);
    a.par(MOV_K4, &[(b'k', 3), (b'D', 12)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.force_pc(CODE + 2);
    set(&mut c, Mode::Tc1, false);
    run(&mut c, &mut bus, 1);
    assert_eq!((c.regs().ar[1], c.regs().ar[4], c.regs().pc), (0, 3, CODE + 6));
}

#[test]
fn a_9e_xccpart_entered_on_its_own_still_tests_its_condition() {
    // a 9Eh XCCPART entered on its own conditions nothing but still tests, so overflow(ACx) clears ACOVx ("When this
    // condition is used, the corresponding ACOVx is cleared to 0", SPRU375G Table 1-3)
    let mut a = Asm::default();
    a.ins(MOV_K4, &[(b'k', 1), (b'D', 9)], None, &[]);
    a.ins(XCCPART9E, &[(b'C', 0x60)], None, &[]);
    a.ins(MOV_K4, &[(b'k', 3), (b'D', 12)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.force_pc(CODE + 2);
    set(&mut c, Mode::acov(0), true);
    run(&mut c, &mut bus, 1);
    assert!(!c.mode(Mode::acov(0)));
    assert_eq!(c.regs().pc, CODE + 4);
}

#[test]
fn a_false_xccpart_moves_sp_by_two_for_a_two_word_push_or_pop() {
    // the address phase a false XCCPART keeps (p. 5-511) moves SP by two for the two-word stack rows: PSH dbl(ACx),
    // POP dbl(ACx), PSH src1, src2 (pp. 5-356 to 5-371)
    for (bits, fields, sp) in [
        ("0101000E xxssx111", vec![(b's', 0)], 0x2FFE),
        ("0101000E xxddx011", vec![(b'd', 0)], 0x3002),
        ("0011100E SSSSDDDD", vec![(b'S', 9), (b'D', 10)], 0x2FFE),
    ] {
        let mut a = Asm::default();
        a.ins(XCCPART96, &[(b'C', TC1)], None, &[]);
        a.ins(bits, &fields, None, &[]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        set(&mut c, Mode::Tc1, false);
        let r = c.regs_mut();
        (r.sp, r.ssp, r.ac[0]) = (0x3000, 0x3800, 0x1234_5678);
        run(&mut c, &mut bus, 2);
        let r = c.regs();
        assert_eq!((r.sp, r.ac[0]), (sp, 0x1234_5678), "{bits}");
    }
}

#[test]
fn a_96_paired_by_an_enable_bit_stops() {
    // no build has one and SPRU374G names no opcode for it: the placement is unknown [U] (L3-XCC-9E)
    for xcc in [XCC96, XCCPART96] {
        let mut a = Asm::default();
        a.ins(xcc, &[(b'C', TC1)], None, &[]);
        a.par(MOV_K4, &[(b'k', 1), (b'D', 9)]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        assert!(matches!(stop_of(&mut c, &mut bus, 1), Stop::Invalid(_)), "{xcc}");
        assert_eq!((c.regs().pc, c.regs().ar[1]), (CODE, 0), "{xcc}: nothing ran");
        // as a block loop's last packet it stops as that pair, not under p. 5-399's rule for a standalone XCC
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        let r = c.regs_mut();
        (r.loop_ctx, r.rsa[0], r.rea[0], r.brc[0]) = (2, CODE, CODE, 1);
        let why = stop_of(&mut c, &mut bus, 1);
        assert!(
            matches!(why, Stop::Invalid(w) if w.contains("enable-bit pair")),
            "{xcc} at a loop's end: {why:?}"
        );
    }
}

#[test]
fn what_xcc_cannot_control_stops() {
    // p. 5-507: the branches, calls, returns, repeats, IDLE, INTR/TRAP/RESET, XCC itself
    for (bits, fields) in [
        ("0100101E 0LLLLLLL", vec![(b'L', 0)]),
        ("0100110E kkkkkkkk", vec![(b'k', 1)]),
        ("0100100E xxxxx100", vec![]),
        (XCC96, vec![(b'C', TC1)]),
    ] {
        let mut a = Asm::default();
        a.ins(XCC96, &[(b'C', TC1)], None, &[]);
        a.ins(bits, &fields, None, &[]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        assert!(matches!(stop_of(&mut c, &mut bus, 2), Stop::Invalid(_)), "{bits}");
    }
    // the 9Fh form's position is unknown [U]: it stops
    let mut a = Asm::default();
    a.ins("10011111 0CCCCCCC", &[(b'C', TC1)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    assert!(matches!(stop_of(&mut c, &mut bus, 1), Stop::Invalid(_)));
}

#[test]
fn an_overflow_test_clears_acovx_once() {
    // XCC overflow(AC0): true while ACOV0 is set, and the test clears it (Table 1-3)
    let mut a = Asm::default();
    a.ins(XCC96, &[(b'C', 0x60)], None, &[]);
    a.ins(MOV_K4, &[(b'k', 1), (b'D', 9)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    set(&mut c, Mode::Acov0, true);
    run(&mut c, &mut bus, 2);
    assert_eq!((c.regs().ar[1], c.mode(Mode::Acov0)), (1, false));
}
