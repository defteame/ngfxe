// SPDX-License-Identifier: MPL-2.0

//! Interrupts, hand-derived from SPRU371F §2.8, §2.10.2.8, §4.4, chapter 5 and SPRU374G pp. 5-156, 5-157, 5-373, 5-381,
//! 5-505: the vectors, the saved context and `RETI`, acceptance and Table 5-2's priorities, the pre-2.2 INTM window and
//! its knob, a firmware-shaped critical section, `IDLE` and ICR, `INTR`/`TRAP`/`RESET`, `XCC`, and the MPNMC tripwire.

mod support;

use ngfxe_cpu_c55x::unit::p::PRIORITY;
use ngfxe_cpu_c55x::{BareBus, Config, IntmWindow, Lead3, Mode, NMI_LINE, StackMode, Step, Trip, vector_address};
use ngfxe_emu_core::{IrqInputs, Processor, RunExit, RunOn, Time};
use ngfxe_isa_c55x::table::Qual;
use support::p_unit::{self, HANDLERS, SP0, SSP0, VEC_PAGE, at, handler, lower, raise, ready, set, vector};
use support::{Asm, CODE, PORT16, core_with, run};

const NOP: &str = "0010000E";
const RETI: &str = "0100100E xxxxx101";
const BSET: [&str; 4] = [
    "0100011E kkkk0001",
    "0100011E kkkk0011",
    "0100011E kkkk0101",
    "0100011E kkkk0111",
];
const BCLR: [&str; 4] = [
    "0100011E kkkk0000",
    "0100011E kkkk0010",
    "0100011E kkkk0100",
    "0100011E kkkk0110",
];

/// Handlers of `NOP; RETI` for every vector: a step that takes an interrupt ends one past the handler's start.
fn nop_handlers(bus: &mut BareBus) {
    let mut a = Asm::default();
    a.ins(NOP, &[], None, &[]);
    a.ins(RETI, &[], None, &[]);
    for n in 0..32u8 {
        bus.load(handler(n), &a.bytes);
    }
}

/// A core on `code`, interrupts takeable ([`ready`]), handlers `NOP; RETI`.
fn armed(cfg: Config, code: &[u8]) -> (Lead3<BareBus>, BareBus) {
    let (mut c, mut bus) = core_with(cfg, code);
    ready(&mut c, &mut bus);
    nop_handlers(&mut bus);
    (c, bus)
}

/// The vector whose handler the last step entered, if it entered one.
fn entered(c: &Lead3<BareBus>) -> Option<u8> {
    let pc = c.regs().pc;
    ((HANDLERS..HANDLERS + 32 * 0x40).contains(&pc) && (pc - HANDLERS) % 0x40 == 1)
        .then(|| ((pc - HANDLERS) / 0x40) as u8)
}

fn nops(n: usize) -> Vec<u8> {
    let mut a = Asm::default();
    for _ in 0..n {
        a.ins(NOP, &[], None, &[]);
    }
    a.bytes
}

#[test]
fn the_32_vectors_through_ivpd_and_ivph() {
    // Table 2-12: vectors 16-23 at IVPH, the others at IVPD; bytes 1-3 the handler
    let (mut c, mut bus) = armed(Config::lead3(), &nops(64));
    c.regs_mut().ivph = 0x0180;
    for n in 0..32u8 {
        vector(&mut bus, 0x0180, n, handler(n) + 0x20);
        bus.load(handler(n) + 0x20, &{
            let mut a = Asm::default();
            a.ins(NOP, &[], None, &[]);
            a.ins(RETI, &[], None, &[]);
            a.bytes
        });
    }
    for n in (1..=26u8).filter(|&n| n != 1) {
        raise(&mut c, n);
        run(&mut c, &mut bus, 1);
        lower(&mut c);
        let want = if (16..=23).contains(&n) {
            handler(n) + 0x21
        } else {
            handler(n) + 1
        };
        assert_eq!(c.regs().pc, want, "vector {n}");
        run(&mut c, &mut bus, 1); // RETI
    }
    assert_eq!(vector_address(0x4201, 0x4202, 14), 0x42_0170);
    assert_eq!(vector_address(0x4201, 0x4202, 20), 0x42_02A0);
}

/// `RPT #5; NOP` then NOPs: a single repeat for an interrupt to save.
fn repeat_program() -> Vec<u8> {
    let mut a = Asm::default();
    a.ins("0100110E kkkkkkkk", &[(b'k', 5)], None, &[]);
    a.ins(NOP, &[], None, &[]);
    a.bytes.extend_from_slice(&nops(8));
    a.bytes
}

