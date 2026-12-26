// SPDX-License-Identifier: MPL-2.0

//! The P unit's flow, hand-derived from SPRU374G: branches, the conditions (Table 1-3), compare and branch (p. 5-97)
//! across C54CM and M40, the branch on an auxiliary register (p. 5-94), calls and returns in the three stack
//! configurations (SPRU371F §4.3–§4.4, Figures 4-2 and 4-3), the far branch's BRAF (SPRU371F §2.10.2.2) and the pairs
//! SPRU374G §2.2 forbids. Also the stack configuration vector 0 selects (SPRU371F Table 4-2; the delta register's
//! `L3-STACK`) and the core facts a bus states.

mod support;

use ngfxe_cpu_c55x::{
    BareBus, BusFault, C55xBus, Config, CoreFacts, Lead3, LineFall, MmapHigh, MmrPages, Mode, Regs, St2High, StackMode,
    StatusLayout, Step, Stop, Trip, VectorReturn, VectorSlot, status,
};
use ngfxe_emu_core::Origin;
use ngfxe_isa_c55x::table::Qual;
use support::p_unit::{HANDLERS, ar, c54_config, fixed, handler, lower, raise, ready, rel, set, stop_of};
use support::{Asm, CODE, core_with, run, set_lead3};

const CMP_BR: &str = "01101111 SSSSRRxu KKKKKKKK LLLLLLLL";
const BCC_AR: &str = "11111100 MMMMMMMM LLLLLLLL LLLLLLLL";
const CALL_L16: &str = "0000100E LLLLLLLL LLLLLLLL";
const CALL_ACX: &str = "10010010 xxxxxxss";
const RET: &str = "0100100E xxxxx100";
const NOP: &str = "0010000E";
const RETI: &str = "0100100E xxxxx101";
const RESET: &str = "10010100 xxxxxxxx";
const PSH: &str = "0101000E SSSSx110";
const POP: &str = "0101000E DDDDx010";
const PSH2: &str = "0011100E SSSSDDDD";
const POP2: &str = "0011101E SSSSDDDD";
const RPT_K8: &str = "0100110E kkkkkkkk";
const MOV_K4: &str = "0011110E kkkkDDDD";
const BCC_L8: &str = "0000010E xCCCCCCC LLLLLLLL";
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
const B_P24: &str = "01101010 PPPPPPPP PPPPPPPP PPPPPPPP";
const CALLCC_L16: &str = "01101110 xCCCCCCC LLLLLLLL LLLLLLLL";
const RETCC: &str = "0000001E xCCCCCCC xxxxxxxx";

