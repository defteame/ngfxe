// SPDX-License-Identifier: MPL-2.0

//! The parallel pair's phases (the frame's pair model). The two halves pass the pipeline's phases together, a register
//! read at a phase's start and written at its end, so the second's execute phase sees the first's address-phase
//! writes and neither half sees the other's execute-phase writes (SPRU371F §1.7.1, Figure 1-7 and Table 1-4; SPRU374G
//! chapter 5's Pipeline column). Each case is derived by hand from those pages.
//!
//! "A particular register or memory location can only be written once per pipeline phase" (SPRU374G §2.2): a pair
//! that writes one twice in a phase stops (under the Lead3 a data word both members write with one value is written
//! once, the delta register's L3-PAIR-ONE-WORD \[D\]). "When both instructions in a parallel pair modify a status
//! bit, the value of that status bit becomes undefined" (SPRU374G §2.2): under the Lead3 the second's value stands
//! and the pair-status tripwire counts it (the delta register's L3-PAIR-STATUS \[S\]); revision 2 does so for CARRY
//! (R2-PAIR-CARRY \[S\]) and stops at any other.

mod support;

use ngfxe_cpu_c55x::{Config, Mode, StackMode, Stop, Trip};
use support::a_unit::{self, CDP, MOV_SMEM_DST, MOV_SRC_SMEM, MOV_X_Y, ar, core, set, step, stop, xy};
use support::{Asm, CODE, core_with, run, set_lead3};

const MOV_SRC_DST: &str = "0010001E SSSSDDDD";
const MOV_SRC_CDP: &str = "0101001E SSSS1010";
const MOV_K4: &str = "0011110E kkkkDDDD";
const MOV_SP_TA: &str = "0100010E 1000DDDD";
const PSH: &str = "0101000E SSSSx110";
const POP: &str = "0101000E DDDDx010";
const AADD_P8: &str = "0001010E PPPPPPPP DDDD0100";
const AADD_TA: &str = "0001010E SSSSxxxx DDDD0000";
const AMOV_TA: &str = "0001010E SSSSxxxx DDDD0001";
const NOP: &str = "0010000E";
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";

/// The register codes of the `S`/`D` fields: AR`n` is 8 + `n`, T`n` 4 + `n`.
const fn arc(n: u32) -> u32 {
    8 + n
}
const fn tc(n: u32) -> u32 {
    4 + n
}

#[test]
fn the_second_sees_the_first_s_pointer_update() {
    // MOV *AR2+, *AR3 || MOV AR2, T3 (the trace replay's T6, family B's copy loop). AR2 is read and updated in the
    // address phase ("MOV *ARx+, AC0: ARx is read and updated in the AD phase"); the second reads it in the execute
    // phase ("MOV ARx, ACx: ARx is not MMR-addressed and so is read in the X phase"), so T3 gets the moved pointer
    let mut a = Asm::default();
    a.ins(MOV_X_Y, &[(b'm', xy(2, 0b001)), (b'n', xy(3, 0b000))], None, &[]);
    a.par(MOV_SRC_DST, &[(b'S', arc(2)), (b'D', tc(3))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    c.regs_mut().mdp05 = 0x05;
    c.regs_mut().ar[2] = 0x0100;
    c.regs_mut().ar[3] = 0x0200;
    bus.inner.put_words(0x05_0100, &[0x1234]);
    step(&mut c, &mut bus);
    assert_eq!(bus.inner.word(0x05_0200), Some(0x1234), "the move");
    assert_eq!((c.regs().ar[2], c.regs().t[3]), (0x0101, 0x0101));
    // the same with a post-add of T0 as the first's modification ("ARx and T0 in *ARx+(T0)", Figure 1-7's AD phase)
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DST, &[(b'M', ar(2, 0b0011)), (b'D', 0)], None, &[]);
    a.par(MOV_SRC_DST, &[(b'S', arc(2)), (b'D', tc(3))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    c.regs_mut().mdp05 = 0x05;
    c.regs_mut().ar[2] = 0x0100;
    c.regs_mut().t[0] = 0x0010;
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ar[2], c.regs().t[3]), (0x0110, 0x0110));
}

#[test]
fn the_second_sees_the_first_s_cdp_update_and_stack_move() {
    // the first's address-phase writes of CDP and SP, as the second's execute phase reads them (SPRU371F Figure 1-7:
    // CDP as an operand's pointer, "SP during pushes and pops"): MOV *CDP+, AC0 || MOV CDP, AR1 gives AR1 = CDP + 1;
    // PSH AR2 || MOV SP, AR1 gives AR1 = SP - 1
    const MOV_CDP_TA: &str = "0100010E 1010DDDD";
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DST, &[(b'M', CDP[1]), (b'D', 0)], None, &[]);
    a.par(MOV_CDP_TA, &[(b'D', arc(1))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().dph, c.regs_mut().mdp05, c.regs_mut().cdp) = (0x05, 0x05, 0x0100);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().cdp, c.regs().ar[1]), (0x0101, 0x0101));
    let mut a = Asm::default();
    a.ins(PSH, &[(b'S', arc(2))], None, &[]);
    a.par(MOV_SP_TA, &[(b'D', arc(1))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().sp, c.regs_mut().ssp, c.regs_mut().ar[2]) = (0x3000, 0x3800, 0x2222);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().sp, c.regs().ar[1]), (0x2FFF, 0x2FFF));
    assert_eq!(bus.inner.word(0x2FFF), Some(0x2222));
}

#[test]
fn an_address_phase_first_hands_the_second_all_it_wrote() {
    // AADD #25h, AR3 || MOV AR3, AR2: AADD P8, TAx runs in the address phase (SPRU374G's Pipeline column: AD) and the
    // move reads AR3 in the execute phase, so AR2 gets the sum
    let mut a = Asm::default();
    a.ins(AADD_P8, &[(b'P', 0x25), (b'D', arc(3))], None, &[]);
    a.par(MOV_SRC_DST, &[(b'S', arc(3)), (b'D', arc(2))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    c.regs_mut().ar[3] = 0x0100;
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ar[3], c.regs().ar[2]), (0x0125, 0x0125));
    assert_eq!(c.tripwires().count(Trip::PairSameDestination), 0);
}

#[test]
fn an_address_phase_second_reads_the_registers_before_the_pair() {
    // AMOV AR1, AR2 || AADD AR2, AR3: both run in the address phase, so the second reads AR2 at the phase's start.
    // AR3 gains the old AR2 while AR2 takes AR1
    let mut a = Asm::default();
    a.ins(AMOV_TA, &[(b'S', arc(1)), (b'D', arc(2))], None, &[]);
    a.par(AADD_TA, &[(b'S', arc(2)), (b'D', arc(3))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    c.regs_mut().ar[1] = 0x0011;
    c.regs_mut().ar[2] = 0x0022;
    c.regs_mut().ar[3] = 0x0100;
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ar[2], c.regs().ar[3]), (0x0011, 0x0122));
}