#[test]
fn the_context_image_of_each_stack_configuration_and_reti() {
    for mode in [StackMode::Single32, StackMode::DualSlow, StackMode::DualFast] {
        let (mut c, mut bus) = armed(Config::lead3(), &repeat_program());
        // a handler that changes what RETI must restore: an ST0_55 flag, an ST1_55 bit, DP
        let mut h = Asm::default();
        let (r0, b0) = at(&c, Mode::Tc2);
        h.ins(BSET[usize::from(r0)], &[(b'k', u32::from(b0))], None, &[]);
        let (r1, b1) = at(&c, Mode::Sxmd);
        h.ins(BCLR[usize::from(r1)], &[(b'k', u32::from(b1))], None, &[]);
        h.ins("01111000 kkkkkkkk kkkkkkkk xxx0000x", &[(b'k', 0x1234)], None, &[]); // MOV #1234h, DP
        h.ins(RETI, &[], None, &[]);
        bus.load(handler(5), &h.bytes);
        let r = c.regs_mut();
        r.stack = mode;
        r.reta = 0x44_5566;
        r.cfct = 0x07;
        r.dbstat = 0xBEEF;
        r.dp = 0xA980; // ST0_55's DP field: 153h
        set(&mut c, Mode::Tc2, false);
        set(&mut c, Mode::Sxmd, true);
        run(&mut c, &mut bus, 3); // RPT, two iterations: RPTC 3, four runs left
        let before = *c.regs();
        let (st0, st1, st2) = (before.status(0), before.status(1), before.status(2));
        let ret = before.pc;
        raise(&mut c, 5);
        run(&mut c, &mut bus, 1);
        lower(&mut c);
        let r = *c.regs();
        let w = |a: u16| bus.word(u32::from(a)).unwrap();
        // §4.4.2/§4.4.4: ST2_55 and ST0_55(15-9) first, then ST1_55 and DBSTAT, then the return, each pair at once
        assert_eq!((r.sp, r.ssp), (SP0 - 3, SSP0 - 3), "{mode:?}");
        assert_eq!((w(SP0 - 1), w(SSP0 - 1)), (st2, st0 & 0xFE00), "{mode:?}: DP not saved");
        assert_eq!((w(SP0 - 2), w(SSP0 - 2)), (st1, 0xBEEF), "{mode:?}");
        match mode {
            StackMode::DualFast => {
                assert_eq!(
                    (w(SP0 - 3), w(SSP0 - 3)),
                    (0x5566, 0x0744),
                    "{mode:?}: RETA and CFCT saved"
                );
                assert_eq!(
                    (r.reta, r.cfct),
                    (ret, 0x80),
                    "{mode:?}: the return and the loop context kept"
                );
            }
            _ => assert_eq!(
                (w(SP0 - 3), w(SSP0 - 3)),
                (ret as u16, 0x8000 | (ret >> 16) as u16),
                "{mode:?}"
            ),
        }
        // the fresh context (Table 5-3): INTM, DBGM set, EALLOW clear, no loop, the flag acknowledged
        assert!(
            c.mode(Mode::Intm) && c.mode(Mode::Dbgm) && !c.mode(Mode::Eallow),
            "{mode:?}"
        );
        assert_eq!((r.loop_ctx, r.ifr[0] & 1 << 5), (0, 0), "{mode:?}");
        // the handler's other three bundles, RETI last: everything back but DP; the repeat goes on
        run(&mut c, &mut bus, 3);
        let r = *c.regs();
        assert_eq!((r.pc, r.loop_ctx, r.rptc), (ret, 0x80, 3), "{mode:?}");
        assert_eq!(
            (r.status(1), r.status(2), r.st[0]),
            (st1, st2, st0 & 0xFE00),
            "{mode:?}"
        );
        assert_eq!(
            (r.dp, r.dbstat, r.sp, r.ssp),
            (0x1234, 0xBEEF, SP0, SSP0),
            "{mode:?}: DP stays as the handler left it"
        );
        if mode == StackMode::DualFast {
            assert_eq!((r.reta, r.cfct), (0x44_5566, 0x07));
        }
        assert!(!c.mode(Mode::Intm), "{mode:?}: INTM back to 0");
        let end = c.regs().pc + 1 + 8;
        p_unit::until(&mut c, &mut bus, end, 20);
    }
}

#[test]
fn acceptance_needs_the_stack_pointers_intm_and_ier() {
    // after a hardware reset nothing is taken until SP and SSP are both written (§5.1 note 2), not even NMI
    let mut a = Asm::default();
    a.ins("01111000 kkkkkkkk kkkkkkkk xxx1000x", &[(b'k', 0x3000)], None, &[]); // MOV #3000h, SP
    a.ins("01111000 kkkkkkkk kkkkkkkk xxx0001x", &[(b'k', 0x3800)], None, &[]); // MOV #3800h, SSP
    a.bytes.extend_from_slice(&nops(8));
    let (mut c, mut bus) = armed(Config::lead3(), &a.bytes);
    c.regs_mut().sp_init = false;
    c.regs_mut().ssp_init = false;
    c.set_irq_inputs(IrqInputs(NMI_LINE.0 | 1 << 5));
    run(&mut c, &mut bus, 2);
    assert_eq!(entered(&c), None, "SP written, SSP not");
    run(&mut c, &mut bus, 1);
    assert_eq!(entered(&c), Some(1), "both written: NMI first");
    run(&mut c, &mut bus, 2);
    assert_eq!(entered(&c), Some(5), "then INT5");
    // an NMI alone, raised while the gate is shut, is taken as it opens, the lines unchanged and IFR empty
    let (mut c, mut bus) = armed(Config::lead3(), &a.bytes);
    c.regs_mut().sp_init = false;
    c.regs_mut().ssp_init = false;
    c.set_irq_inputs(NMI_LINE);
    run(&mut c, &mut bus, 2);
    assert_eq!(entered(&c), None, "an NMI alone: SP written, SSP not");
    run(&mut c, &mut bus, 1);
    assert_eq!(entered(&c), Some(1), "an NMI alone: both written");
    // INTM = 1 holds a maskable request, which stays in IFR; NMI ignores INTM and IER
    let (mut c, mut bus) = armed(Config::lead3(), &nops(16));
    set(&mut c, Mode::Intm, true);
    raise(&mut c, 7);
    run(&mut c, &mut bus, 3);
    assert_eq!((entered(&c), c.regs().ifr[0]), (None, 1 << 7));
    c.set_irq_inputs(IrqInputs(NMI_LINE.0 | 1 << 7));
    c.regs_mut().ier = [0, 0];
    run(&mut c, &mut bus, 1);
    assert_eq!(entered(&c), Some(1));
    // IER: a disabled request waits in IFR until enabled; DBIER does not matter
    let (mut c, mut bus) = armed(Config::lead3(), &nops(16));
    c.regs_mut().ier[0] &= !(1 << 9);
    c.regs_mut().dbier = [0xFFFC, 0x07FF];
    raise(&mut c, 9);
    run(&mut c, &mut bus, 2);
    assert_eq!(entered(&c), None);
    c.regs_mut().ier[0] |= 1 << 9;
    run(&mut c, &mut bus, 1);
    assert_eq!(entered(&c), Some(9));
}