#[test]
fn branches_count_from_the_bundles_end() {
    // B L16 +5 skips a 5-byte gap; B P24 is absolute
    let mut a = Asm::default();
    a.ins(B_L16, &[(b'L', 5)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, CODE + 3 + 5);
    let mut a = Asm::default();
    a.ins(B_P24, &[(b'P', 0x01_2345)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, 0x01_2345);
    assert_eq!(c.cycles(), 5, "B P24: 5 cycles (SPRU374G p. 5-85)");
    // a branch that opens a pair counts from the pair's end
    let mut a = Asm::default();
    a.ins(B_L16, &[(b'L', 0)], None, &[]);
    a.par(MOV_K4, &[(b'k', 9), (b'D', 9)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 1);
    assert_eq!(
        (c.regs().pc, c.regs().ar[1]),
        (CODE + 5, 9),
        "the pair ran as one bundle"
    );
    assert_eq!(c.instret(), 2);
}

#[test]
fn the_tc_conditions_over_all_four_inputs() {
    // SPRU374G Table 1-3: `&` (110 10xx), `|` (111 10xx), `^` (111 11xx) and their negated forms (code bit 1 negates
    // TC1, bit 0 TC2), over all four TC1/TC2 values
    type Op = fn(bool, bool) -> bool;
    let ops: [(u32, Op); 3] = [(0x68, |a, b| a & b), (0x78, |a, b| a | b), (0x7C, |a, b| a ^ b)];
    for (base, op) in ops {
        for neg in 0..4u32 {
            let cond = base | neg;
            for (tc1, tc2) in [(false, false), (false, true), (true, false), (true, true)] {
                let mut a = Asm::default();
                a.ins(BCC_L8, &[(b'C', cond), (b'L', 4)], None, &[]);
                let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
                set_lead3(c.regs_mut(), Mode::Tc1, tc1);
                set_lead3(c.regs_mut(), Mode::Tc2, tc2);
                run(&mut c, &mut bus, 1);
                let taken = op(tc1 != (neg & 2 != 0), tc2 != (neg & 1 != 0));
                let want = if taken { CODE + 3 + 4 } else { CODE + 3 };
                assert_eq!(c.regs().pc, want, "cond {cond:02X}h, TC1 {tc1}, TC2 {tc2}");
            }
        }
    }
}

#[test]
fn conditions_on_registers_and_flags() {
    // (condition code, setup, taken)
    type Setup = fn(&mut Regs);
    let cases: [(u32, Setup, bool); 12] = [
        (0x00, |r| r.ac[0] = 0, true),                    // AC0 == #0
        (0x00, |r| r.ac[0] = 0x01_0000_0000, true), // AC0 == #0 under M40 = 0 (bits 31-0)... with C54CM = 1, 40 bits
        (0x10, |r| r.ac[0] = 5, true),              // AC0 != #0
        (0x28, |r| r.ar[0] = 0x8000, true),         // AR0 < #0
        (0x38, |r| r.ar[0] = 0, true),              // AR0 <= #0
        (0x44, |r| r.t[0] = 1, true),               // T0 > #0
        (0x5C, |r| r.ar[4] = 0xFFFF, false),        // AR4 >= #0
        (0x64, |r| set_lead3(r, Mode::Tc1, true), true), // TC1
        (0x74, |r| set_lead3(r, Mode::Tc1, true), false), // !TC1
        (
            0x68,
            |r| {
                set_lead3(r, Mode::Tc1, true);
                set_lead3(r, Mode::Tc2, true);
            },
            true,
        ), // TC1 & TC2
        (0x7C, |r| set_lead3(r, Mode::Tc1, true), true), // TC1 ^ TC2
        (0x66, |r| set_lead3(r, Mode::Carry, false), false), // CARRY
    ];
    for (i, (cond, setup, taken)) in cases.into_iter().enumerate() {
        let mut a = Asm::default();
        a.ins(BCC_L8, &[(b'C', cond), (b'L', 4)], None, &[]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        set_lead3(c.regs_mut(), Mode::Tc1, false);
        set_lead3(c.regs_mut(), Mode::Tc2, false);
        setup(c.regs_mut());
        if i == 1 {
            // the Lead3, M40 = 0 and C54CM reading 0 (L3-ST1-BIT5): bits 31-0 compare
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().pc, CODE + 3 + 4, "the Lead3: bits 31-0");
            // revision 2 resets C54CM to 1: accumulators compare in 40 bits, so 01 0000 0000h is not 0
            for (c54cm, want) in [(true, CODE + 3), (false, CODE + 3 + 4)] {
                let (mut c, mut bus) = core_with(Config::rev2(), &a.bytes);
                assert!(status::set(StatusLayout::Rev2, c.regs_mut(), Mode::C54cm, c54cm));
                setup(c.regs_mut());
                run(&mut c, &mut bus, 1);
                assert_eq!(c.regs().pc, want, "revision 2, C54CM = {c54cm}");
            }
            continue;
        }
        run(&mut c, &mut bus, 1);
        let want = if taken { CODE + 3 + 4 } else { CODE + 3 };
        assert_eq!(c.regs().pc, want, "case {i}: cond {cond:02X}h");
        assert_eq!(c.cycles(), if taken { 6 } else { 5 }, "case {i}");
    }
    // overflow(AC1) tests ACOV1 and clears it (SPRU374G Table 1-3)
    let mut a = Asm::default();
    a.ins(BCC_L8, &[(b'C', 0x61), (b'L', 0)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    set_lead3(c.regs_mut(), Mode::Acov1, true);
    run(&mut c, &mut bus, 1);
    assert!(!c.mode(Mode::Acov1));
    // a reserved code stops under revision 2, and is true under the Lead3 (US 6,658,578 Table 61's note [R])
    let mut a = Asm::default();
    a.ins(BCC_L8, &[(b'C', 0x67), (b'L', 4)], None, &[]);
    let (mut c, mut bus) = core_with(Config::rev2(), &a.bytes);
    assert_eq!(c.step(&mut bus), Step::Stopped);
    assert_eq!(c.take_stop().unwrap().stop, Stop::Condition(0x67));
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, CODE + 3 + 4, "taken");
}

/// `BCC L8, src RELOP K8` with label +4, from a core in `cfg` prepared by `setup`: (taken, cycles).
fn compare(cfg: Config, s: u32, relop: u32, u: u32, k: u32, setup: impl Fn(&mut Lead3<BareBus>)) -> (bool, u64) {
    let mut a = Asm::default();
    a.ins(
        CMP_BR,
        &[(b'S', s), (b'R', relop), (b'u', u), (b'K', k), (b'L', 4)],
        None,
        &[],
    );
    let (mut c, mut bus) = core_with(cfg, &a.bytes);
    setup(&mut c);
    run(&mut c, &mut bus, 1);
    let taken = c.regs().pc == CODE + 4 + 4;
    assert!(taken || c.regs().pc == CODE + 4, "pc {:06X}", c.regs().pc);
    (taken, c.cycles())
}

#[test]
fn compare_and_branch_by_width_sign_and_relation() {
    let l3 = Config::lead3;
    // 16-bit registers: K8 sign-extended, or zero-extended with U (p. 5-97)
    assert_eq!(
        compare(l3(), 11, 1, 0, 0, |c| c.regs_mut().ar[3] = 0x8000),
        (true, 7),
        "AR3 < #0 signed"
    );
    assert_eq!(
        compare(l3(), 11, 1, 1, 0, |c| c.regs_mut().ar[3] = 0x8000),
        (false, 6),
        "AR3 < #0 unsigned"
    );
    assert!(
        compare(l3(), 9, 0, 0, 0xFF, |c| c.regs_mut().ar[1] = 0xFFFF).0,
        "AR1 == #-1"
    );
    assert!(
        !compare(l3(), 9, 0, 1, 0xFF, |c| c.regs_mut().ar[1] = 0xFFFF).0,
        "AR1 == #255 unsigned"
    );
    assert!(compare(l3(), 6, 2, 0, 5, |c| c.regs_mut().t[2] = 5).0, "T2 >= #5");
    assert!(!compare(l3(), 6, 2, 0, 6, |c| c.regs_mut().t[2] = 5).0, "T2 >= #6");
    assert!(!compare(l3(), 4, 3, 0, 7, |c| c.regs_mut().t[0] = 7).0, "T0 != #7");
    assert!(compare(l3(), 4, 3, 0, 8, |c| c.regs_mut().t[0] = 7).0, "T0 != #8");
    // an accumulator: 32 bits with C54CM = 0 and M40 = 0 (ACx(31-0) = 8000 0000h is negative) ...
    for cfg in [Config::lead3(), Config::rev2()] {
        let (t, _) = compare(cfg, 0, 1, 0, 0, |c| {
            set(c, Mode::C54cm, false);
            c.regs_mut().ac[0] = 0x00_8000_0000;
        });
        assert!(t, "{:?}: AC0(31-0) < 0", cfg.status);
        // ... 40 bits with C54CM = 1 where the layout has C54CM (00 8000 0000h is positive), else the width its fixed
        // value gives
        let (t, _) = compare(cfg, 0, 1, 0, 0, |c| {
            set(c, Mode::C54cm, true);
            c.regs_mut().ac[0] = 0x00_8000_0000;
        });
        let c54 = fixed(cfg, Mode::C54cm).unwrap_or(true);
        assert_eq!(t, !c54, "{:?}: C54CM = {c54}", cfg.status);
    }
    // ... and 40 bits with M40 = 1 where the layout has M40 (revision 2's; the Lead3's reads 0)
    let (t, _) = compare(Config::rev2(), 0, 1, 0, 0, |c| {
        set(c, Mode::C54cm, false);
        set(c, Mode::M40, true);
        c.regs_mut().ac[0] = 0x00_8000_0000;
    });
    assert!(!t, "revision 2, M40 = 1: 40-bit compare");
    // unsigned 40 bits: FF FFFF FFFFh >= 255; signed: -1 >= -1 and not < -1
    assert!(compare(l3(), 1, 2, 1, 0xFF, |c| c.regs_mut().ac[1] = 0xFF_FFFF_FFFF).0);
    assert!(compare(l3(), 1, 2, 0, 0xFF, |c| c.regs_mut().ac[1] = 0xFF_FFFF_FFFF).0);
    assert!(!compare(l3(), 1, 1, 0, 0xFF, |c| c.regs_mut().ac[1] = 0xFF_FFFF_FFFF).0);
    // unsigned 32 bits: 8000 0000h >= 7Fh
    assert!(
        compare(l3(), 0, 2, 1, 0x7F, |c| {
            set(c, Mode::C54cm, false);
            c.regs_mut().ac[0] = 0x00_8000_0000;
        })
        .0
    );
}

/// `BCC L16, <operand> != #0` to +5, operand byte `m` (K16 `ext`), ARMS = `arms`, from `setup`: (taken, the registers
/// after, cycles).
fn bcc_ar_in(arms: bool, m: u32, ext: Option<u32>, setup: impl Fn(&mut Regs)) -> (bool, Regs, u64) {
    let mut a = Asm::default();
    a.ins(BCC_AR, &[(b'M', m), (b'L', 5)], ext, &[]);
    let len = a.bytes.len() as u32;
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    set(&mut c, Mode::Arms, arms);
    assert_eq!(c.mode(Mode::Arms), arms);
    setup(c.regs_mut());
    run(&mut c, &mut bus, 1);
    let taken = c.regs().pc == CODE + len + 5;
    assert!(taken || c.regs().pc == CODE + len);
    (taken, *c.regs(), c.cycles())
}

/// [`bcc_ar_in`] in DSP mode.
fn bcc_ar(m: u32, ext: Option<u32>, setup: impl Fn(&mut Regs)) -> (bool, Regs, u64) {
    bcc_ar_in(false, m, ext, setup)
}

#[test]
fn the_branch_on_an_auxiliary_register_compares_its_premodified_content() {
    // *AR1(#6): AR1 itself is compared, not AR1 + 6 (p. 5-95, example 1: "the content of AR1 is compared")
    let (t, r, cy) = bcc_ar(ar(1, 0b0110), Some(6), |r| r.ar[1] = 5);
    assert!(t && r.ar[1] == 5 && cy == 6);
    let (t, _, cy) = bcc_ar(ar(1, 0b0110), Some(6), |r| r.ar[1] = 0);
    assert!(!t && cy == 5, "AR1 = 0 although AR1 + 6 is not");
    // *AR3-: compared before the decrement, decremented anyway (p. 5-96, example 2)
    let (t, r, _) = bcc_ar(ar(3, 0b0010), None, |r| r.ar[3] = 0);
    assert!(!t);
    assert_eq!(r.ar[3], 0xFFFF);
    // *+AR2: compared after the increment
    let (t, r, _) = bcc_ar(ar(2, 0b1100), None, |r| r.ar[2] = 0xFFFF);
    assert!(!t);
    assert_eq!(r.ar[2], 0);
    // *AR4+: compared before the increment
    let (t, r, _) = bcc_ar(ar(4, 0b0001), None, |r| r.ar[4] = 0xFFFF);
    assert!(t);
    assert_eq!(r.ar[4], 0);
    // *+AR5(#-1): compared after the pre-modification, alike in DSP and control mode (the two modes differ only in
    // codes 1000-1111)
    for arms in [false, true] {
        let (t, r, _) = bcc_ar_in(arms, ar(5, 0b0111), Some(0xFFFF), |r| r.ar[5] = 1);
        assert!(!t, "ARMS = {arms}: AR5 + (-1) = 0 is compared");
        assert_eq!(r.ar[5], 0, "ARMS = {arms}");
    }
    // a direct operand names no auxiliary register: refused
    let mut a = Asm::default();
    a.ins(BCC_AR, &[(b'M', 5 << 1), (b'L', 5)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    assert!(matches!(stop_of(&mut c, &mut bus, 1), Stop::Invalid(_)));
}

/// `CALL A` at CODE; `A: CALL B; RET`; `B: RET`: the addresses.
fn nested() -> (Vec<u8>, u32, u32, u32, u32) {
    let mut a = Asm::default();
    a.ins(CALL_L16, &[(b'L', 1)], None, &[]); // to A, past one NOP
    let ret_a = a.here(CODE);
    a.ins(NOP, &[], None, &[]);
    let at_a = a.here(CODE);
    a.ins(CALL_L16, &[(b'L', 2)], None, &[]); // to B, past the RET (2 bytes)
    let ret_b = a.here(CODE);
    a.ins(RET, &[], None, &[]);
    let at_b = a.here(CODE);
    a.ins(RET, &[], None, &[]);
    (a.bytes, ret_a, at_a, ret_b, at_b)
}

#[test]
fn calls_nest_in_the_three_stack_configurations() {
    for mode in [StackMode::Single32, StackMode::DualSlow, StackMode::DualFast] {
        let (code, ret_a, at_a, ret_b, at_b) = nested();
        let (mut c, mut bus) = core_with(Config::lead3(), &code);
        // the caller runs inside a level-0 block repeat (C54CM = 0) whose loop spans the code
        set(&mut c, Mode::C54cm, false);
        let r = c.regs_mut();
        r.stack = mode;
        r.sp = 0x3000;
        r.ssp = 0x3800;
        r.reta = 0x12_3456;
        r.cfct = 0x03;
        r.loop_ctx = 0x02;
        r.rsa[0] = CODE;
        r.rea[0] = CODE + 0x100;
        run(&mut c, &mut bus, 1);
        assert_eq!(c.regs().pc, at_a, "{mode:?}");
        run(&mut c, &mut bus, 1);
        assert_eq!(c.regs().pc, at_b, "{mode:?}");
        let r = *c.regs();
        assert_eq!(
            (r.sp, r.ssp, r.loop_ctx),
            (0x2FFE, 0x37FE, 0),
            "{mode:?}: two words on each stack"
        );
        let w = |a: u32| bus.word(a).unwrap();
        match mode {
            StackMode::DualFast => {
                // Figure 4-3: the first call saved RETA/CFCT (X, Y), the second RETA/CFCT (return A, its context)
                assert_eq!((w(0x2FFF), w(0x37FF)), (0x3456, 0x0312), "{mode:?}");
                assert_eq!((w(0x2FFE), w(0x37FE)), (ret_a as u16, 0x0200 | (ret_a >> 16) as u16));
                assert_eq!((r.reta, r.cfct), (ret_b, 0));
            }
            _ => {
                // Figure 4-2: each call's return address and loop context on the stacks
                assert_eq!(
                    (w(0x2FFF), w(0x37FF)),
                    (ret_a as u16, 0x0200 | (ret_a >> 16) as u16),
                    "{mode:?}"
                );
                assert_eq!((w(0x2FFE), w(0x37FE)), (ret_b as u16, (ret_b >> 16) as u16), "{mode:?}");
            }
        }
        run(&mut c, &mut bus, 1); // B's RET
        assert_eq!((c.regs().pc, c.regs().loop_ctx), (ret_b, 0), "{mode:?}");
        run(&mut c, &mut bus, 1); // A's RET: the caller's loop is active again
        let r = c.regs();
        assert_eq!(
            (r.pc, r.loop_ctx, r.sp, r.ssp),
            (ret_a, 0x02, 0x3000, 0x3800),
            "{mode:?}"
        );
        if mode == StackMode::DualFast {
            assert_eq!((r.reta, r.cfct), (0x12_3456, 0x03), "RETA and CFCT back");
        }
        // cycles: CALL 6 + CALL 6 + RET 5 + RET 5 (SPRU374G pp. 5-127, 5-377)
        assert_eq!(c.cycles(), 22);
    }
}

/// `CALL sub; MOV #1, AR1; B $` then `sub: MOV #2, AR2; RET`.
fn call_program(cc: bool) -> Asm {
    let mut a = Asm::default();
    if cc {
        a.ins(CALLCC_L16, &[(b'C', 0x64), (b'L', 4)], None, &[]); // TC1
    } else {
        a.ins(CALL_L16, &[(b'L', 4)], None, &[]);
    }
    let at = a.here(CODE);
    a.ins(MOV_K4, &[(b'k', 1), (b'D', 9)], None, &[]);
    a.ins("0100101E 0LLLLLLL", &[(b'L', 0x7E)], None, &[]); // B $
    assert_eq!(a.here(CODE), at + 4);
    a.ins(MOV_K4, &[(b'k', 2), (b'D', 10)], None, &[]);
    a.ins(RET, &[], None, &[]);
    a
}

#[test]
fn calls_and_returns_in_the_three_stack_configurations() {
    let len = if call_program(false).bytes[0] & 0xF0 == 0 { 3 } else { 4 };
    for mode in [StackMode::Single32, StackMode::DualSlow, StackMode::DualFast] {
        let (mut c, mut bus) = core_with(Config::lead3(), &call_program(false).bytes);
        let r = c.regs_mut();
        r.stack = mode;
        r.sp = 0x3000;
        r.ssp = 0x3800;
        r.reta = 0x00_ABCD;
        r.cfct = 0x81;
        r.loop_ctx = 0x02;
        run(&mut c, &mut bus, 1); // CALL
        let ret = CODE + len;
        let r = c.regs();
        assert_eq!(
            (r.sp, r.ssp, r.loop_ctx),
            (0x2FFF, 0x37FF, 0),
            "{mode:?}: one word on each stack"
        );
        let (d, s) = (bus.word(0x2FFF).unwrap(), bus.word(0x37FF).unwrap());
        match mode {
            StackMode::DualFast => {
                // RETA and CFCT saved, then loaded with the return and the loop context (SPRU371F §4.4.1)
                assert_eq!((d, s), (0xABCD, 0x8100), "{mode:?}");
                assert_eq!((r.reta, r.cfct), (ret, 0x02));
            }
            _ => assert_eq!((d, s), (ret as u16, 0x0200 | (ret >> 16) as u16), "{mode:?}"),
        }
        run(&mut c, &mut bus, 2); // MOV, RET
        let r = c.regs();
        assert_eq!(
            (r.pc, r.ar[2], r.sp, r.ssp, r.loop_ctx),
            (ret, 2, 0x3000, 0x3800, 0x02),
            "{mode:?}"
        );
        if mode == StackMode::DualFast {
            assert_eq!(
                (r.reta, r.cfct),
                (0x00_ABCD, 0x81),
                "RETA and CFCT back from the stacks"
            );
        }
        assert_eq!(c.cycles(), 6 + 1 + 5);
    }
    // CALLCC on TC1: not taken, then taken; RETCC
    let (mut c, mut bus) = core_with(Config::lead3(), &call_program(true).bytes);
    set_lead3(c.regs_mut(), Mode::Tc1, false);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, CODE + 4, "not taken");
    let (mut c, mut bus) = core_with(Config::lead3(), &call_program(true).bytes);
    c.regs_mut().sp = 0x3000;
    c.regs_mut().ssp = 0x3800;
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, CODE + 4 + 4, "taken");
    let mut a = Asm::default();
    a.ins(RETCC, &[(b'C', 0x74)], None, &[]); // !TC1
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    set_lead3(c.regs_mut(), Mode::Tc1, true);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, CODE + 3, "RETCC not taken");
}

#[test]
fn call_acx_and_a_reserved_loop_context_on_return() {
    // CALL AC1: to AC1(23-0), 10 cycles; its RET comes back
    let mut a = Asm::default();
    a.ins(CALL_ACX, &[(b's', 1)], None, &[]);
    let back = a.here(CODE);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    let mut sub = Asm::default();
    sub.ins(RET, &[], None, &[]);
    bus.load(0x1800, &sub.bytes);
    c.regs_mut().ac[1] = 0xAB_0000_1800;
    c.regs_mut().sp = 0x3000;
    c.regs_mut().ssp = 0x3800;
    run(&mut c, &mut bus, 1);
    assert_eq!((c.regs().pc, c.cycles()), (0x1800, 10));
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, back);
    // a return whose loop context carries a block-repeat code Table 2-11 reserves stops
    let mut a = Asm::default();
    a.ins(RET, &[], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.regs_mut().sp = 0x2FFF;
    c.regs_mut().ssp = 0x37FF;
    bus.load(0x37FF * 2, &[0x05, 0x00]); // loop context 05h: reserved
    assert!(matches!(stop_of(&mut c, &mut bus, 1), Stop::Invalid(_)));
}

#[test]
fn a_far_branch_or_call_clears_braf_in_the_c54_mode() {
    // SPRU371F §2.10.2.2: FB and FCALL (B P24, CALL P24) clear BRAF; the other branches do not, not even the
    // conditional far BCC P24 and CALLCC P24 (taken, on TC1)
    for (bits, fields, cleared) in [
        ("01101010 PPPPPPPP PPPPPPPP PPPPPPPP", vec![(b'P', 0x1800)], true),
        ("01101100 PPPPPPPP PPPPPPPP PPPPPPPP", vec![(b'P', 0x1800)], true),
        ("0000011E LLLLLLLL LLLLLLLL", vec![(b'L', 0x0100)], false),
        (CALL_L16, vec![(b'L', 0x0100)], false),
        (
            "01101000 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP",
            vec![(b'C', 0x64), (b'P', 0x1800)],
            false,
        ),
        (
            "01101001 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP",
            vec![(b'C', 0x64), (b'P', 0x1800)],
            false,
        ),
    ] {
        let mut a = Asm::default();
        a.ins(bits, &fields, None, &[]);
        let (mut c, mut bus) = core_with(c54_config(), &a.bytes);
        c.regs_mut().sp = 0x3000;
        c.regs_mut().ssp = 0x3800;
        set(&mut c, Mode::C54cm, true);
        set(&mut c, Mode::Braf, true);
        set(&mut c, Mode::Tc1, true);
        run(&mut c, &mut bus, 1);
        assert_eq!(c.mode(Mode::Braf), !cleared, "{bits}");
        // with C54CM = 0 BRAF is unused and nothing clears it, in both layouts
        for cfg in [c54_config(), Config::lead3()] {
            let (mut c, mut bus) = core_with(cfg, &a.bytes);
            c.regs_mut().sp = 0x3000;
            c.regs_mut().ssp = 0x3800;
            set(&mut c, Mode::C54cm, false);
            set(&mut c, Mode::Braf, true);
            run(&mut c, &mut bus, 1);
            assert!(c.mode(Mode::Braf), "{bits}, C54CM = 0, {:?}", cfg.status);
        }
    }
}

#[test]
fn the_pairs_spru374g_forbids_stop() {
    // INTR, TRAP, RESET, IDLE, BCC P24, CALLCC P24 never in parallel (§2.2): each followed by NOP with the E bit
    for (bits, fields) in [
        ("10010101 0xxkkkkk", vec![(b'k', 5)]),
        ("10010101 1xxkkkkk", vec![(b'k', 5)]),
        ("10010100 xxxxxxxx", vec![]),
        ("01111010 xxxxxxxx xxxxxxxx xxxx110x", vec![]),
        (
            "01101000 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP",
            vec![(b'C', 0x64), (b'P', 0x1800)],
        ),
        (
            "01101001 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP",
            vec![(b'C', 0x64), (b'P', 0x1800)],
        ),
    ] {
        let mut a = Asm::default();
        a.ins(bits, &fields, None, &[]);
        a.par(NOP, &[]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        assert!(matches!(stop_of(&mut c, &mut bus, 1), Stop::Pair(_)), "{bits}");
    }
    // RET || MOV #1, AR1: the pair runs, the return wins the flow (the E-bit reading)
    let mut a = Asm::default();
    a.ins(RET, &[], None, &[]);
    a.par("0011110E kkkkDDDD", &[(b'k', 1), (b'D', 9)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.regs_mut().sp = 0x2FFF;
    c.regs_mut().ssp = 0x37FF;
    bus.load(0x2FFF * 2, &[0x18, 0x00]);
    run(&mut c, &mut bus, 1);
    assert_eq!((c.regs().pc, c.regs().ar[1], c.instret()), (0x1800, 1, 2));
}

#[test]
fn the_cache_bits_flush_where_the_layout_places_them() {
    // BSET/BCLR k4, ST3_55 on CAFRZ, CAEN or CACLR flushes the pipeline (5 cycles, SPRU374G p. 5-112), wherever the
    // layout places them; any other bit 1 cycle
    const BSET: [&str; 4] = [
        "0100011E kkkk0001",
        "0100011E kkkk0011",
        "0100011E kkkk0101",
        "0100011E kkkk0111",
    ];
    for cfg in [Config::lead3(), Config::rev2()] {
        let places: Vec<(u8, u8)> = [Mode::Cafrz, Mode::Caen, Mode::Caclr]
            .into_iter()
            .filter_map(|m| match status::place(cfg.status, m) {
                ngfxe_cpu_c55x::Place::At { reg, bit } => Some((reg, bit)),
                ngfxe_cpu_c55x::Place::Fixed(_) => None,
            })
            .collect();
        assert_eq!(places.len(), 3, "{:?}: the cache bits have places", cfg.status);
        for bit in 0..16u8 {
            let mut a = Asm::default();
            a.ins(BSET[3], &[(b'k', u32::from(bit))], None, &[]);
            let (mut c, mut bus) = core_with(cfg, &a.bytes);
            run(&mut c, &mut bus, 1);
            let want = if places.contains(&(3, bit)) { 5 } else { 1 };
            assert_eq!(c.cycles(), want, "{:?}: BSET #{bit}, ST3_55", cfg.status);
        }
        // and the same bit number in another register is no cache bit
        let (reg, bit) = places[0];
        let other = (reg + 1) % 4;
        let mut a = Asm::default();
        a.ins(BSET[usize::from(other)], &[(b'k', u32::from(bit))], None, &[]);
        let (mut c, mut bus) = core_with(cfg, &a.bytes);
        run(&mut c, &mut bus, 1);
        assert_eq!(c.cycles(), 1, "{:?}: BSET #{bit}, ST{other}_55", cfg.status);
    }
}

#[test]
fn a_write_of_0_to_brc0_clears_braf_in_the_c54_mode() {
    // SPRU371F §2.10.2.2: "an instruction writes 0 to the block-repeat counter, BRC0. BRAF is automatically cleared one
    // cycle later": any write of 0, whatever BRC0 held
    for (brc0, c54, cleared) in [(0u16, true, true), (5, true, true), (0, false, false)] {
        let mut a = Asm::default();
        a.ins("0001011E kkkkkkkk kkkk1001", &[(b'k', 0)], None, &[]); // MOV #0, BRC0
        let (mut c, mut bus) = core_with(c54_config(), &a.bytes);
        c.regs_mut().brc[0] = brc0;
        set(&mut c, Mode::C54cm, c54);
        set(&mut c, Mode::Braf, true);
        run(&mut c, &mut bus, 1);
        assert_eq!(
            (c.regs().brc[0], c.mode(Mode::Braf)),
            (0, !cleared),
            "BRC0 {brc0}, C54CM {c54}"
        );
    }
}

// ---- the stack configuration vector 0 selects (SPRU371F Table 4-2; the delta register's L3-STACK) ------------------

/// A core of `cfg` that boots through vector 0 at FFFF00h (IVPD = FFFFh, SPRU371F §5.5) to `code` at [`CODE`]; bits
/// 5–4 of the record's byte 0, `byte0`, are the vector's bits 29–28, the stack configuration (Table 4-2).
fn from_reset(cfg: Config, byte0: u8, code: &[u8]) -> (Lead3<BareBus>, BareBus) {
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    let [_, hi, mid, lo] = CODE.to_be_bytes();
    bus.map_rom("vectors", 0xFF_FF00, vec![byte0, hi, mid, lo, 0x20, 0x20, 0x20, 0x20]);
    bus.load(CODE, code);
    (Lead3::new(cfg), bus)
}

/// One instruction's bytes.
fn one(bits: &str, fields: &[(u8, u32)]) -> Vec<u8> {
    let mut a = Asm::default();
    a.ins(bits, fields, None, &[]);
    a.bytes
}

#[test]
fn vector_0_selects_the_stacks_and_the_lead3_reads_10_as_its_dual_stack() {
    // revision 2: 00 dual with fast return, 01 dual with slow return, 10 the 32-bit stack (Table 4-2) [C:doc]. The
    // Lead3 reads 10 (every build's records begin 6Ah) as its own stacks, SP and SSP independent, with slow return
    // unless its bus states otherwise (the UPP's reading [S]); 00 and 01 as revision 2 (L3-STACK)
    for (byte0, rev2, lead3) in [
        (0x0A, StackMode::DualFast, StackMode::DualFast),
        (0x1A, StackMode::DualSlow, StackMode::DualSlow),
        (0x6A, StackMode::Single32, StackMode::DualSlow),
    ] {
        for (cfg, want) in [(Config::rev2(), rev2), (Config::lead3(), lead3)] {
            let (mut c, mut bus) = from_reset(cfg, byte0, &one(NOP, &[]));
            run(&mut c, &mut bus, 1);
            assert_eq!(
                (c.regs().stack, c.regs().pc),
                (want, CODE + 1),
                "{:?}, vector 0 byte {byte0:02X}",
                cfg.page
            );
            // RESET reads vector 0 again, at the current IVPD, with the same rule (p. 5-373)
            let (mut c, mut bus) = core_with(cfg, &one(RESET, &[]));
            bus.load(0x01_0000, &[byte0, 0x00, 0x18, 0x00]);
            let r = c.regs_mut();
            r.ivpd = 0x0100;
            r.stack = if want == StackMode::DualFast {
                StackMode::DualSlow
            } else {
                StackMode::DualFast
            };
            run(&mut c, &mut bus, 1);
            assert_eq!(
                (c.regs().stack, c.regs().pc),
                (want, 0x1800),
                "RESET, {:?}, byte {byte0:02X}",
                cfg.page
            );
        }
    }
    // 11 stays reserved in both models
    for cfg in [Config::rev2(), Config::lead3()] {
        let (mut c, mut bus) = from_reset(cfg, 0x3A, &one(NOP, &[]));
        assert_eq!(c.step(&mut bus), Step::Stopped, "{:?}", cfg.page);
        assert_eq!(c.take_stop().map(|r| r.stop), Some(Stop::StackConfig));
    }
}

/// The core facts the test buses state, by index: each differs from [`CoreFacts::REFERENCE`] in one fact.
const STATED: [CoreFacts; 6] = [
    CoreFacts {
        vector_return: VectorReturn::Fast,
        ..CoreFacts::REFERENCE
    },
    CoreFacts {
        vector_slot: VectorSlot::Executed,
        ..CoreFacts::REFERENCE
    },
    CoreFacts {
        mmap_high: MmapHigh::ReachesPage0,
        ..CoreFacts::REFERENCE
    },
    CoreFacts {
        st2_high: St2High::Zero,
        ..CoreFacts::REFERENCE
    },
    CoreFacts {
        mmr_pages: MmrPages::Below(0x60),
        ..CoreFacts::REFERENCE
    },
    CoreFacts {
        line_fall: LineFall::AtOnce,
        ..CoreFacts::REFERENCE
    },
];

/// A [`BareBus`] whose host states the facts [`STATED`]`[K]`.
struct Stated<const K: usize>(BareBus);

impl<const K: usize> ngfxe_emu_core::StepCrossing for Stated<K> {}

impl<const K: usize> C55xBus for Stated<K> {
    const CORE: CoreFacts = STATED[K];

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.0.fetch(addr, buf)
    }

    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.0.read(word, at)
    }

    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.0.write(word, value, at)
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.0.io_read(port, at)
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.0.io_write(port, value, at)
    }
}

impl<const K: usize> From<BareBus> for Stated<K> {
    fn from(b: BareBus) -> Self {
        Stated(b)
    }
}

/// The fast return's bus.
type FastReturn = Stated<0>;

#[test]
fn a_die_that_keeps_the_fast_return_reads_the_lead3s_10_as_the_dual_stack_with_it() {
    // TIKU's Lead3s keep the fast return for their vectors' 10 (05.50's C-DSP and A-DSP use RETA; the evidence in
    // `ngfxe_cpu_c55x::facts`) [C:fw, C:run]: with `vector_return` stated in its bus's C55xBus::CORE, the reset and
    // RESET read 10 as the dual stack with fast return; 00, 01 and revision 2 read as on the UPP
    for (byte0, rev2, lead3) in [
        (0x0A, StackMode::DualFast, StackMode::DualFast),
        (0x1A, StackMode::DualSlow, StackMode::DualSlow),
        (0x6A, StackMode::Single32, StackMode::DualFast),
    ] {
        for (cfg, want) in [(Config::rev2(), rev2), (Config::lead3(), lead3)] {
            let (_, bus) = from_reset(cfg, byte0, &one(NOP, &[]));
            let (mut c, mut bus) = (Lead3::new(cfg), FastReturn::from(bus));
            assert_eq!(c.step(&mut bus), Step::Ran, "{:?}, byte {byte0:02X}", cfg.page);
            assert_eq!(
                (c.regs().stack, c.regs().pc),
                (want, CODE + 1),
                "{:?}, vector 0 byte {byte0:02X}",
                cfg.page
            );
            let (_, bus) = core_with(cfg, &one(RESET, &[]));
            let mut bus = FastReturn::from(bus);
            bus.0.load(0x01_0000, &[byte0, 0x00, 0x18, 0x00]);
            let mut c = Lead3::new(cfg);
            c.force_pc(CODE);
            let r = c.regs_mut();
            r.ivpd = 0x0100;
            r.stack = if want == StackMode::DualFast {
                StackMode::DualSlow
            } else {
                StackMode::DualFast
            };
            assert_eq!(c.step(&mut bus), Step::Ran, "RESET, {:?}, byte {byte0:02X}", cfg.page);
            assert_eq!(
                (c.regs().stack, c.regs().pc),
                (want, 0x1800),
                "RESET, {:?}, byte {byte0:02X}",
                cfg.page
            );
        }
    }
}

#[test]
fn the_lead3s_pushes_and_pops_leave_ssp_its_calls_and_returns_move_both() {
    // L3-STACK: a push or a pop, of one word or two, moves SP alone; a call and its return move both, one word each
    // (US 6,658,578 §4.15 [R]). Revision 2's 32-bit stack moves both on each of them (SPRU371F §4.1) [C:doc]
    let sub = CODE + 0x100;
    let mut a = Asm::default();
    a.ins(NOP, &[], None, &[]); // the boot's first bundle
    a.ins(PSH, &[(b'S', 9)], None, &[]); // PSH AR1
    let end = a.here(CODE) + 3;
    a.ins(CALL_L16, &[(b'L', rel(end, sub, 16))], None, &[]);
    let back = a.here(CODE);
    a.ins(POP, &[(b'D', 9)], None, &[]); // POP AR1
    let mut s = Asm::default();
    s.ins(PSH, &[(b'S', 10)], None, &[]); // PSH AR2
    s.ins(PSH2, &[(b'S', 11), (b'D', 12)], None, &[]); // PSH AR3, AR4
    s.ins(POP2, &[(b'S', 11), (b'D', 12)], None, &[]); // POP AR3, AR4
    s.ins(POP, &[(b'D', 10)], None, &[]); // POP AR2
    s.ins(RET, &[], None, &[]);
    // (SP, SSP) after each bundle from the push on, per configuration; the call's two slots at 2FFEh and `sys`
    let lead3 = [
        (0x2FFF, 0x3800),
        (0x2FFE, 0x37FF),
        (0x2FFD, 0x37FF),
        (0x2FFB, 0x37FF),
        (0x2FFD, 0x37FF),
        (0x2FFE, 0x37FF),
        (0x2FFF, 0x3800),
        (0x3000, 0x3800),
    ];
    let rev2 = [
        (0x2FFF, 0x37FF),
        (0x2FFE, 0x37FE),
        (0x2FFD, 0x37FD),
        (0x2FFB, 0x37FB),
        (0x2FFD, 0x37FD),
        (0x2FFE, 0x37FE),
        (0x2FFF, 0x37FF),
        (0x3000, 0x3800),
    ];
    for (cfg, want, sys) in [(Config::lead3(), lead3, 0x37FFu32), (Config::rev2(), rev2, 0x37FE)] {
        let (mut c, mut bus) = from_reset(cfg, 0x6A, &a.bytes);
        bus.load(sub, &s.bytes);
        run(&mut c, &mut bus, 1);
        c.regs_mut().sp = 0x3000;
        c.regs_mut().ssp = 0x3800;
        for (i, &(sp, ssp)) in want.iter().enumerate() {
            run(&mut c, &mut bus, 1);
            assert_eq!((c.regs().sp, c.regs().ssp), (sp, ssp), "{:?}, bundle {i}", cfg.page);
            if i == 1 {
                // the return address's two halves, at the call's two slots (Figure 4-2)
                let (d, h) = (bus.word(0x2FFE).unwrap(), bus.word(sys).unwrap());
                assert_eq!(u32::from(h & 0xFF) << 16 | u32::from(d), back, "{:?}", cfg.page);
            }
        }
        assert_eq!(c.regs().pc, back + 2, "{:?}", cfg.page);
    }
}

#[test]
fn an_interrupt_deep_in_the_stacks_leaves_the_interrupted_functions_return() {
    // the firmware's shape (L3-STACK, family A): the system stack 75 words above the data stack's top; a function
    // called from page 0 is interrupted, and its handler (in page 1) pushes 71 words and calls. On the Lead3's stacks
    // the function returns home. On revision 2's 32-bit stack the pushes take SSP down to the data stack, the call's
    // system word (loop context 0, return bits 23-16 01h) overwrites the function's return address, and it returns to
    // 000001h in the MMR block, where the core stops (A 04.08, step 26,100,901)
    const DATA_TOP: u16 = 0x3000;
    const SYSTEM_TOP: u16 = DATA_TOP + 75;
    let f = CODE + 0x100;
    let mut a = Asm::default();
    a.ins(NOP, &[], None, &[]); // the boot's first bundle
    let end = a.here(CODE) + 3;
    a.ins(CALL_L16, &[(b'L', rel(end, f, 16))], None, &[]);
    let back = a.here(CODE);
    a.ins(NOP, &[], None, &[]);
    let mut body = Asm::default();
    for _ in 0..4 {
        body.ins(NOP, &[], None, &[]);
    }
    body.ins(RET, &[], None, &[]);
    let (h, g) = (handler(5), handler(5) + 0x20);
    assert_eq!(h >> 16, HANDLERS >> 16, "the handler in page 1");
    let mut isr = Asm::default();
    isr.ins(RPT_K8, &[(b'k', 70)], None, &[]);
    isr.ins(PSH, &[(b'S', 9)], None, &[]);
    let end = isr.here(h) + 3;
    isr.ins(CALL_L16, &[(b'L', rel(end, g, 16))], None, &[]);
    isr.ins(RPT_K8, &[(b'k', 70)], None, &[]);
    isr.ins(POP, &[(b'D', 9)], None, &[]);
    isr.ins(RETI, &[], None, &[]);
    for (cfg, home) in [(Config::lead3(), true), (Config::rev2(), false)] {
        let (mut c, mut bus) = from_reset(cfg, 0x6A, &a.bytes);
        run(&mut c, &mut bus, 1);
        ready(&mut c, &mut bus);
        bus.load(f, &body.bytes);
        bus.load(h, &isr.bytes);
        bus.load(g, &one(RET, &[]));
        c.regs_mut().sp = DATA_TOP;
        c.regs_mut().ssp = SYSTEM_TOP;
        run(&mut c, &mut bus, 2); // the call, the function's first NOP
        raise(&mut c, 5);
        run(&mut c, &mut bus, 1); // the interrupt's entry and the handler's first bundle
        lower(&mut c);
        let mut stopped = None;
        for _ in 0..400 {
            if c.regs().pc == back {
                break;
            }
            if c.step(&mut bus) == Step::Stopped {
                stopped = c.take_stop();
                break;
            }
        }
        if home {
            assert_eq!(stopped, None, "{:?}", cfg.page);
            let r = c.regs();
            assert_eq!((r.pc, r.sp, r.ssp), (back, DATA_TOP, SYSTEM_TOP), "{:?}", cfg.page);
            assert_eq!(
                bus.word(u32::from(DATA_TOP) - 1),
                Some(back as u16),
                "its return address kept"
            );
        } else {
            let s = stopped.expect("revision 2's 32-bit stack returns into the MMR block's program addresses");
            assert_eq!(s.pc, 0x00_0001, "{:?}", cfg.page);
            assert!(
                matches!(s.stop, Stop::Invalid(t) if t.contains("MMR block")),
                "{:?}",
                s.stop
            );
        }
    }
}

#[test]
fn a_programs_write_of_braf_trips() {
    // SPRU371F §2.10.2.2: the pipeline does not protect BRAF. `BSET`/`BCLR #15, ST1_55` and a store to ST1_55's MMR
    // (03h) trip once when they change it, not when they leave it, in both layouts (BRAF is ST1_55 bit 15 in both, the
    // delta register's status table)
    const BSET_ST1: &str = "0100011E kkkk0011";
    const BCLR_ST1: &str = "0100011E kkkk0010";
    const MOV_SRC_SMEM: &str = "1100SSSS MMMMMMMM"; // not-a-model-name: an opcode bit pattern
    for cfg in [Config::lead3(), Config::rev2()] {
        for (bits, before, trips) in [
            (BSET_ST1, false, 1),
            (BSET_ST1, true, 0),
            (BCLR_ST1, true, 1),
            (BCLR_ST1, false, 0),
        ] {
            let mut a = Asm::default();
            a.ins(bits, &[(b'k', 15)], None, &[]);
            let (mut c, mut bus) = core_with(cfg, &a.bytes);
            set(&mut c, Mode::Braf, before);
            run(&mut c, &mut bus, 1);
            assert_eq!(
                c.mode(Mode::Braf),
                bits == BSET_ST1,
                "{bits} over {before}, {:?}",
                cfg.status
            );
            assert_eq!(
                c.tripwires().count(Trip::BrafWrite),
                trips,
                "{bits} over {before}, {:?}",
                cfg.status
            );
        }
        // MOV AR1, mmap(@03h): ST1_55 as it is, then with bit 15 flipped
        for (flip, trips) in [(false, 0), (true, 1)] {
            let mut a = Asm::default();
            a.ins(MOV_SRC_SMEM, &[(b'S', 9), (b'M', 0x03 << 1)], None, &[Qual::Mmap]);
            let (mut c, mut bus) = core_with(cfg, &a.bytes);
            let st1 = c.regs().st[1];
            c.regs_mut().ar[1] = if flip { st1 ^ 0x8000 } else { st1 };
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().st[1] & 0x8000, c.regs().ar[1] & 0x8000, "{:?}", cfg.status);
            assert_eq!(
                c.tripwires().count(Trip::BrafWrite),
                trips,
                "flip {flip}, {:?}",
                cfg.status
            );
        }
    }
}

#[test]
fn an_accumulator_compares_unsigned_on_its_40_bits_with_m40() {
    // p. 5-97: with M40 = 1 (or C54CM = 1) the accumulator compares on 40 bits, unsigned with U, its bits as they are:
    // 3 < 5 and 80 0000 0000h >= 255
    let wide = |c: &mut Lead3<BareBus>, v: u64| {
        set(c, Mode::C54cm, false);
        set(c, Mode::M40, true);
        c.regs_mut().ac[0] = v;
    };
    assert!(
        compare(Config::rev2(), 0, 1, 1, 5, |c| wide(c, 3)).0,
        "AC0 = 3 < 5 unsigned"
    );
    assert!(
        !compare(Config::rev2(), 0, 1, 1, 5, |c| wide(c, 5)).0,
        "AC0 = 5 < 5 unsigned"
    );
    assert!(
        compare(Config::rev2(), 0, 2, 1, 0xFF, |c| wide(c, 0x80_0000_0000)).0,
        "AC0 = 80 0000 0000h >= 255 unsigned"
    );
    assert!(
        !compare(Config::rev2(), 0, 2, 0, 0x7F, |c| wide(c, 0x80_0000_0000)).0,
        "AC0 = 80 0000 0000h >= 127 signed: negative"
    );
}

// ---- the core's other facts, each on a bus that states it ("the reference" is `CoreFacts::REFERENCE`) --------------

/// `MOV #k, mmap(@m)`.
fn mov_k_mmap(m: u8, k: u8) -> Vec<u8> {
    let mut a = Asm::default();
    a.ins(
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', u32::from(m) << 1), (b'K', u32::from(k))],
        None,
        &[Qual::Mmap],
    );
    a.bytes
}

/// `MOV mmap(@m), T0`.
fn mov_mmap_t0(m: u8) -> Vec<u8> {
    let mut a = Asm::default();
    a.ins(
        "1010DDDD MMMMMMMM",
        &[(b'D', 4), (b'M', u32::from(m) << 1)],
        None,
        &[Qual::Mmap],
    );
    a.bytes
}

/// A core on `bus` taking interrupts: both stacks, the vectors at page `0x0100`, INTM clear, vector 5 enabled and its
/// line up, `code` at [`CODE`]. Vector 5's slot holds `slot`; its handler at `0x011000` is `NOP; RETI`.
fn interruptible<B: C55xBus>(mut bus: B, load: impl Fn(&mut B, u32, &[u8]), slot: &[u8], code: &[u8]) -> (Lead3<B>, B) {
    let handler = 0x01_1000u32;
    let mut rec = vec![0x6A, (handler >> 16) as u8, (handler >> 8) as u8, handler as u8];
    rec.extend_from_slice(slot);
    load(&mut bus, 0x01_0000 + 5 * 8, &rec);
    let mut h = one(NOP, &[]);
    h.extend(one(RETI, &[]));
    load(&mut bus, handler, &h);
    load(&mut bus, CODE, code);
    let mut c = Lead3::new(Config::lead3());
    c.force_pc(CODE);
    let r = c.regs_mut();
    (r.sp, r.ssp, r.sp_init, r.ssp_init) = (0x3000, 0x3800, true, true);
    (r.ivpd, r.ivph) = (0x0100, 0x0100);
    r.ier = [1 << 5, 0];
    let _ = c.set_mode(Mode::Intm, false);
    ngfxe_emu_core::Processor::set_irq_inputs(&mut c, ngfxe_cpu_c55x::int_line(5).unwrap());
    (c, bus)
}

#[test]
fn a_core_that_runs_its_vectors_slot_runs_it_after_the_context_save() {
    // the slot's MOV #0Ch, mmap(@ST2_55) runs on entry after the context save, so RETI restores the ST2_55 from before
    // it; a core that ignores the slot leaves ST2_55 alone
    let slot = mov_k_mmap(0x4B, 0x0C);
    let ram = |b: &mut BareBus| b.map_ram("ram", 0, 0x2_0000);
    for executed in [false, true] {
        let mut bare = BareBus::new();
        ram(&mut bare);
        let code = one(NOP, &[]);
        let st2 = |r: &Regs| r.st[2] & 0x0FFF;
        if executed {
            let (mut c, mut bus) = interruptible(Stated::<1>(bare), |b, at, x| b.0.load(at, x), &slot, &code);
            let before = st2(c.regs());
            assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
            assert_eq!(
                c.regs().pc,
                0x01_1001,
                "the entry and the handler's first bundle, one step"
            );
            assert_eq!(st2(c.regs()), 0x0C, "the slot ran on entry");
            ngfxe_emu_core::Processor::set_irq_inputs(&mut c, ngfxe_emu_core::IrqInputs::NONE);
            assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
            assert_eq!(
                st2(c.regs()),
                before,
                "RETI restores the ST2_55 saved before the slot ran"
            );
        } else {
            let (mut c, mut bus) = interruptible(bare, BareBus::load, &slot, &code);
            let before = st2(c.regs());
            assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
            assert_eq!(st2(c.regs()), before, "the reference ignores the slot");
        }
    }
}

#[test]
fn a_core_whose_mmap_reaches_page_0_reads_and_writes_word_7fh() {
    // MOV #5Ah, mmap(@7Fh); MOV mmap(@7Fh), T0: the reference stops at the first, past the MMRs (SPRU374G p. 5-237); a
    // core whose mmap() reaches page 0 writes the data word 0x7F and reads it back
    let mut code = mov_k_mmap(0x7F, 0x5A);
    code.extend(mov_mmap_t0(0x7F));
    let (mut c, mut bus) = core_with(Config::lead3(), &code);
    assert!(matches!(stop_of(&mut c, &mut bus, 4), Stop::Invalid(_)));
    let (c0, bare) = core_with(Config::lead3(), &code);
    let mut bus = Stated::<2>(bare);
    let mut c = Lead3::new(*c0.config());
    c.force_pc(CODE);
    for _ in 0..2 {
        assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    }
    assert_eq!(c.regs().t[0], 0x5A);
    assert_eq!(bus.0.read(0x7F, Origin { pc: 0, lr: 0, mode: 0 }), Ok(0x5A));
}

#[test]
fn a_core_whose_st2_reads_its_high_bits_as_0_reads_back_what_was_written() {
    // MOV #0Ch, mmap(@ST2_55); MOV mmap(@ST2_55), T0: the reference reads the layout's bits 12-14 beside the 0x0C; a
    // core whose ST2_55 reads them as 0 reads 0x000C
    let mut code = mov_k_mmap(0x4B, 0x0C);
    code.extend(mov_mmap_t0(0x4B));
    let (mut c, mut bus) = core_with(Config::lead3(), &code);
    run(&mut c, &mut bus, 2);
    let reference = c.regs().t[0];
    assert_eq!(reference & 0x0FFF, 0x0C);
    let (c0, bare) = core_with(Config::lead3(), &code);
    let mut bus = Stated::<3>(bare);
    let mut c = Lead3::new(*c0.config());
    c.force_pc(CODE);
    for _ in 0..2 {
        assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    }
    assert_eq!(c.regs().t[0], 0x000C, "the reference read 0x{reference:04X}");
}

#[test]
fn a_core_whose_mmrs_stop_below_a_page_reads_memory_in_the_pages_from_it() {
    // MOV *AR0, T0 at word 44h of page 63h (MDP05), then of page 01h: the reference reads the MMR RPTC in both; a core
    // whose MMRs stop below page 60h reads page 63h's memory and page 01h's MMR. MOV *(#k23), T0 at the same word reads
    // as the reference on both cores (the fact's scope, `ngfxe_cpu_c55x::facts`).
    let mov_ar0_t0 = || {
        let mut a = Asm::default();
        a.ins("1010DDDD MMMMMMMM", &[(b'M', ar(0, 0)), (b'D', 4)], None, &[]);
        a.bytes
    };
    let mut code = mov_ar0_t0();
    code.extend(mov_ar0_t0());
    let mut abs = Asm::default();
    abs.ins("1010DDDD MMMMMMMM", &[(b'M', 0x31), (b'D', 4)], Some(0x63_0044), &[]);
    code.extend(abs.bytes);
    let ram = |b: &mut BareBus| {
        b.map_ram("page 63h", 0xC6_0000, 0x1000);
        b.load(0xC6_0088, &[0xBE, 0xEF]);
        b.load(0x02_0088, &[0x12, 0x34]);
    };
    fn at<B: C55xBus>(c: &mut Lead3<B>, page: u8) {
        c.regs_mut().ar[0] = 0x0044;
        c.regs_mut().mdp05 = page;
    }
    let (mut c, mut bus) = core_with(Config::lead3(), &code);
    ram(&mut bus);
    at(&mut c, 0x63);
    run(&mut c, &mut bus, 1);
    let rptc = c.regs().t[0];
    assert_ne!(rptc, 0xBEEF, "the reference reads RPTC in page 63h");
    at(&mut c, 0x01);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().t[0], rptc, "and in page 01h");
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().t[0], rptc, "and by the absolute operand");
    let (c0, mut bare) = core_with(Config::lead3(), &code);
    ram(&mut bare);
    let mut bus = Stated::<4>(bare);
    let mut c = Lead3::new(*c0.config());
    c.force_pc(CODE);
    at(&mut c, 0x63);
    assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    assert_eq!(c.regs().t[0], 0xBEEF, "page 63h's memory");
    at(&mut c, 0x01);
    assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    assert_eq!(c.regs().t[0], rptc, "page 01h's MMR");
    assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    assert_eq!(c.regs().t[0], rptc, "the absolute operand: the reference's reading");
}