#[test]
fn a_push_second_pushes_the_moved_pointer() {
    // MOV *AR5+, AC0 || PSH AR5: the push reads AR5 in the execute phase, after the first's address phase moved it,
    // so the stack gets AR5 + 1 (family A's 0x822486 pushes a pointer this way, moved by T0)
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DST, &[(b'M', ar(5, 0b0001)), (b'D', 0)], None, &[]);
    a.par(PSH, &[(b'S', arc(5))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    c.regs_mut().mdp05 = 0x05;
    c.regs_mut().ar[5] = 0x0100;
    c.regs_mut().sp = 0x3000;
    c.regs_mut().ssp = 0x3800;
    step(&mut c, &mut bus);
    assert_eq!(c.regs().sp, 0x2FFF);
    assert_eq!(bus.inner.word(0x2FFF), Some(0x0101));
}

#[test]
fn the_second_s_execute_write_stands_over_the_first_s_address_write() {
    // MOV *CDP-, AC0 || MOV AR5, CDP: CDP written once in each phase (allowed, SPRU374G §2.2); the later phase's value
    // stays and the tripwire counts the register.
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DST, &[(b'M', CDP[2]), (b'D', 0)], None, &[]);
    a.par(MOV_SRC_CDP, &[(b'S', arc(5))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    c.regs_mut().dph = 0x05;
    c.regs_mut().mdp05 = 0x05;
    c.regs_mut().cdp = 0x0100;
    c.regs_mut().ar[5] = 0x0077;
    step(&mut c, &mut bus);
    assert_eq!(c.regs().cdp, 0x0077);
    assert_eq!(c.tripwires().count(Trip::PairSameDestination), 1);
}

#[test]
fn a_cross_phase_write_is_counted_beside_an_accumulator_write() {
    // AADD #1, AR2 || POP AR2, AC0: the first writes AR2 in the address phase, the second in the execute phase along
    // with AC0's bits 15-0 (p. 5-356). The execute phase's AR2 stands, and the tripwire counts the register whatever
    // else the half wrote
    const POP_TWO: &str = "0011101E SSSSDDDD";
    let mut a = Asm::default();
    a.ins(AADD_P8, &[(b'P', 1), (b'D', arc(2))], None, &[]);
    a.par(POP_TWO, &[(b'S', arc(2)), (b'D', 0)]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().sp, c.regs_mut().ssp, c.regs_mut().ar[2]) = (0x3000, 0x3800, 0x0100);
    c.regs_mut().ac[0] = 0xFF_1200_5678;
    bus.inner.put_words(0x3000, &[0x1111, 0x2222]);
    step(&mut c, &mut bus);
    assert_eq!(
        (c.regs().ar[2], c.regs().ac[0], c.regs().sp),
        (0x1111, 0xFF_1200_2222, 0x3002)
    );
    assert_eq!(c.tripwires().count(Trip::PairSameDestination), 1);
}

#[test]
fn a_second_reads_by_the_phase_the_first_writes_in() {
    // SPRU374G chapter 5's Pipeline column: AD for the A unit's swaps and the loads of a CPU register with an
    // immediate, X for the accumulator swaps and the register loads with a 4-bit constant (Table 1-4: "MOV #k, ARx:
    // ... initialized with a constant in the X phase")
    const SWAP: &str = "0101111E 00zzzzzz";
    let run = |a: &mut Asm, setup: &dyn Fn(&mut a_unit::Core)| {
        let (mut c, mut bus) = core(Config::lead3(), a);
        setup(&mut c);
        step(&mut c, &mut bus);
        c
    };
    // SWAP AR0, AR2 (AD) || MOV AR2, T3: the swapped AR2
    let mut a = Asm::default();
    a.ins(SWAP, &[(b'z', 0x08)], None, &[]);
    a.par(MOV_SRC_DST, &[(b'S', arc(2)), (b'D', tc(3))]);
    let c = run(&mut a, &|c| (c.regs_mut().ar[0], c.regs_mut().ar[2]) = (0x1111, 0x2222));
    assert_eq!(c.regs().t[3], 0x1111);
    // SWAP AC0, AC2 (X, the D unit's swap) || MOV AC0, T3: AC0 as it was
    let mut a = Asm::default();
    a.ins(SWAP, &[(b'z', 0x00)], None, &[]);
    a.par(MOV_SRC_DST, &[(b'S', 0), (b'D', tc(3))]);
    let c = run(&mut a, &|c| c.regs_mut().ac[..3].copy_from_slice(&[0x1111, 0, 0x2222]));
    assert_eq!((c.regs().t[3], c.regs().ac[0]), (0x1111, 0x2222));
    // MOV #7, BRC0 (AD) || MOV BRC0, AR1: the loaded count
    let mut a = Asm::default();
    a.ins("0001011E kkkkkkkk kkkk1001", &[(b'k', 7)], None, &[]);
    a.par("0100010E 1100DDDD", &[(b'D', arc(1))]);
    let c = run(&mut a, &|c| c.regs_mut().brc[0] = 3);
    assert_eq!(c.regs().ar[1], 7);
    // MOV #5, AR2 (X) || MOV AR2, T3: AR2 as it was
    let mut a = Asm::default();
    a.ins("0011110E kkkkDDDD", &[(b'k', 5), (b'D', arc(2))], None, &[]);
    a.par(MOV_SRC_DST, &[(b'S', arc(2)), (b'D', tc(3))]);
    let c = run(&mut a, &|c| c.regs_mut().ar[2] = 0x2222);
    assert_eq!((c.regs().t[3], c.regs().ar[2]), (0x2222, 5));
}

/// The stop of the one-write rule.
fn written_twice(s: &Stop) -> bool {
    matches!(s, Stop::Invalid(w) if w.contains("written twice"))
}

#[test]
fn one_write_a_phase_counts_writes_not_changes() {
    // a write that leaves the register unchanged is still a write (SPRU374G §2.2), as the N-version reference logs
    // it. MOV #0, AC1 || MOV #0, AC1 over AC1 = 0: twice in the execute phase
    let mut a = Asm::default();
    a.ins(MOV_K4, &[(b'k', 0), (b'D', 1)], None, &[]);
    a.par(MOV_K4, &[(b'k', 0), (b'D', 1)]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    c.regs_mut().ac[1] = 0;
    assert!(written_twice(&stop(&mut c, &mut bus)));
    // AMOV AR1, AR2 || AADD #0, AR2 over AR1 = AR2: twice in the address phase
    let mut a = Asm::default();
    a.ins(AMOV_TA, &[(b'S', arc(1)), (b'D', arc(2))], None, &[]);
    a.par(AADD_P8, &[(b'P', 0), (b'D', arc(2))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().ar[1], c.regs_mut().ar[2]) = (0x0100, 0x0100);
    assert!(written_twice(&stop(&mut c, &mut bus)));
    // MOV *AR3+, AC0 || AADD #0, AR3: the operand's pointer modification and the address-phase row's write
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DST, &[(b'M', ar(3, 0b0001)), (b'D', 0)], None, &[]);
    a.par(AADD_P8, &[(b'P', 0), (b'D', arc(3))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    c.regs_mut().mdp05 = 0x05;
    c.regs_mut().ar[3] = 0x0100;
    assert!(written_twice(&stop(&mut c, &mut bus)));
}

#[test]
fn a_push_or_pop_second_moves_sp_before_the_first_s_execute_phase() {
    // MOV SP, AR1 || PSH AR2: the push moves SP in the address phase and the first reads SP in the execute phase
    // (SPRU371F Figure 1-7: "SP during pushes and pops" among the address phase's registers), so AR1 gets SP - 1
    let mut a = Asm::default();
    a.ins(MOV_SP_TA, &[(b'D', arc(1))], None, &[]);
    a.par(PSH, &[(b'S', arc(2))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().sp, c.regs_mut().ssp, c.regs_mut().ar[2]) = (0x3000, 0x3800, 0x2222);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ar[1], c.regs().sp), (0x2FFF, 0x2FFF));
    assert_eq!(bus.inner.word(0x2FFF), Some(0x2222));
    // MOV SP, AR1 || POP AR2: SP + 1
    let mut a = Asm::default();
    a.ins(MOV_SP_TA, &[(b'D', arc(1))], None, &[]);
    a.par(POP, &[(b'D', arc(2))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().sp, c.regs_mut().ssp) = (0x3000, 0x3800);
    bus.inner.put_words(0x3000, &[0x4444]);
    step(&mut c, &mut bus);
    assert_eq!((c.regs().ar[1], c.regs().ar[2], c.regs().sp), (0x3001, 0x4444, 0x3001));
}

#[test]
fn a_push_second_moves_ssp_too_in_the_32_bit_stack() {
    // MOV SSP, AR1 || PSH AR2: in the 32-bit stack configuration a push moves SSP with SP (SPRU371F §4.1, Table 4-2)
    // in the address phase ("SSP: same as for SP if in the 32-bit stack mode", Figure 1-7). The first's execute phase
    // reads SSP - 1 there and the unchanged SSP in the dual stacks
    const MOV_SSP_TA: &str = "0100010E 1001DDDD";
    for (stack, ssp) in [
        (StackMode::Single32, 0x37FF),
        (StackMode::DualFast, 0x3800),
        (StackMode::DualSlow, 0x3800),
    ] {
        let mut a = Asm::default();
        a.ins(MOV_SSP_TA, &[(b'D', arc(1))], None, &[]);
        a.par(PSH, &[(b'S', arc(2))]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        (c.regs_mut().sp, c.regs_mut().ssp, c.regs_mut().ar[2]) = (0x3000, 0x3800, 0x2222);
        c.regs_mut().stack = stack;
        step(&mut c, &mut bus);
        assert_eq!(
            (c.regs().ar[1], c.regs().ssp, c.regs().sp),
            (ssp, ssp, 0x2FFF),
            "{stack:?}"
        );
    }
}

#[test]
fn the_write_phase_follows_both_execute_phases() {
    // MOV T1, *AR1 || MOV #5, T0 with AR1 at T0's MMR (20h): the store writes T0 in the write phase, after the
    // second's execute-phase write (SPRU371F §1.4's phase order), so T0 ends with T1, not the second's 5
    let mut a = Asm::default();
    a.ins(MOV_SRC_SMEM, &[(b'S', tc(1)), (b'M', ar(1, 0))], None, &[]);
    a.par(MOV_K4, &[(b'k', 5), (b'D', tc(0))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().ar[1], c.regs_mut().t[1]) = (0x0020, 0x1234);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().t[0], 0x1234);
}

#[test]
fn an_accumulator_s_bits_are_written_apart() {
    // BSET *AR1, AC0 || POP AC0 with AR1 = 20: the first writes AC0's bit 20, the second its bits 15-0 (the pop's
    // "bits 39-16 unchanged", SPRU374G p. 5-356). No bit is written twice and both writes stand
    const BSET_BADDR: &str = "11101100 MMMMMMMM SSSS000x";
    let mut a = Asm::default();
    a.ins(BSET_BADDR, &[(b'M', ar(1, 0)), (b'S', 0)], None, &[]);
    a.par(POP, &[(b'D', 0)]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().ar[1], c.regs_mut().ac[0]) = (20, 0xFF_1200_5678);
    (c.regs_mut().sp, c.regs_mut().ssp) = (0x3000, 0x3800);
    bus.inner.put_words(0x3000, &[0xABCD]);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().ac[0], 0xFF_1210_ABCD);
}

#[test]
fn a_9f_xccpart_s_overflow_test_meets_its_partner_s_overflow() {
    // MOV AC1, AC0 || XCCPART overflow(AC0) (9Fh), ACOV0 set: the move runs whatever the condition (L3-XCC-9F) and
    // overflows, setting ACOV0 in the execute phase, where the test clears it, as in the 9Eh pair below: the clear
    // stands under the Lead3 (L3-PAIR-STATUS [S]), revision 2 stops; the XCC form tests in the address phase, so ACOV0
    // ends set. The test was true either way: MOV #3, AR4 after the pair runs
    const XCC9F: &str = "10011111 0CCCCCCC";
    const XCCPART9F: &str = "10011111 1CCCCCCC";
    const OVERFLOW_AC0: u32 = 0x60;
    for n in 0..4u32 {
        let src = (n + 1) % 4;
        for (xcc, both) in [(XCCPART9F, true), (XCC9F, false)] {
            let mut a = Asm::default();
            a.ins(MOV_SRC_DST, &[(b'S', src), (b'D', n)], None, &[]);
            a.ins(xcc, &[(b'C', OVERFLOW_AC0 + n)], None, &[]);
            a.ins("0011110E kkkkDDDD", &[(b'k', 3), (b'D', 12)], None, &[]);
            let (mut c, mut bus) = core(Config::lead3(), &a);
            c.regs_mut().ac[src as usize] = 0x00_8000_0000;
            set(&mut c, Mode::M40, false);
            set(&mut c, Mode::Satd, false);
            set(&mut c, Mode::acov(n as u8), true);
            step(&mut c, &mut bus);
            assert_eq!(c.regs().ac[n as usize], 0x00_8000_0000, "{xcc} AC{n}");
            assert_eq!(c.mode(Mode::acov(n as u8)), !both, "{xcc} AC{n}");
            assert_eq!(c.tripwires().count(Trip::PairStatus), u64::from(both), "{xcc} AC{n}");
            step(&mut c, &mut bus);
            assert_eq!(c.regs().ar[4], 3, "{xcc} AC{n}: the next bundle ran");
            if both {
                let (mut c, mut bus) = core(Config::rev2(), &a);
                c.regs_mut().ac[src as usize] = 0x00_8000_0000;
                set(&mut c, Mode::M40, false);
                set(&mut c, Mode::Satd, false);
                set(&mut c, Mode::acov(n as u8), true);
                assert!(written_twice(&stop(&mut c, &mut bus)), "{xcc} AC{n}, revision 2");
            }
        }
    }
}

#[test]
fn a_paired_xccpart_s_overflow_test_meets_the_overflow_it_controls() {
    // MOV AC1, AC0 || XCCPART overflow(AC0) (9Eh), ACOV0 set. The D-unit form tests and clears ACOV0 in the execute
    // phase ("When this condition is used, the corresponding ACOVx is cleared to 0", SPRU375G Table 1-3), where the
    // move's overflow (bits 39-31 unequal, M40 = 0) sets it. Under the Lead3 the XCCPART's clear stands
    // (L3-PAIR-STATUS [S]); revision 2 stops, as the N-version reference does under each. The XCC form tests in the
    // address phase, so ACOV0 ends set.
    const XCC9E: &str = "10011110 0CCCCCCC";
    const XCCPART9E: &str = "10011110 1CCCCCCC";
    // overflow(ACx) is condition 60h + x; each of the four accumulators
    const OVERFLOW_AC0: u32 = 0x60;
    for n in 0..4u32 {
        let src = (n + 1) % 4;
        for (xcc, both) in [(XCCPART9E, true), (XCC9E, false)] {
            let mut a = Asm::default();
            a.ins(MOV_SRC_DST, &[(b'S', src), (b'D', n)], None, &[]);
            a.ins(xcc, &[(b'C', OVERFLOW_AC0 + n)], None, &[]);
            let (mut c, mut bus) = core(Config::lead3(), &a);
            c.regs_mut().ac[src as usize] = 0x00_8000_0000;
            set(&mut c, Mode::M40, false);
            set(&mut c, Mode::Satd, false);
            set(&mut c, Mode::acov(n as u8), true);
            step(&mut c, &mut bus);
            assert_eq!(c.regs().ac[n as usize], 0x00_8000_0000, "{xcc} AC{n}");
            assert_eq!(c.mode(Mode::acov(n as u8)), !both, "{xcc} AC{n}");
            assert_eq!(c.tripwires().count(Trip::PairStatus), u64::from(both), "{xcc} AC{n}");
            if both {
                let (mut c, mut bus) = core(Config::rev2(), &a);
                c.regs_mut().ac[src as usize] = 0x00_8000_0000;
                set(&mut c, Mode::M40, false);
                set(&mut c, Mode::Satd, false);
                set(&mut c, Mode::acov(n as u8), true);
                assert!(written_twice(&stop(&mut c, &mut bus)), "{xcc} AC{n}, revision 2");
            }
        }
    }
    // !overflow(ACx) (70h + x) clears ACOVx too: true over a clear ACOV0, so the second's clear stands under the Lead3
    // (revision 2 stops). A condition on no overflow (AC0 == 0, 00h; TC1, 64h; AC1 == 0, 01h, over a move into AC1;
    // each true here) writes no status bit, and the move's overflow sets ACOV0
    for (cond, d, both) in [
        (0x70u32, 0u32, true),
        (0x00, 0, false),
        (0x64, 0, false),
        (0x01, 1, false),
    ] {
        let s = 1 - d;
        let mut a = Asm::default();
        a.ins(MOV_SRC_DST, &[(b'S', s), (b'D', d)], None, &[]);
        a.ins(XCCPART9E, &[(b'C', cond)], None, &[]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        (c.regs_mut().ac[d as usize], c.regs_mut().ac[s as usize]) = (0, 0x00_8000_0000);
        set(&mut c, Mode::M40, false);
        set(&mut c, Mode::Satd, false);
        set(&mut c, Mode::acov(d as u8), false);
        set(&mut c, Mode::Tc1, true);
        step(&mut c, &mut bus);
        assert_eq!(
            c.regs().ac[d as usize],
            0x00_8000_0000,
            "condition {cond:02X}h: the move ran"
        );
        assert_eq!(c.mode(Mode::acov(d as u8)), !both, "condition {cond:02X}h");
        if both {
            let (mut c, mut bus) = core(Config::rev2(), &a);
            (c.regs_mut().ac[d as usize], c.regs_mut().ac[s as usize]) = (0, 0x00_8000_0000);
            set(&mut c, Mode::M40, false);
            set(&mut c, Mode::Satd, false);
            set(&mut c, Mode::acov(d as u8), false);
            set(&mut c, Mode::Tc1, true);
            assert!(
                written_twice(&stop(&mut c, &mut bus)),
                "condition {cond:02X}h, revision 2"
            );
        }
    }
}

#[test]
fn carry_both_members_write_takes_the_seconds_value() {
    // The delta register's L3-PAIR-STATUS [S]: family B's packet path runs SFTL AC0, #1 || SFTL AR1, #-1 (RM-37 03.10
    // 0x84D64F; SPRU374G p. 5-421, 0101 000E DDDD x000 and x001). Both halves write CARRY in the execute phase
    // (undefined, SPRU374G §2.2) and the firmware rewrites it two instructions on; a stop here breaks the phone's GPRS
    // attach. Each half shifts and CARRY takes the second's shifted-out bit, on revision 2 too (R2-PAIR-CARRY [S]).
    const SFTL_L1: &str = "0101000E DDDDx000";
    const SFTL_R1: &str = "0101000E DDDDx001";
    for (ac0, ar1, carry) in [
        (0x00_8000_0001u64, 0x0002u16, false),
        (0x00_0000_0001, 0x0003, true),
        (0x00_8000_0000, 0x0001, true),
    ] {
        let mut a = Asm::default();
        a.ins(SFTL_L1, &[(b'D', 0)], None, &[]);
        a.par(SFTL_R1, &[(b'D', 9)]); // AR1
        for cfg in [Config::lead3(), Config::rev2()] {
            let (mut c, mut bus) = core(cfg, &a);
            set(&mut c, Mode::M40, false);
            (c.regs_mut().ac[0], c.regs_mut().ar[1]) = (ac0, ar1);
            set(&mut c, Mode::Carry, !carry);
            step(&mut c, &mut bus);
            assert_eq!(
                c.regs().ac[0],
                (ac0 << 1) & 0xFFFF_FFFF,
                "AC0 shifted left on 32 bits, the guard bits clear"
            );
            assert_eq!(c.regs().ar[1], ar1 >> 1, "AR1 shifted right");
            assert_eq!(
                c.mode(Mode::Carry),
                carry,
                "CARRY the second's: AR1's bit 0 ({ac0:010X}, {ar1:04X})"
            );
            assert_eq!(c.tripwires().count(Trip::PairStatus), 1);
        }
    }
}

#[test]
fn revision_2_runs_a_pair_whose_halves_both_write_carry_and_no_other_bit() {
    // ADD AC1, AC0 || SFTL AR2, #1 (24 10 51 A0, an MP3 decoder's; R2-PAIR-CARRY [S]): the sum's carry out of bit 31
    // and the shift's bit 15 both go to CARRY, which the shift's keeps
    for (ac0, ac1, ar2, carry) in [
        (0x00_FFFF_FFFFu64, 1u64, 0x0001u16, false),
        (0x00_0000_0001, 1, 0x8001, true),
    ] {
        let (mut c, mut bus) = core_with(Config::rev2(), &[0x24, 0x10, 0x51, 0xA0, 0x20, 0x20]);
        for (mode, on) in [(Mode::M40, false), (Mode::Satd, false), (Mode::Carry, !carry)] {
            assert!(c.set_mode(mode, on));
        }
        let r = c.regs_mut();
        (r.ac[0], r.ac[1], r.ar[2]) = (ac0, ac1, ar2);
        run(&mut c, &mut bus, 1);
        assert_eq!((c.regs().ac[0], c.regs().ar[2]), (ac0 + ac1, ar2 << 1));
        assert_eq!(c.mode(Mode::Carry), carry, "{ac0:010X}, {ar2:04X}");
        assert_eq!(c.tripwires().count(Trip::PairStatus), 1);
    }
    // ADD AC1, AC0 || ADD AC2, AC0 write one register, which stops as before; so do two writes of TC1 (another test)
    let (mut c, mut bus) = core(Config::rev2(), &{
        let mut a = Asm::default();
        a.ins("0010010E SSSSDDDD", &[(b'S', 1), (b'D', 0)], None, &[]);
        a.par("0010010E SSSSDDDD", &[(b'S', 2), (b'D', 0)]);
        a
    });
    assert!(written_twice(&stop(&mut c, &mut bus)));
}

#[test]
fn a_stack_instruction_does_not_pair_with_an_sp_update() {
    // AADD #1, SP || PSH AR2: "Modifying the data stack pointer (SP) or system stack pointer (SSP) in combination
    // with" a push (SPRU374G §2.2): the packet is refused, as the N-version reference refuses it
    let mut a = Asm::default();
    a.ins("0100111E KKKKKKKK", &[(b'K', 1)], None, &[]);
    a.par(PSH, &[(b'S', arc(2))]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    assert!(matches!(stop(&mut c, &mut bus), Stop::Pair(_)));
}

#[test]
fn an_extended_load_of_sp_or_ssp_does_not_pair_with_a_stack_instruction() {
    // Revision 2's extended-register rows "MOV xsrc, xdst", "AMAR Smem, XAdst" and "MOV dbl(Lmem), XAdst" load XSP
    // (SPH:SP) or XSSP (SPH:SSP) through their destination field. That is an SP or SSP update, so beside a push or a
    // pop the packet is refused (SPRU374G §2.2); with an XARn destination it runs
    const MOV_X_X: &str = "10010000 XXXXYYYY";
    const AMAR_XA: &str = "11101100 MMMMMMMM YYYY1110";
    const MOV_DBL_XA: &str = "11101101 MMMMMMMM YYYY1111";
    const POP_DBL: &str = "0101000E xxddx011";
    // the extended codes: 4 XSP, 5 XSSP, 8 + n XARn
    for (dst, refused) in [(4u32, true), (5, true), (15, false)] {
        // POPBOTH into XSP first, a plain second: the stack instruction and the SP update are one member, so the
        // packet runs
        let mut a = Asm::default();
        a.ins("0101000E YYYY0100", &[(b'Y', dst)], None, &[]);
        a.par(MOV_K4, &[(b'k', 2), (b'D', tc(0))]);
        let (mut c, mut bus) = core(Config::rev2(), &a);
        (c.regs_mut().sp, c.regs_mut().ssp) = (0x3000, 0x3800);
        step(&mut c, &mut bus);
        assert_eq!(c.regs().t[0], 2, "POPBOTH {dst}");
        let firsts: [(&str, Vec<(u8, u32)>); 3] = [
            (MOV_X_X, vec![(b'X', 14), (b'Y', dst)]),
            (AMAR_XA, vec![(b'M', ar(1, 0)), (b'Y', dst)]),
            (MOV_DBL_XA, vec![(b'M', ar(1, 0)), (b'Y', dst)]),
        ];
        for (bits, fields) in &firsts {
            for (second, sf) in [(PSH, vec![(b'S', arc(2))]), (POP_DBL, vec![(b'd', 1)])] {
                let mut a = Asm::default();
                a.ins(bits, fields, None, &[]);
                a.par(second, &sf);
                let (mut c, mut bus) = core(Config::rev2(), &a);
                let r = c.regs_mut();
                (r.sp, r.ssp, r.ar[1], r.ar[6]) = (0x3000, 0x3800, 0x0100, 0x0200);
                if refused {
                    assert!(
                        matches!(stop(&mut c, &mut bus), Stop::Pair(_)),
                        "{bits} {dst} || {second}"
                    );
                } else {
                    step(&mut c, &mut bus);
                }
            }
        }
    }
}

#[test]
fn a_pairs_stop_reports_the_instruction_at_its_address() {
    // a stop's report names the instruction at its address: the first's when the pair stops there (MOV #0, AC1 ||
    // ADD #1, AC1), the second's when the second's rule stops it (DP and its field: MOV #9D10h, DP || BCLR #7, ST0_55)
    const ADD_K4: &str = "0100000E kkkkDDDD";
    const MOV_K16_DP: &str = "01111000 kkkkkkkk kkkkkkkk xxx0000x";
    const BCLR_ST0: &str = "0100011E kkkk0000";
    let mut a = Asm::default();
    a.ins(MOV_K4, &[(b'k', 0), (b'D', 1)], None, &[]);
    a.par(ADD_K4, &[(b'k', 1), (b'D', 1)]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    assert!(c.step(&mut bus) == ngfxe_cpu_c55x::Step::Stopped);
    let r = c.take_stop().unwrap();
    assert_eq!(r.pc, CODE);
    assert_eq!(r.insn.and_then(|i| i.row()).map(|w| w.syntax), Some("MOV {k}, {D}"));
    let mut a = Asm::default();
    a.ins(MOV_K16_DP, &[(b'k', 0x9D10)], None, &[]);
    a.par(BCLR_ST0, &[(b'k', 7)]);
    let (mut c, mut bus) = core(Config::rev2(), &a);
    assert!(c.step(&mut bus) == ngfxe_cpu_c55x::Step::Stopped);
    let r = c.take_stop().unwrap();
    assert_eq!(r.pc, CODE + 4);
    assert_eq!(r.insn.and_then(|i| i.row()).map(|w| w.syntax), Some("BCLR {k}, ST0_55"));
}

/// The stop of a pair that loads DP and writes `ST0_55`'s DP field.
fn dp_and_its_field(s: &Stop) -> bool {
    matches!(s, Stop::Invalid(w) if w.contains("DP field"))
}

#[test]
fn st0_s_dp_field_is_status_bits_apart_from_a_load_of_dp() {
    // ST0_55's bits 8-0 are DP(15-7) (SPRU371F §2.10.1.3): a BSET or BCLR of one changes DP as a write of that status
    // bit, not a load of DP. Two halves writing two of them write no bit twice (SPRU374G §2.2), and both writes stand
    // on either layout, as in the N-version reference
    const BCLR_ST0: &str = "0100011E kkkk0000";
    const BSET_ST0: &str = "0100011E kkkk0001";
    for cfg in [Config::lead3(), Config::rev2()] {
        // BCLR #8, ST0_55 || BCLR #0, ST0_55 over DP = FFFFh: DP bits 15 and 7 cleared
        let mut a = Asm::default();
        a.ins(BCLR_ST0, &[(b'k', 8)], None, &[]);
        a.par(BCLR_ST0, &[(b'k', 0)]);
        let (mut c, mut bus) = core(cfg, &a);
        c.regs_mut().dp = 0xFFFF;
        step(&mut c, &mut bus);
        assert_eq!(c.regs().dp, 0x7F7F, "{cfg:?}");
        // BSET #0, ST0_55 || BSET #7, ST0_55 over DP = 0: DP bits 7 and 14 set
        let mut a = Asm::default();
        a.ins(BSET_ST0, &[(b'k', 0)], None, &[]);
        a.par(BSET_ST0, &[(b'k', 7)]);
        let (mut c, mut bus) = core(cfg, &a);
        c.regs_mut().dp = 0;
        step(&mut c, &mut bus);
        assert_eq!(c.regs().dp, 0x4080, "{cfg:?}");
        // BSET #8, ST0_55 || BCLR #8, ST0_55: one bit twice, a stop
        let mut a = Asm::default();
        a.ins(BSET_ST0, &[(b'k', 8)], None, &[]);
        a.par(BCLR_ST0, &[(b'k', 8)]);
        let (mut c, mut bus) = core(cfg, &a);
        assert!(written_twice(&stop(&mut c, &mut bus)), "{cfg:?}");
    }
}

#[test]
fn a_pair_that_loads_dp_and_writes_its_field_stops() {
    // a load of DP and a write of ST0_55's DP field in one pair: a change to either shows in the other (SPRU371F
    // §2.10.1.3), and neither manual says which stands when one packet makes both, in one phase or in two [U]. The
    // pair stops whatever the values, as the N-version reference does
    const BCLR_ST0: &str = "0100011E kkkk0000";
    const BSET_ST0: &str = "0100011E kkkk0001";
    const MOV_K16_DP: &str = "01111000 kkkkkkkk kkkkkkkk xxx0000x";
    const MOV_SMEM_DP: &str = "11011100 MMMMMMMM 0000xx10";
    // MOV #9D10h, DP || BCLR #7, ST0_55: the load in the address phase, the clear in the execute phase, of a bit the
    // load leaves 0 and of one it sets
    for k in [0x9D10, 0xDD10] {
        let mut a = Asm::default();
        a.ins(MOV_K16_DP, &[(b'k', k)], None, &[]);
        a.par(BCLR_ST0, &[(b'k', 7)]);
        let (mut c, mut bus) = core(Config::rev2(), &a);
        assert!(dp_and_its_field(&stop(&mut c, &mut bus)), "{k:04X}");
    }
    // MOV *AR1, DP || BSET #3, ST0_55, both in the execute phase, the bit already set
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DP, &[(b'M', ar(1, 0))], None, &[]);
    a.par(BSET_ST0, &[(b'k', 3)]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    c.regs_mut().mdp05 = 0x05;
    (c.regs_mut().ar[1], c.regs_mut().dp) = (0x0100, 0x0400);
    bus.inner.put_words(0x05_0100, &[0x0400]);
    assert!(dp_and_its_field(&stop(&mut c, &mut bus)));
    // MOV T1, *AR1 || BSET #3, ST0_55 with AR1 at DP's MMR (2Eh): the load held for the write phase
    let mut a = Asm::default();
    a.ins(MOV_SRC_SMEM, &[(b'S', tc(1)), (b'M', ar(1, 0))], None, &[]);
    a.par(BSET_ST0, &[(b'k', 3)]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().ar[1], c.regs_mut().t[1]) = (0x002E, 0x1234);
    assert!(dp_and_its_field(&stop(&mut c, &mut bus)));
    // MOV T1, *AR1 || BSET #3, ST0_55 with AR1 at ST0_55's MMR (02h): no load of DP, and the write phase's store
    // stands over the execute phase's bit, as any MMR write does
    let mut a = Asm::default();
    a.ins(MOV_SRC_SMEM, &[(b'S', tc(1)), (b'M', ar(1, 0))], None, &[]);
    a.par(BSET_ST0, &[(b'k', 3)]);
    let (mut c, mut bus) = core(Config::lead3(), &a);
    (c.regs_mut().ar[1], c.regs_mut().t[1], c.regs_mut().dp) = (0x0002, 0x0155, 0);
    step(&mut c, &mut bus);
    assert_eq!(c.regs().dp, 0x0155 << 7);
}

/// What a pair of [`a_write_is_noted_by_its_register_whatever_it_writes`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Meets {
    /// Both halves write one register in one phase: the one-write rule's stop.
    Twice,
    /// The halves write different registers: the pair runs and the tripwire counts nothing.
    Apart,
}

/// A pair of [`a_write_is_noted_by_its_register_whatever_it_writes`]: its name, configuration, two halves (pattern
/// and fields), set-up and outcome.
type NotedCase = (
    &'static str,
    Config,
    (&'static str, Vec<(u8, u32)>),
    (&'static str, Vec<(u8, u32)>),
    fn(&mut a_unit::Core),
    Meets,
);

#[test]
fn a_write_is_noted_by_its_register_whatever_it_writes() {
    // the one-write rule (SPRU374G §2.2) \[C:doc\]: a write notes its register whatever the value, so an unchanged
    // register still meets its partner's write and two different registers stay apart. The address-phase rows here
    // load a CPU register with an immediate (SPRU374G chapter 5's Pipeline column: AD); the others run in the execute
    // phase.
    const MOV_K12_BK03: &str = "0001011E kkkkkkkk kkkk0100";
    const MOV_K12_BKC: &str = "0001011E kkkkkkkk kkkk0110";
    const MOV_TA_SSP: &str = "0101001E SSSS1001";
    const MOV_TA_CSR: &str = "0101001E SSSS1100"; // not-a-model-name: an opcode bit pattern
    const MOV_TA_BRC0: &str = "0101001E SSSS1110"; // not-a-model-name: an opcode bit pattern
    const MOV_TA_BRC1: &str = "0101001E SSSS1101"; // not-a-model-name: an opcode bit pattern
    const MOV_SMEM_BSA23: &str = "11011100 MMMMMMMM 0011xx10";
    const MOV_SMEM_BSAC: &str = "11011100 MMMMMMMM 0110xx10";
    const MOV_SMEM_BRC0: &str = "11011100 MMMMMMMM x001xx11";
    const MOV_SMEM_TRN0: &str = "11011100 MMMMMMMM x011xx11";
    const MOV_SMEM_TRN1: &str = "11011100 MMMMMMMM x100xx11";
    const DMAXDIFF: &str = "0001000E ddss1101 aabbxxxj";
    const RPTADD_K4: &str = "0100100E kkkkx010";
    const MOV_X_X: &str = "10010000 XXXXYYYY";
    const POPBOTH: &str = "0101000E YYYY0100";
    // DMAXDIFF AC0, AC1, AC2, AC3, TRNj over AC0 = 5, AC1 = 3: AC0 the greater, so the decision shifted in is 0 (p.
    // 5-226); `M` reads the word at AR0 (0100h)
    let dmaxdiff = |j: u32| (DMAXDIFF, vec![(b's', 0), (b'a', 1), (b'd', 2), (b'b', 3), (b'j', j)]);
    let at_ar0 = |bits: &'static str| (bits, vec![(b'M', ar(0, 0))]);
    let cases: [NotedCase; 17] = [
        (
            "MOV #3, T0 || MOV #3, T0 over T0 = 3",
            Config::lead3(),
            (MOV_K4, vec![(b'k', 3), (b'D', tc(0))]),
            (MOV_K4, vec![(b'k', 3), (b'D', tc(0))]),
            |c| c.regs_mut().t[0] = 3,
            Meets::Twice,
        ),
        (
            "MOV #3, T1 || MOV #3, T1 over T1 = 3",
            Config::lead3(),
            (MOV_K4, vec![(b'k', 3), (b'D', tc(1))]),
            (MOV_K4, vec![(b'k', 3), (b'D', tc(1))]),
            |c| c.regs_mut().t[1] = 3,
            Meets::Twice,
        ),
        (
            "MOV #3, T0 || MOV #5, T3 over T0 = 3",
            Config::lead3(),
            (MOV_K4, vec![(b'k', 3), (b'D', tc(0))]),
            (MOV_K4, vec![(b'k', 5), (b'D', tc(3))]),
            |c| c.regs_mut().t[0] = 3,
            Meets::Apart,
        ),
        (
            "MOV #123h, BK03 || MOV #123h, BK03 over BK03 = 123h (both in the address phase)",
            Config::lead3(),
            (MOV_K12_BK03, vec![(b'k', 0x123)]),
            (MOV_K12_BK03, vec![(b'k', 0x123)]),
            |c| c.regs_mut().bk[0] = 0x123,
            Meets::Twice,
        ),
        (
            "MOV #123h, BK03 || MOV #456h, BK03 over BK03 = 0",
            Config::lead3(),
            (MOV_K12_BK03, vec![(b'k', 0x123)]),
            (MOV_K12_BK03, vec![(b'k', 0x456)]),
            |_| {},
            Meets::Twice,
        ),
        (
            "MOV #10h, BKC || MOV AR1, SSP",
            Config::lead3(),
            (MOV_K12_BKC, vec![(b'k', 0x10)]),
            (MOV_TA_SSP, vec![(b'S', arc(1))]),
            |c| c.regs_mut().ar[1] = 0x3800,
            Meets::Apart,
        ),
        (
            "MOV *AR0, BSA23 || MOV #10h, BKC",
            Config::lead3(),
            at_ar0(MOV_SMEM_BSA23),
            (MOV_K12_BKC, vec![(b'k', 0x10)]),
            |_| {},
            Meets::Apart,
        ),
        (
            "MOV *AR0, TRN0 || DMAXDIFF ..., TRN0 over TRN0 = 0 = *AR0",
            Config::lead3(),
            at_ar0(MOV_SMEM_TRN0),
            dmaxdiff(0),
            |_| {},
            Meets::Twice,
        ),
        (
            "MOV *AR0, TRN0 || DMAXDIFF ..., TRN1 over TRN0 = 0 = *AR0, TRN1 = 2",
            Config::lead3(),
            at_ar0(MOV_SMEM_TRN0),
            dmaxdiff(1),
            |c| c.regs_mut().trn[1] = 2,
            Meets::Apart,
        ),
        (
            "MOV *AR0, BSAC || DMAXDIFF ..., TRN1",
            Config::lead3(),
            at_ar0(MOV_SMEM_BSAC),
            dmaxdiff(1),
            |c| c.regs_mut().trn[1] = 2,
            Meets::Apart,
        ),
        (
            "MOV *AR0, BRC0 || MOV AR1, BRC0 over BRC0 = AR1 = 0 = *AR0",
            Config::lead3(),
            at_ar0(MOV_SMEM_BRC0),
            (MOV_TA_BRC0, vec![(b'S', arc(1))]),
            |_| {},
            Meets::Twice,
        ),
        (
            "MOV *AR0, BRC0 || MOV AR1, BRC1 over BRC0 = 0 = *AR0, AR1 = 7",
            Config::lead3(),
            at_ar0(MOV_SMEM_BRC0),
            (MOV_TA_BRC1, vec![(b'S', arc(1))]),
            |c| c.regs_mut().ar[1] = 7,
            Meets::Apart,
        ),
        (
            "MOV *AR0, TRN1 || MOV AR1, BRC1",
            Config::lead3(),
            at_ar0(MOV_SMEM_TRN1),
            (MOV_TA_BRC1, vec![(b'S', arc(1))]),
            |c| c.regs_mut().ar[1] = 7,
            Meets::Apart,
        ),
        (
            "MOV AR1, CSR || RPTADD CSR, #3 over CSR = 0, AR1 = 10h (RPTADD's write of CSR noted by the comparison)",
            Config::lead3(),
            (MOV_TA_CSR, vec![(b'S', arc(1))]),
            (RPTADD_K4, vec![(b'k', 3)]),
            |c| c.regs_mut().ar[1] = 0x10,
            Meets::Twice,
        ),
        (
            "MOV XAR0, XAR1 || MOV #5, AR7",
            Config::rev2(),
            (MOV_X_X, vec![(b'X', 8), (b'Y', 9)]),
            (MOV_K4, vec![(b'k', 5), (b'D', arc(7))]),
            |_| {},
            Meets::Apart,
        ),
        (
            "MOV XAR0, XAR2 || MOV AR1, SSP",
            Config::rev2(),
            (MOV_X_X, vec![(b'X', 8), (b'Y', 10)]),
            (MOV_TA_SSP, vec![(b'S', arc(1))]),
            |c| c.regs_mut().ar[1] = 0x3800,
            Meets::Apart,
        ),
        (
            "MOV XAR1, XAR0 || POPBOTH XAR7, AR7H 0 before, 5 after",
            Config::rev2(),
            (MOV_X_X, vec![(b'X', 9), (b'Y', 8)]),
            (POPBOTH, vec![(b'Y', 15)]),
            |c| (c.regs_mut().sp, c.regs_mut().ssp) = (0x3000, 0x3800),
            Meets::Apart,
        ),
    ];
    for (what, cfg, (a_bits, a_fields), (b_bits, b_fields), setup, meets) in cases {
        let mut a = Asm::default();
        a.ins(a_bits, &a_fields, None, &[]);
        a.par(b_bits, &b_fields);
        let (mut c, mut bus) = core(cfg, &a);
        (c.regs_mut().ac[0], c.regs_mut().ac[1], c.regs_mut().ar[0]) = (5, 3, 0x0100);
        bus.inner.put_words(0x0100, &[0]);
        bus.inner.put_words(0x3000, &[5]);
        bus.inner.put_words(0x3800, &[5]);
        setup(&mut c);
        let before = *c.regs();
        match meets {
            Meets::Twice => assert!(written_twice(&stop(&mut c, &mut bus)), "{what}"),
            Meets::Apart => {
                step(&mut c, &mut bus);
                assert_eq!(c.tripwires().count(Trip::PairSameDestination), 0, "{what}");
                assert_ne!(*c.regs(), before, "{what}: the pair ran");
            }
        }
    }
}

#[test]
fn a_status_bit_no_write_reaches_is_not_written_twice() {
    // the one-write rule covers the status bits a write reaches ("when both instructions in a parallel pair modify a
    // status bit", SPRU374G §2.2) \[C:doc\]. A read-only bit (`ST2_55` bit 14), CACLR (its flush completes in the
    // write that sets it) and a set of CBERR ("Writing a 1 to the CBERR bit has no effect", SPRU371F §2.10.4.4) take no
    // write, so both halves may name them. A clear of CBERR is a write (L3-PAIR-STATUS [S]; revision 2 stops)
    use ngfxe_cpu_c55x::status::{Place, place};
    const BCLR_ST2: &str = "0100011E kkkk0100";
    const BSET_ST2: &str = "0100011E kkkk0101";
    const BCLR_ST3: &str = "0100011E kkkk0110";
    const BSET_ST3: &str = "0100011E kkkk0111";
    for (cfg, lead3) in [(Config::lead3(), true), (Config::rev2(), false)] {
        let Place::At { reg: 3, bit: caclr } = place(cfg.status, Mode::Caclr) else {
            panic!("CACLR has a place in ST3_55 in both layouts");
        };
        let mut cases = vec![
            (BSET_ST2, 14, false),
            (BCLR_ST2, 14, false),
            (BSET_ST3, u32::from(caclr), false),
            (BSET_ST2, 3, true),
        ];
        // CBERR where the layout places it (revision 2's; the Lead3's layout gives it none)
        if let Place::At { reg: 3, bit } = place(cfg.status, Mode::Cberr) {
            cases.extend([(BSET_ST3, u32::from(bit), false), (BCLR_ST3, u32::from(bit), true)]);
        }
        for (bits, k, twice) in cases {
            let mut a = Asm::default();
            a.ins(bits, &[(b'k', k)], None, &[]);
            a.par(bits, &[(b'k', k)]);
            let (mut c, mut bus) = core(cfg, &a);
            let what = format!("{:?}: {bits} #{k} twice", cfg.status);
            if twice && !lead3 {
                assert!(written_twice(&stop(&mut c, &mut bus)), "{what}");
            } else {
                step(&mut c, &mut bus);
                assert_eq!(c.regs().pc, CODE + 4, "{what}");
                assert_eq!(c.tripwires().count(Trip::PairStatus), u64::from(twice), "{what}");
            }
        }
    }
}

#[test]
fn a_max_or_min_that_keeps_its_register_writes_nothing() {
    // MAX/MIN into a T or AR register: "if src > dst then dst = src" (p. 5-220; MIN's "<", p. 5-229) \[C:doc\]. A tie
    // writes nothing: MAX T0, T1 || MOV #7, T1 over T0 = T1 = 5 writes T1 once and runs
    const MAX: &str = "0010111E SSSSDDDD";
    const MIN: &str = "0011000E SSSSDDDD";
    for bits in [MAX, MIN] {
        let mut a = Asm::default();
        a.ins(bits, &[(b'S', tc(0)), (b'D', tc(1))], None, &[]);
        a.par(MOV_K4, &[(b'k', 7), (b'D', tc(1))]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        (c.regs_mut().t[0], c.regs_mut().t[1]) = (5, 5);
        step(&mut c, &mut bus);
        assert_eq!(c.regs().t[1], 7, "{bits}");
        // the source taken: both halves write T1
        let mut a = Asm::default();
        a.ins(bits, &[(b'S', tc(0)), (b'D', tc(1))], None, &[]);
        a.par(MOV_K4, &[(b'k', 7), (b'D', tc(1))]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        (c.regs_mut().t[0], c.regs_mut().t[1]) = if bits == MAX { (6, 5) } else { (4, 5) };
        assert!(written_twice(&stop(&mut c, &mut bus)), "{bits}");
    }
}

#[test]
fn every_load_of_sp_or_ssp_refuses_a_stack_partner() {
    // SPRU374G §2.2: "Modifying the data stack pointer (SP) or system stack pointer (SSP) in combination with" a push
    // or a pop -- every row that loads SP or SSP, beside PSH AR2
    const MOV_TA_SP: &str = "0101001E SSSS1000"; // not-a-model-name: an opcode bit pattern
    const MOV_TA_SSP: &str = "0101001E SSSS1001";
    const MOV_K16_SP: &str = "01111000 kkkkkkkk kkkkkkkk xxx1000x";
    const MOV_K16_SSP: &str = "01111000 kkkkkkkk kkkkkkkk xxx0001x";
    const MOV_SMEM_SP: &str = "11011100 MMMMMMMM 0111xx10";
    const MOV_SMEM_SSP: &str = "11011100 MMMMMMMM 1000xx10";
    let firsts: [(&str, Vec<(u8, u32)>); 7] = [
        ("0100111E KKKKKKKK", vec![(b'K', 1)]),
        (MOV_TA_SP, vec![(b'S', arc(1))]),
        (MOV_TA_SSP, vec![(b'S', arc(1))]),
        (MOV_K16_SP, vec![(b'k', 0x2000)]),
        (MOV_K16_SSP, vec![(b'k', 0x2800)]),
        (MOV_SMEM_SP, vec![(b'M', ar(0, 0))]),
        (MOV_SMEM_SSP, vec![(b'M', ar(0, 0))]),
    ];
    for (bits, fields) in &firsts {
        let mut a = Asm::default();
        a.ins(bits, fields, None, &[]);
        a.par(PSH, &[(b'S', arc(2))]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        (c.regs_mut().sp, c.regs_mut().ssp, c.regs_mut().ar[0]) = (0x3000, 0x3800, 0x0100);
        assert!(matches!(stop(&mut c, &mut bus), Stop::Pair(_)), "{bits} || PSH");
    }
    // the register forms pair either way round
    for bits in [MOV_TA_SP, MOV_TA_SSP] {
        let mut a = Asm::default();
        a.ins(PSH, &[(b'S', arc(2))], None, &[]);
        a.par(bits, &[(b'S', arc(1))]);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        (c.regs_mut().sp, c.regs_mut().ssp) = (0x3000, 0x3800);
        assert!(matches!(stop(&mut c, &mut bus), Stop::Pair(_)), "PSH || {bits}");
    }
}

#[test]
fn a_two_word_push_or_pop_second_moves_sp_by_two() {
    // the two-word stack rows (PSH/POP dbl(ACx), PSH src1, src2 and POP dst1, dst2; SPRU374G pp. 5-356 to 5-371) move
    // SP by two in the address phase, which the first's execute phase reads
    const PSH_DBL_ACC: &str = "0101000E xxssx111";
    const POP_DBL_ACC: &str = "0101000E xxddx011";
    const PSH_TWO: &str = "0011100E SSSSDDDD";
    const POP_TWO: &str = "0011101E SSSSDDDD";
    // a second: its bits, its fields, and SP as the first's execute phase reads it
    type Second = (&'static str, Vec<(u8, u32)>, u16);
    let seconds: [Second; 4] = [
        (PSH_DBL_ACC, vec![(b's', 0)], 0x2FFE),
        (POP_DBL_ACC, vec![(b'd', 0)], 0x3002),
        (PSH_TWO, vec![(b'S', arc(2)), (b'D', arc(3))], 0x2FFE),
        (POP_TWO, vec![(b'S', arc(2)), (b'D', arc(3))], 0x3002),
    ];
    for (bits, fields, sp) in &seconds {
        let mut a = Asm::default();
        a.ins(MOV_SP_TA, &[(b'D', arc(1))], None, &[]);
        a.par(bits, fields);
        let (mut c, mut bus) = core(Config::lead3(), &a);
        (c.regs_mut().sp, c.regs_mut().ssp) = (0x3000, 0x3800);
        step(&mut c, &mut bus);
        assert_eq!((c.regs().ar[1], c.regs().sp), (*sp, *sp), "MOV SP, AR1 || {bits}");
    }
}

#[test]
fn one_member_s_two_writes_of_one_word_stop_even_with_one_value() {
    // L3-PAIR-ONE-WORD covers the two members' writes only: `MOV AC1, *AR0+, *AR0` (LO and HI of AC1 one value, both
    // at AR0) writes one word twice within one member (SPRU371F §1.6) and stops under both models, alone and as a
    // pair's first member
    const DUAL_STORE: &str = "10000000 mmmmmmnn nnnn10ss";
    for cfg in [Config::lead3(), Config::rev2()] {
        for paired in [false, true] {
            let mut a = Asm::default();
            a.ins(DUAL_STORE, &[(b'm', xy(0, 1)), (b'n', xy(0, 0)), (b's', 1)], None, &[]);
            if paired {
                a.par(MOV_K4, &[(b'k', 7), (b'D', 4)]);
            }
            let (mut c, mut bus) = core(cfg, &a);
            c.regs_mut().ar[0] = 0x0400;
            c.regs_mut().mdp05 = 0x05;
            c.regs_mut().ac[1] = 0x00_1234_1234;
            let what = format!("{:?}, paired {paired}", cfg.page);
            assert!(
                matches!(stop(&mut c, &mut bus), Stop::Invalid(w) if w.contains("written twice")),
                "{what}"
            );
        }
    }
}

#[test]
fn a_pair_reads_before_it_writes() {
    // MOV AR1, AR2 || MOV AR2, AR1: a swap
    let mut a = Asm::default();
    a.ins(MOV_SRC_DST, &[(b'S', 9), (b'D', 10)], None, &[]);
    a.par(MOV_SRC_DST, &[(b'S', 10), (b'D', 9)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.regs_mut().ar[1] = 0x1111;
    c.regs_mut().ar[2] = 0x2222;
    run(&mut c, &mut bus, 1);
    assert_eq!((c.regs().ar[1], c.regs().ar[2]), (0x2222, 0x1111));
    assert_eq!(c.tripwires().count(Trip::PairSameDestination), 0);
    // MOV #5, AR2 || PSH AR2: the push stores the old AR2
    let mut a = Asm::default();
    a.ins(MOV_K4, &[(b'k', 5), (b'D', 10)], None, &[]);
    a.par(PSH, &[(b'S', 10)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.regs_mut().ar[2] = 0x2222;
    c.regs_mut().sp = 0x3000;
    run(&mut c, &mut bus, 1);
    assert_eq!((bus.word(0x2FFF), c.regs().ar[2]), (Some(0x2222), 5));
    // MOV #1, AR3 || MOV #2, AR3: one register written twice in the execute phase stops (SPRU374G §2.2)
    let mut a = Asm::default();
    a.ins(MOV_K4, &[(b'k', 1), (b'D', 11)], None, &[]);
    a.par(MOV_K4, &[(b'k', 2), (b'D', 11)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    assert_eq!(c.step(&mut bus), ngfxe_cpu_c55x::Step::Stopped);
    assert!(matches!(c.take_stop().unwrap().stop, Stop::Invalid(_)));
    // B L16 || B L16: both halves change the flow
    let mut a = Asm::default();
    a.ins(B_L16, &[(b'L', 0)], None, &[]);
    a.par(B_L16, &[(b'L', 0)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    assert_eq!(c.step(&mut bus), ngfxe_cpu_c55x::Step::Stopped);
    assert!(matches!(c.take_stop().unwrap().stop, Stop::Pair(_)));
}

#[test]
fn a_pair_of_status_bit_writes_touches_two_resources() {
    const BSET_ST0: &str = "0100011E kkkk0001";
    const BCLR_ST0: &str = "0100011E kkkk0000";
    // BSET #9, ST0_55 || BSET #10, ST0_55: two bits of one register, the Lead3's TC1 and TC2 (L3-ST0-LAYOUT), cleared
    // first: both set, no conflict
    let mut a = Asm::default();
    a.ins(BSET_ST0, &[(b'k', 9)], None, &[]);
    a.par(BSET_ST0, &[(b'k', 10)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    set_lead3(c.regs_mut(), Mode::Tc1, false);
    set_lead3(c.regs_mut(), Mode::Tc2, false);
    run(&mut c, &mut bus, 1);
    assert!(c.mode(Mode::Tc1) && c.mode(Mode::Tc2));
    assert_eq!(c.tripwires().count(Trip::PairSameDestination), 0);
    // BSET #9 || BCLR #9: one bit written by both halves (SPRU374G §2.2). Under the Lead3 the second's value stands
    // and the pair-status tripwire counts it (L3-PAIR-STATUS [S]); revision 2 stops
    let mut a = Asm::default();
    a.ins(BSET_ST0, &[(b'k', 9)], None, &[]);
    a.par(BCLR_ST0, &[(b'k', 9)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    set_lead3(c.regs_mut(), Mode::Tc1, false);
    run(&mut c, &mut bus, 1);
    assert!(!c.mode(Mode::Tc1), "the second's clear stands");
    assert_eq!(c.tripwires().count(Trip::PairStatus), 1);
    let mut a = Asm::default();
    a.ins(BCLR_ST0, &[(b'k', 9)], None, &[]);
    a.par(BSET_ST0, &[(b'k', 9)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 1);
    assert!(c.mode(Mode::Tc1), "the second's set stands");
    let mut a = Asm::default();
    a.ins(BSET_ST0, &[(b'k', 9)], None, &[]);
    a.par(BCLR_ST0, &[(b'k', 9)]);
    let (mut c, mut bus) = core_with(Config::rev2(), &a.bytes);
    assert_eq!(c.step(&mut bus), ngfxe_cpu_c55x::Step::Stopped);
    assert!(matches!(c.take_stop().unwrap().stop, Stop::Invalid(_)));
}

#[test]
fn a_pairs_second_half_entered_alone_trips() {
    let mut a = Asm::default();
    a.ins(NOP, &[], None, &[]);
    a.par(MOV_K4, &[(b'k', 3), (b'D', 9)]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.force_pc(CODE + 1);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().ar[1], 3);
    assert_eq!(c.tripwires().count(Trip::PairSecondAlone), 1);
}

#[test]
fn one_data_word_written_twice_stops() {
    // SPRU371F §1.6 note: "In the event of a dual data write to the same address, the result is undefined". MOV AC0,
    // *AR1, *AR1 (Xmem = LO(AC0), Ymem = HI(AC0) at one address) stops; two addresses run
    const MOV_S_X_Y: &str = "10000000 mmmmmmnn nnnn10ss";
    for (n, stops) in [(0x08u32, true), (0x10, false)] {
        let mut a = Asm::default();
        a.ins(MOV_S_X_Y, &[(b'm', 0x08), (b'n', n), (b's', 0)], None, &[]);
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        c.regs_mut().ar[1] = 0x3000;
        c.regs_mut().ar[2] = 0x3001;
        let stopped = c.step(&mut bus) == ngfxe_cpu_c55x::Step::Stopped;
        assert_eq!(stopped, stops, "Ymem {n:#x}");
        if stops {
            assert!(matches!(c.take_stop().unwrap().stop, Stop::Invalid(_)));
        }
    }
}