#[test]
fn priorities_follow_table_5_2() {
    let (mut c, mut bus) = armed(Config::lead3(), &nops(200));
    let all = (2..=26u64).fold(NMI_LINE.0, |m, n| m | 1 << n);
    c.set_irq_inputs(IrqInputs(all));
    let mut order = Vec::new();
    for _ in 0..26 {
        run(&mut c, &mut bus, 1);
        order.push(entered(&c).unwrap());
        run(&mut c, &mut bus, 1); // RETI
    }
    let mut want = vec![1u8];
    want.extend_from_slice(&PRIORITY);
    assert_eq!(order, want);
}

/// `BSET INTM; <pad>; NOP; NOP; BCLR INTM` and eight `NOP`s, INTM at `intm` (register, bit), the pad four NOPs or
/// `RPT #2; NOP`: (the code, the index of the BCLR among the instructions run).
fn window_program(intm: (u8, u8), rpt_pad: bool) -> (Vec<u8>, usize) {
    let mut a = Asm::default();
    a.ins(BSET[usize::from(intm.0)], &[(b'k', u32::from(intm.1))], None, &[]);
    if rpt_pad {
        a.ins("0100110E kkkkkkkk", &[(b'k', 2)], None, &[]);
        a.ins(NOP, &[], None, &[]);
    } else {
        a.bytes.extend_from_slice(&nops(4));
    }
    a.bytes.extend_from_slice(&nops(2));
    a.ins(BCLR[usize::from(intm.0)], &[(b'k', u32::from(intm.1))], None, &[]);
    a.bytes.extend_from_slice(&nops(8));
    (a.bytes, 7)
}

/// Raises INT5 at boundary `i` of the window program: (the boundary it is taken at, the tripwire's count).
fn take_at(cfg: Config, rpt_pad: bool, i: usize) -> (usize, u64) {
    let (probe, _) = core_with(cfg, &[]);
    let intm = at(&probe, Mode::Intm);
    let (code, _) = window_program(intm, rpt_pad);
    let (mut c, mut bus) = armed(cfg, &code);
    for _ in 0..i {
        assert_eq!(c.step(&mut bus), Step::Ran);
    }
    raise(&mut c, 5);
    let mut b = i;
    loop {
        assert_eq!(c.step(&mut bus), Step::Ran);
        if entered(&c).is_some() {
            return (b, c.tripwires().count(Trip::IntmWindow));
        }
        b += 1;
        assert!(b < 16, "never taken");
    }
}

#[test]
fn the_pre_2_2_window_and_its_knob() {
    let pre = Config::lead3();
    let rev = Config {
        intm: IntmWindow::Rev22,
        ..Config::lead3()
    };
    assert_eq!(pre.intm, IntmWindow::Pre22, "the default knob");
    for rpt_pad in [false, true] {
        // boundary 0: INTM still 0. 1-5: the window (SPRU371F §2.10.2.8's "any of the 5 instructions following"):
        // taken and counted. 6-7: the body; 8-12: the five after the BCLR (7), whose clear reaches acceptance at the
        // sixth: held until 13
        for i in 0..=14 {
            let (b, trips) = take_at(pre, rpt_pad, i);
            let want = match i {
                1..=5 => (i, 1),
                6..=12 => (13, 0),
                _ => (i, 0),
            };
            assert_eq!((b, trips), want, "pre-2.2, RPT pad {rpt_pad}: raised at {i}");
            // revision 2.2: nothing until the clear arrives; the tripwire counts what the window would have let in,
            // once
            let (b, trips) = take_at(rev, rpt_pad, i);
            let want = match i {
                1..=5 => (13, 1),
                6..=12 => (13, 0),
                _ => (i, 0),
            };
            assert_eq!((b, trips), want, "revision 2.2, RPT pad {rpt_pad}: raised at {i}");
        }
    }
}

/// A critical section shaped like the firmware's (the INTM set followed by four NOPs): the body tests a bit and
/// branches forward inside the section, calls a subroutine, then clears INTM.
fn critical_section() -> (Vec<u8>, u32, u32) {
    let mut a = Asm::default();
    a.ins(BSET[1], &[(b'k', 10)], None, &[]); // BSET #10, ST1_55: the Lead3's INTM
    a.bytes.extend_from_slice(&nops(4));
    // BTST #0, *AR1, TC1 (the firmware's most common first body instruction after the pad)
    a.ins("11011100 MMMMMMMM kkkkxx00", &[(b'M', 0x21), (b'k', 0)], None, &[]);
    a.ins("0000010E xCCCCCCC LLLLLLLL", &[(b'C', 0x64), (b'L', 2)], None, &[]); // BCC +2, TC1
    a.ins("0011110E kkkkDDDD", &[(b'k', 1), (b'D', 10)], None, &[]); // MOV #1, AR2 (skipped when TC1)
    a.ins("0000100E LLLLLLLL LLLLLLLL", &[(b'L', 6)], None, &[]); // CALL sub, past the clear and the tail
    let clear = a.here(CODE);
    a.ins(BCLR[1], &[(b'k', 10)], None, &[]);
    a.bytes.extend_from_slice(&nops(4)); // the tail
    let sub = a.here(CODE);
    assert_eq!(sub, clear + 2 + 4);
    a.ins("0011110E kkkkDDDD", &[(b'k', 2), (b'D', 11)], None, &[]); // sub: MOV #2, AR3
    a.ins("0100100E xxxxx100", &[], None, &[]); // RET
    (a.bytes, clear, sub)
}