/// The requests a core of `bus` takes for vector 5 when its line falls and rises again between two bundles, after the
/// first request's handler has begun: the entries over the next 12 steps.
fn requests_of_two_edges<B: C55xBus>(bus: B, load: impl Fn(&mut B, u32, &[u8])) -> u32 {
    use ngfxe_emu_core::{IrqInputs, Processor};
    let line = ngfxe_cpu_c55x::int_line(5).unwrap();
    let (mut c, mut bus) = interruptible(bus, load, &[0x20; 4], &[0x20; 16]);
    let mut entries = 0;
    for step in 0..12 {
        // the handler's first bundle ran at step 0: its acknowledge drops the line, and the source's next event raises
        // it before the core's next bundle
        if step == 1 {
            c.set_irq_inputs(IrqInputs::NONE);
            c.set_irq_inputs(line);
        }
        assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
        entries += u32::from(c.regs().pc == 0x01_1001);
    }
    // the line still high makes no request of its own
    assert_eq!(c.regs().ifr[0], 0);
    entries
}

#[test]
fn a_line_that_falls_and_rises_between_two_bundles_is_a_second_request() {
    let mut bare = BareBus::new();
    bare.map_ram("ram", 0, 0x2_0000);
    assert_eq!(requests_of_two_edges(Stated::<5>(bare), |b, at, x| b.0.load(at, x)), 2);
    // the reference looks at a boundary only, and loses it (`ngfxe_cpu_c55x::facts::LineFall`)
    let mut bare = BareBus::new();
    bare.map_ram("ram", 0, 0x2_0000);
    assert_eq!(requests_of_two_edges(bare, BareBus::load), 1);
}