#[test]
fn an_interrupt_raised_inside_a_critical_section_waits_for_its_clear() {
    let (code, clear, _) = critical_section();
    for tc1 in [false, true] {
        // the boundaries the section runs, from the BSET to the BCLR
        let (mut c, mut bus) = armed(Config::lead3(), &code);
        assert_eq!(at(&c, Mode::Intm), (1, 10), "the Lead3's INTM");
        set(&mut c, Mode::Tc1, false);
        bus.load(0x2000 * 2, &[0, u8::from(tc1)]);
        c.regs_mut().ar[1] = 0x2000;
        let mut pcs = vec![c.regs().pc];
        while c.regs().pc != clear {
            run(&mut c, &mut bus, 1);
            pcs.push(c.regs().pc);
        }
        let clear_at = pcs.len() - 1;
        for (i, &pc_i) in pcs.iter().enumerate() {
            let (mut c, mut bus) = armed(Config::lead3(), &code);
            set(&mut c, Mode::Tc1, false);
            bus.load(0x2000 * 2, &[0, u8::from(tc1)]);
            c.regs_mut().ar[1] = 0x2000;
            for _ in 0..i {
                run(&mut c, &mut bus, 1);
            }
            raise(&mut c, 5);
            let mut b = i;
            let taken_at = loop {
                run(&mut c, &mut bus, 1);
                if entered(&c).is_some() {
                    break b;
                }
                b += 1;
            };
            match i {
                0 => assert_eq!(taken_at, 0, "before the set"),
                // the five boundaries the pre-2.2 window leaves open: the pad's four NOPs and the body's first
                1..=5 => assert_eq!(taken_at, i, "in the window the pad covers"),
                // the clear reaches acceptance at the sixth boundary after it: the tail's four NOPs and the
                // subroutine's first instruction run first
                _ => assert_eq!(
                    taken_at,
                    clear_at + 6,
                    "TC1 {tc1}: raised at boundary {i} (pc {:06X}) inside the section: taken only after its clear",
                    pc_i
                ),
            }
        }
    }
}

#[test]
fn idle_and_its_domains() {
    // MOV #icr, port(#1); IDLE; MOV #1, AR1
    let prog = |icr: u32| {
        let mut a = Asm::default();
        a.ins(
            "11100110 MMMMMMMM KKKKKKKK",
            &[(b'M', PORT16), (b'K', icr)],
            Some(1),
            &[],
        );
        a.ins("01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None, &[]);
        a.ins("0011110E kkkkDDDD", &[(b'k', 1), (b'D', 9)], None, &[]);
        a.bytes.extend_from_slice(&nops(4));
        a.bytes
    };
    // ICR = 0 with no interrupt enabled and INTM = 1: IDLE does not stop the core
    let (mut c, mut bus) = core_with(Config::lead3(), &prog(0));
    run(&mut c, &mut bus, 3);
    assert_eq!(c.regs().ar[1], 1);
    assert_eq!(bus.ports()[&1].reads, 1, "IDLE read ICR");
    // ICR's CPU domain (bit 0): the core idles, the run is gated
    let (mut c, mut bus) = armed(Config::lead3(), &prog(1));
    run(&mut c, &mut bus, 2);
    assert!(c.regs().idle);
    assert_eq!(c.step(&mut bus), Step::Idle);
    assert_eq!(c.run(&mut bus, Time::NEVER), RunExit::Gated);
    // a request IER does not enable leaves it idle; an enabled one wakes it and is taken; RETI comes back after IDLE
    c.regs_mut().ier[0] &= !(1 << 6);
    raise(&mut c, 6);
    assert_eq!(c.step(&mut bus), Step::Idle);
    raise(&mut c, 5);
    run(&mut c, &mut bus, 1);
    assert_eq!(entered(&c), Some(5));
    lower(&mut c);
    run(&mut c, &mut bus, 2);
    assert_eq!((c.regs().ar[1], c.regs().idle), (1, false));
    // with INTM = 1 an enabled request wakes it without being taken, and stays pending
    let (mut c, mut bus) = armed(Config::lead3(), &prog(1));
    set(&mut c, Mode::Intm, true);
    run(&mut c, &mut bus, 2);
    assert_eq!(c.step(&mut bus), Step::Idle);
    raise(&mut c, 5);
    run(&mut c, &mut bus, 1);
    assert_eq!(
        (c.regs().ar[1], entered(&c), c.regs().ifr[0] & 1 << 5),
        (1, None, 1 << 5)
    );
    // an NMI wakes it and is taken
    let (mut c, mut bus) = armed(Config::lead3(), &prog(0x1F));
    run(&mut c, &mut bus, 2);
    assert_eq!(c.step(&mut bus), Step::Idle);
    c.set_irq_inputs(NMI_LINE);
    run(&mut c, &mut bus, 1);
    assert_eq!(entered(&c), Some(1));
    // the manuals' machine: IDLE "forces the program being executed to wait until an interrupt or a reset occurs", ICR
    // choosing only the power-down mode (SPRU374G p. 5-156): with ICR = 0 it waits
    let (mut c, mut bus) = armed(Config::rev2(), &prog(0));
    run(&mut c, &mut bus, 2);
    assert!(c.regs().idle);
    assert_eq!(c.step(&mut bus), Step::Idle);
}

#[test]
fn the_idle_handshake_as_the_firmware_does_it() {
    // ICR's CPU domain on; BSET #1 and #0, ST3_55; wait for MMR 37h's acknowledgement (ST3_55 bits 0-1); IDLE; BCLR
    // both; wait for it to drop
    let mut a = Asm::default();
    a.ins("11100110 MMMMMMMM KKKKKKKK", &[(b'M', PORT16), (b'K', 1)], Some(1), &[]); // MOV #1, port(#1)
    a.ins(BSET[3], &[(b'k', 1)], None, &[]);
    a.ins(BSET[3], &[(b'k', 0)], None, &[]);
    let poll = a.here(CODE);
    a.ins(
        "11011100 MMMMMMMM kkkkxx00",
        &[(b'M', 0x37 << 1), (b'k', 1)],
        None,
        &[Qual::Mmap],
    ); // BTST #1, 37h, TC1
    let back = (poll.wrapping_sub(a.here(CODE) + 3)) & 0xFF;
    a.ins("0000010E xCCCCCCC LLLLLLLL", &[(b'C', 0x74), (b'L', back)], None, &[]); // BCC poll, !TC1
    a.ins("01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None, &[]);
    a.ins(BCLR[3], &[(b'k', 1)], None, &[]);
    a.ins(BCLR[3], &[(b'k', 0)], None, &[]);
    let poll2 = a.here(CODE);
    a.ins(
        "11011100 MMMMMMMM kkkkxx00",
        &[(b'M', 0x37 << 1), (b'k', 0)],
        None,
        &[Qual::Mmap],
    ); // BTST #0, 37h, TC1
    let back2 = (poll2.wrapping_sub(a.here(CODE) + 3)) & 0xFF;
    a.ins("0000010E xCCCCCCC LLLLLLLL", &[(b'C', 0x64), (b'L', back2)], None, &[]); // BCC poll2, TC1
    let done = a.here(CODE);
    a.bytes.extend_from_slice(&nops(2));
    let (mut c, mut bus) = armed(Config::lead3(), &a.bytes);
    let mut n = 0;
    while !c.regs().idle {
        run(&mut c, &mut bus, 1);
        n += 1;
        assert!(n < 10);
    }
    assert_eq!(
        (n, c.regs().st[3] & 3),
        (6, 3),
        "idle once the request was acknowledged"
    );
    assert_eq!(c.step(&mut bus), Step::Idle);
    raise(&mut c, 5);
    p_unit::until(&mut c, &mut bus, done, 20);
    assert_eq!(
        c.regs().st[3] & 3,
        0,
        "the requests cleared and their acknowledgement seen"
    );
}

#[test]
fn a_software_reset_keeps_the_tripwires_memory_as_it_keeps_brc_and_mpnmc() {
    // RESET (p. 5-373) leaves BRC0/BRC1 and ST3_55's MPNMC, so `Regs::software_reset` keeps the tripwires' memory of
    // them: unchanged for 50 instructions, 51 after it
    for cfg in [Config::lead3(), Config::rev2()] {
        let mut a = Asm::default();
        a.ins("10010100 xxxxxxxx", &[], None, &[]);
        let (mut c, mut bus) = armed(cfg, &a.bytes);
        bus.load(u32::from(VEC_PAGE) << 8, &[0x1A, 0x00, 0x18, 0x00]);
        set(&mut c, Mode::Intm, true);
        set(&mut c, Mode::Mpnmc, true);
        let r = c.regs_mut();
        r.brc = [5, 0];
        (r.flow.brc_seen, r.flow.brc_age) = ([5, 0], [50, 50]);
        (r.flow.mpnmc_seen, r.flow.mpnmc_age, r.flow.mpnmc_mmr) = (true, 50, true);
        run(&mut c, &mut bus, 1);
        let f = c.regs().flow;
        assert_eq!(c.regs().pc, 0x1800, "{:?}", cfg.status);
        assert_eq!((f.brc_seen, f.brc_age), ([5, 0], [51, 51]), "{:?}", cfg.status);
        assert_eq!(
            (f.mpnmc_seen, f.mpnmc_age, f.mpnmc_mmr),
            (true, 51, true),
            "{:?}",
            cfg.status
        );
    }
}

#[test]
fn intr_trap_and_reset() {
    // INTR #5: the context save, INTM set, IFR untouched, back after the INTR on RETI (p. 5-157), 3 cycles
    let mut a = Asm::default();
    a.ins("10010101 0xxkkkkk", &[(b'k', 5)], None, &[]);
    let back = a.here(CODE);
    a.bytes.extend_from_slice(&nops(4));
    let (mut c, mut bus) = armed(Config::lead3(), &a.bytes);
    c.regs_mut().ifr[0] = 0;
    c.regs_mut().ier = [0, 0];
    run(&mut c, &mut bus, 1);
    assert_eq!((c.regs().pc, c.cycles(), c.regs().sp), (handler(5), 3, SP0 - 3));
    assert!(c.mode(Mode::Intm));
    run(&mut c, &mut bus, 2);
    assert_eq!((c.regs().pc, c.mode(Mode::Intm), c.regs().sp), (back, false, SP0));
    // TRAP #5 leaves INTM (p. 5-505); INTR works whatever INTM is; INTR #20 goes through IVPH
    for (bits, k, intm, want_intm) in [
        ("10010101 1xxkkkkk", 5u32, false, false),
        ("10010101 0xxkkkkk", 5, true, true),
        ("10010101 0xxkkkkk", 20, false, true),
    ] {
        let mut a = Asm::default();
        a.ins(bits, &[(b'k', k)], None, &[]);
        let (mut c, mut bus) = armed(Config::lead3(), &a.bytes);
        c.regs_mut().ivph = 0x0180;
        vector(&mut bus, 0x0180, 20, handler(20) + 0x20);
        set(&mut c, Mode::Intm, intm);
        run(&mut c, &mut bus, 1);
        let want = if k == 20 { handler(20) + 0x20 } else { handler(5) };
        assert_eq!((c.regs().pc, c.mode(Mode::Intm)), (want, want_intm), "{bits} #{k}");
    }
    // RESET (p. 5-373): IFR0/1 and ST0_55-ST2_55 to their reset values, ST0_55's DP field (DP(15-7)) with them, and
    // T2 through ASM where the layout has the field (revision 2; the Lead3 has no ASM, L3-ST1-LAYOUT); IVPD kept;
    // vector 0's record chooses the stack configuration and the handler again (SPRU371F §5.5.2, Table 5-6)
    for (cfg, t2) in [(Config::lead3(), 3u16), (Config::rev2(), 0)] {
        let mut a = Asm::default();
        a.ins("10010100 xxxxxxxx", &[], None, &[]);
        let (mut c, mut bus) = armed(cfg, &a.bytes);
        bus.load(u32::from(VEC_PAGE) << 8, &[0x1A, 0x00, 0x18, 0x00]);
        let r = c.regs_mut();
        r.ifr = [0x0020, 0x0001];
        r.t = [1, 2, 3, 4];
        r.st[1] = 0;
        r.st[2] = 0;
        r.dp = 0xABCD;
        r.ier = [0x1234 & 0xFFFC, 0x0055];
        r.loop_ctx = 0;
        set(&mut c, Mode::Intm, true); // the pending requests stay pending until the reset clears them
        run(&mut c, &mut bus, 1);
        let r = c.regs();
        let lay = c.config().status;
        assert_eq!((r.pc, r.stack, r.ivpd), (0x1800, StackMode::DualSlow, VEC_PAGE));
        assert_eq!(
            (r.ifr, r.t, r.ier, r.dp),
            ([0, 0], [1, 2, t2, 4], [0x1234 & 0xFFFC, 0x0055], 0x004D),
            "{lay:?}"
        );
        for i in 0..3u8 {
            assert_eq!(r.status(i), ngfxe_cpu_c55x::status::reset_value(lay, i), "ST{i}_55");
        }
        assert!(c.mode(Mode::Intm));
    }
}

#[test]
fn no_interrupt_comes_between_an_xcc_and_its_instruction() {
    // XCC TC1; MOV #1, AR1; NOP...: INT5 raised at the boundary between them is taken after the MOV
    let mut a = Asm::default();
    a.ins("10010110 0CCCCCCC", &[(b'C', 0x64)], None, &[]);
    a.ins("0011110E kkkkDDDD", &[(b'k', 1), (b'D', 9)], None, &[]);
    let after = a.here(CODE);
    a.bytes.extend_from_slice(&nops(4));
    let (mut c, mut bus) = armed(Config::lead3(), &a.bytes);
    set(&mut c, Mode::Tc1, true);
    run(&mut c, &mut bus, 1);
    raise(&mut c, 5);
    run(&mut c, &mut bus, 1);
    assert_eq!((entered(&c), c.regs().ar[1]), (None, 1), "the MOV ran first");
    run(&mut c, &mut bus, 1);
    assert_eq!(entered(&c), Some(5));
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, after);
}

#[test]
fn no_interrupt_comes_between_a_9f_pair_and_the_bundle_it_decides_for() {
    // MOV #2, AR2 || XCC TC1 (9Fh); MOV #1, AR1; NOP...: INT5 raised at the boundary after the pair is taken after the
    // MOV, as after a standalone XCC (L3-XCC-9F)
    let mut a = Asm::default();
    a.ins("0011110E kkkkDDDD", &[(b'k', 2), (b'D', 10)], None, &[]);
    a.ins("10011111 0CCCCCCC", &[(b'C', 0x64)], None, &[]);
    a.ins("0011110E kkkkDDDD", &[(b'k', 1), (b'D', 9)], None, &[]);
    let after = a.here(CODE);
    a.bytes.extend_from_slice(&nops(4));
    let (mut c, mut bus) = armed(Config::lead3(), &a.bytes);
    set(&mut c, Mode::Tc1, true);
    run(&mut c, &mut bus, 1);
    raise(&mut c, 5);
    run(&mut c, &mut bus, 1);
    assert_eq!((entered(&c), c.regs().ar[1]), (None, 1), "the MOV ran first");
    run(&mut c, &mut bus, 1);
    assert_eq!(entered(&c), Some(5));
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().pc, after);
}