/// A flag software cleared while its line stays high (a store to `IFR0` that names it) is a request lost: the line
/// makes no edge any more. The source that asks again, its line high still, moves the line's strobe
/// (`ngfxe_cpu_c55x::strobe`), and that is a request; a strobe that stays, on or off, is none.
#[test]
fn a_line_still_high_whose_strobe_moves_is_a_request() {
    use ngfxe_emu_core::{IrqInputs, Processor};
    let line = ngfxe_cpu_c55x::int_line(5).unwrap();
    let strobed = IrqInputs(line.0 | ngfxe_cpu_c55x::strobe(line).0);
    let mut bare = BareBus::new();
    bare.map_ram("ram", 0, 0x2_0000);
    let (mut c, mut bus) = interruptible(Stated::<5>(bare), |b, at, x| b.0.load(at, x), &[0x20; 4], &[0x20; 64]);
    let _ = c.set_mode(Mode::Intm, true);
    let mut flag_after = |c: &mut Lead3<Stated<5>>, lines| {
        c.set_irq_inputs(lines);
        assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
        c.regs().ifr[0]
    };
    assert_eq!(flag_after(&mut c, line), 1 << 5, "the line's rise");
    c.regs_mut().ifr[0] = 0;
    assert_eq!(flag_after(&mut c, line), 0, "the line high still, its flag cleared");
    for (lines, name) in [(strobed, "on"), (line, "off")] {
        assert_eq!(flag_after(&mut c, lines), 1 << 5, "its strobe {name}");
        c.regs_mut().ifr[0] = 0;
        assert_eq!(flag_after(&mut c, lines), 0, "its strobe {name} still");
    }
    // moved twice before the core's next bundle
    c.set_irq_inputs(strobed);
    assert_eq!(flag_after(&mut c, line), 1 << 5, "its strobe there and back");
    // a fall and a rise with the strobe as it was
    c.regs_mut().ifr[0] = 0;
    c.set_irq_inputs(IrqInputs::NONE);
    assert_eq!(flag_after(&mut c, line), 1 << 5, "its fall and rise");
}