#[test]
fn an_mpnmc_update_too_close_to_a_branch_trips() {
    // SPRU371F Tables 2-14/2-15: after BSET/BCLR MPNMC, 4 instructions before a category-I branch; after a write to
    // ST3_55's MMR, 5 before category I and 1 before category II (a slow return); category III needs none
    let (probe, _) = core_with(Config::lead3(), &[]);
    let (reg, bit) = at(&probe, Mode::Mpnmc);
    assert_eq!(reg, 3);
    let case = |mmr: bool, gap: usize, branch: &str| -> u64 {
        let mut a = Asm::default();
        if mmr {
            // MOV #k, mmap(@ST3_55) at its C55x address 04h: MPNMC set, the other bits as they were
            a.ins(
                "11100110 MMMMMMMM KKKKKKKK",
                &[(b'M', 0x04 << 1), (b'K', 1 << bit)],
                None,
                &[Qual::Mmap],
            );
        } else {
            a.ins(BSET[3], &[(b'k', u32::from(bit))], None, &[]);
        }
        a.bytes.extend_from_slice(&nops(gap));
        match branch {
            "B" => {
                a.ins("0000011E LLLLLLLL LLLLLLLL", &[(b'L', 0)], None, &[]);
            }
            "RET" => {
                a.ins("0100100E xxxxx100", &[], None, &[]);
            }
            _ => {
                a.ins("10010001 xxxxxxss", &[(b's', 0)], None, &[]); // B AC0
            }
        }
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        c.regs_mut().st[3] &= !(1 << bit);
        c.regs_mut().sp = 0x2FFF;
        c.regs_mut().ssp = 0x37FF;
        c.regs_mut().ac[0] = u64::from(CODE);
        run(&mut c, &mut bus, gap + 2);
        c.tripwires().count(Trip::MpnmcBranch)
    };
    assert_eq!(case(false, 3, "B"), 1);
    assert_eq!(case(false, 4, "B"), 0);
    assert_eq!(
        case(false, 0, "RET"),
        0,
        "a slow return after a bit instruction needs none"
    );
    assert_eq!(case(true, 4, "B"), 1);
    assert_eq!(case(true, 5, "B"), 0);
    assert_eq!(case(true, 0, "RET"), 1);
    assert_eq!(case(true, 1, "RET"), 0);
    assert_eq!(case(true, 0, "BACC"), 0);
}

#[test]
fn the_core_reports_the_vector_it_enters_and_the_bundle_it_runs() {
    // Lead3::last (for LSD1): a plain step runs its bundle at the pc and enters nothing; a step that takes an interrupt
    // reports the vector and the pc it left, and runs the handler's first bundle
    let (mut c, mut bus) = armed(Config::lead3(), &nops(8));
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(
        c.last(),
        ngfxe_cpu_c55x::Last {
            entry: None,
            bundle: Some(CODE)
        }
    );
    raise(&mut c, 5);
    assert_eq!(c.step(&mut bus), Step::Ran);
    lower(&mut c);
    assert_eq!(
        c.last(),
        ngfxe_cpu_c55x::Last {
            entry: Some((5, CODE + 1)),
            bundle: Some(handler(5)),
        }
    );
    // the software reset: the next step fetches vector 0 through IVPD and runs the record's first bundle
    let mut a = Asm::default();
    a.ins("10010100 xxxxxxxx", &[], None, &[]); // RESET
    a.ins(NOP, &[], None, &[]);
    let (mut c, mut bus) = armed(Config::lead3(), &a.bytes);
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(c.last().bundle, Some(CODE));
    assert_eq!(c.regs().pc, handler(0));
    // an idle core: no bundle
    let mut i = Asm::default();
    i.ins("01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None, &[]); // IDLE
    i.ins(NOP, &[], None, &[]);
    let (mut c, mut bus) = armed(Config::lead3(), &i.bytes);
    ngfxe_cpu_c55x::C55xBus::io_write(&mut bus, 0x0001, 1, ngfxe_emu_core::Origin::default()).unwrap(); // ICR: the CPU domain
    c.regs_mut().ier = [0, 0];
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(c.step(&mut bus), Step::Idle);
    assert_eq!(c.last(), ngfxe_cpu_c55x::Last::default());
    // a hardware reset: the first step reports vector 0's fetch, from the pc the reset left
    let (mut c, mut bus) = armed(Config::lead3(), &nops(4));
    c.regs_mut().ivpd = VEC_PAGE;
    c.hardware_reset();
    c.regs_mut().ivpd = VEC_PAGE;
    let from = c.regs().pc;
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(
        c.last(),
        ngfxe_cpu_c55x::Last {
            entry: Some((0, from)),
            bundle: Some(handler(0))
        }
    );
}

#[test]
fn an_interrupt_through_a_vector_record_nothing_maps_stops() {
    // the handler's address is read from the vector's record at IVPD:vector in program space (SPRU371F §5.2.1); a
    // record nothing maps stops with its address
    let (mut c, mut bus) = armed(Config::lead3(), &nops(8));
    c.regs_mut().ivpd = 0x2000; // records at 20 0000h: nothing mapped there
    raise(&mut c, 5);
    assert_eq!(c.step(&mut bus), Step::Stopped);
    let s = c.take_stop().unwrap().stop;
    assert!(
        matches!(
            s,
            ngfxe_cpu_c55x::Stop::Unmapped {
                space: ngfxe_emu_core::AddrSpace::Program,
                addr: 0x20_0028,
                write: false,
                ..
            }
        ),
        "{s:?}"
    );
}

#[test]
fn the_reset_instruction_through_a_vector_nothing_maps_stops() {
    // RESET (p. 5-373) fetches vector 0's record through the current IVPD; a record nothing maps stops with its
    // address
    let mut a = Asm::default();
    a.ins("10010100 xxxxxxxx", &[], None, &[]);
    let (mut c, mut bus) = armed(Config::lead3(), &a.bytes);
    c.regs_mut().ivpd = 0x2000; // 20 0000h: nothing mapped there
    assert_eq!(c.step(&mut bus), Step::Stopped);
    let s = c.take_stop().unwrap().stop;
    assert!(
        matches!(
            s,
            ngfxe_cpu_c55x::Stop::Unmapped {
                space: ngfxe_emu_core::AddrSpace::Program,
                addr: 0x20_0000,
                write: false,
                ..
            }
        ),
        "{s:?}"
    );
}

#[test]
fn another_status_write_inside_the_intm_window_does_not_end_it() {
    // the pre-2.2 window after BSET INTM (SPRU371F §2.10.2.8) ends at a clear of INTM, not at another status write:
    // BSET INTM; BSET #12, ST0_55; NOPs: INT5 raised after the second BSET is taken at once
    let cfg = Config::lead3();
    let (probe, _) = core_with(cfg, &[]);
    let intm = at(&probe, Mode::Intm);
    let mut a = Asm::default();
    a.ins(BSET[usize::from(intm.0)], &[(b'k', u32::from(intm.1))], None, &[]);
    a.ins(BSET[0], &[(b'k', 12)], None, &[]);
    a.bytes.extend_from_slice(&nops(6));
    let (mut c, mut bus) = armed(cfg, &a.bytes);
    for _ in 0..2 {
        assert_eq!(c.step(&mut bus), Step::Ran);
    }
    raise(&mut c, 5);
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(entered(&c), Some(5), "taken inside the window");
    assert_eq!(c.tripwires().count(Trip::IntmWindow), 1);
}

/// Raises INT5 at boundary `i` of `code` (INTM `intm` at the start): the boundary it was taken at, if it was before
/// boundary `limit`, and the tripwire's count.
fn taken_in(cfg: Config, code: &[u8], intm: bool, i: usize, limit: usize) -> (Option<usize>, u64) {
    let (mut c, mut bus) = armed(cfg, code);
    set(&mut c, Mode::Intm, intm);
    for _ in 0..i {
        assert_eq!(c.step(&mut bus), Step::Ran);
    }
    raise(&mut c, 5);
    for b in i..limit {
        assert_eq!(c.step(&mut bus), Step::Ran);
        if entered(&c).is_some() {
            return (Some(b), c.tripwires().count(Trip::IntmWindow));
        }
    }
    (None, c.tripwires().count(Trip::IntmWindow))
}

/// `BSET` (`set`) or `BCLR` of INTM in the layout of `cfg`.
fn intm_bit(a: &mut Asm, cfg: Config, set: bool) {
    let (probe, _) = core_with(cfg, &[]);
    let (reg, bit) = at(&probe, Mode::Intm);
    let row = if set { BSET } else { BCLR };
    a.ins(row[usize::from(reg)], &[(b'k', u32::from(bit))], None, &[]);
}

#[test]
fn a_clear_of_intm_reaches_acceptance_at_the_sixth_boundary() {
    // SPRU371F §2.10.2.8: INTM "is updated in the execute phase of the pipeline", five packets behind the decode where
    // an interrupt is taken [C:doc, D], a clear too: after `BCLR INTM` from INTM = 1, a request raised at boundaries
    // 0-6 is taken at 6 under both knobs, and no tripwire counts (revision 2.2 protects only the set)
    let rev = Config {
        intm: IntmWindow::Rev22,
        ..Config::lead3()
    };
    for cfg in [Config::lead3(), rev] {
        let mut a = Asm::default();
        intm_bit(&mut a, cfg, false);
        a.bytes.extend_from_slice(&nops(10));
        for i in 0..=8 {
            let want = if i <= 6 { 6 } else { i };
            assert_eq!(
                taken_in(cfg, &a.bytes, true, i, 12),
                (Some(want), 0),
                "{:?}: raised at {i}",
                cfg.intm
            );
        }
    }
}

#[test]
fn intm_changes_in_flight_reach_acceptance_in_their_order() {
    // the pipeline holds INTM's last five values (`Regs::intm_window`): changes closer than five packets overlap and
    // arrive in order
    let pre = Config::lead3();
    let rev = Config {
        intm: IntmWindow::Rev22,
        ..Config::lead3()
    };
    // (1) `BCLR INTM; NOP; BSET INTM` from INTM = 1, the shape of `L3-INTM-BIT10`'s wait loops (A 04.08 `0x01F585`:
    // `BCLR INTM; ADD #1, *(#79A2h); BSET INTM; RPT #8; NOP`): boundaries 6 and 7 read the clear (the two the loop
    // opens) and the tripwire counts the one taken; revision 2.2 opens none and reports once
    let mut wait = Asm::default();
    intm_bit(&mut wait, pre, false);
    wait.ins(NOP, &[], None, &[]);
    intm_bit(&mut wait, pre, true);
    wait.bytes.extend_from_slice(&nops(12));
    for i in 0..=9 {
        let want = match i {
            0..=6 => (Some(6), 1),
            7 => (Some(7), 1),
            _ => (None, 0),
        };
        assert_eq!(
            taken_in(pre, &wait.bytes, true, i, 14),
            want,
            "pre-2.2, the wait loop: raised at {i}"
        );
        let want = if i <= 7 { (None, 1) } else { (None, 0) };
        assert_eq!(
            taken_in(rev, &wait.bytes, true, i, 14),
            want,
            "revision 2.2, the wait loop: raised at {i}"
        );
    }
    // (2) `BSET INTM; NOP; BCLR INTM` from INTM = 0: boundaries 1-5 read INTM before the set (the pre-2.2 window), 6-7
    // the set, 8 on the clear; revision 2.2 masks 1-7 and reports once
    let mut short = Asm::default();
    intm_bit(&mut short, pre, true);
    short.ins(NOP, &[], None, &[]);
    intm_bit(&mut short, pre, false);
    short.bytes.extend_from_slice(&nops(12));
    for i in 0..=10 {
        let want = match i {
            1..=5 => (Some(i), 1),
            6..=7 => (Some(8), 0),
            _ => (Some(i), 0),
        };
        assert_eq!(
            taken_in(pre, &short.bytes, false, i, 14),
            want,
            "pre-2.2, set then clear: raised at {i}"
        );
        let want = match i {
            1..=5 => (Some(8), 1),
            6..=7 => (Some(8), 0),
            _ => (Some(i), 0),
        };
        assert_eq!(
            taken_in(rev, &short.bytes, false, i, 14),
            want,
            "revision 2.2, set then clear: raised at {i}"
        );
    }
}

#[test]
fn the_light_idle_wakes_on_a_request_raised_between_its_clear_and_its_idle() {
    // The DSP's light idle (A 06.34 `0x01F5A4`-`0x01F5B4`, B 03.10 `0x01BE1A`) [C:fw]: `BCLR INTM; IDLE` with ICR's CPU
    // domain on, then the work an interrupt posted. A request raised between the two is not taken before the `IDLE`
    // (the clear has not reached acceptance); the `IDLE` wakes on it at once, and `RETI` returns to the work after it.
    // A clear that took effect at once would return into the `IDLE` and sleep with the work posted: the lost wakeup of
    // RH-20 06.34's LLE call [C:run].
    let cfg = Config::lead3();
    let mut a = Asm::default();
    a.ins("11100110 MMMMMMMM KKKKKKKK", &[(b'M', PORT16), (b'K', 1)], Some(1), &[]); // MOV #1, port(#1): ICR's CPU bit
    intm_bit(&mut a, cfg, false);
    a.ins("01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None, &[]); // IDLE
    a.ins("0011110E kkkkDDDD", &[(b'k', 1), (b'D', 9)], None, &[]); // MOV #1, AR1: the work
    a.bytes.extend_from_slice(&nops(4));
    let (mut c, mut bus) = armed(cfg, &a.bytes);
    set(&mut c, Mode::Intm, true);
    run(&mut c, &mut bus, 2); // the ICR write and the clear
    raise(&mut c, 5);
    assert_eq!(
        c.step(&mut bus),
        Step::Ran,
        "the IDLE runs: no interrupt between the clear and it"
    );
    assert_eq!(
        (entered(&c), c.regs().idle, c.regs().intm_window),
        (None, true, 0),
        "asleep, the clear done"
    );
    assert_eq!(c.step(&mut bus), Step::Ran, "the request wakes it and is taken");
    assert_eq!(entered(&c), Some(5));
    lower(&mut c);
    run(&mut c, &mut bus, 2); // the handler's RETI, then the work
    assert_eq!(
        (c.regs().ar[1], c.regs().idle),
        (1, false),
        "the work runs after the IDLE"
    );
}
