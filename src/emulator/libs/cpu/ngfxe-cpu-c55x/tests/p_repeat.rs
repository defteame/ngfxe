// SPDX-License-Identifier: MPL-2.0

//! The repeats, hand-derived from SPRU374G pp. 5-389 to 5-412 and SPRU371F §2.7.1, §2.9, §2.10.2.2: single repeats and
//! CSR, `RPTCC`'s table, the two block-repeat levels (Table 2-11's codes), the C54x-compatible level 0 with BRAF, what
//! may end a loop or be repeated, nested repeats interrupted at every boundary, and the BRC and local-queue tripwires.

mod support;

use ngfxe_cpu_c55x::{BareBus, Config, Lead3, Mode, PageModel, StackMode, Step, Stop, Trip};
use ngfxe_isa_c55x::table::Qual;
use support::p_unit::{c54_config, handler, lower, raise, ready, set, stop_of};
use support::{Asm, CODE, core_with, run};

const NOP: &str = "0010000E";
const AADD_SP: &str = "0100111E KKKKKKKK";
const RPT_K8: &str = "0100110E kkkkkkkk";
const RPT_K16: &str = "0000110E kkkkkkkk kkkkkkkk";
const RPT_CSR: &str = "0100100E xxxxx000";
const RPTADD_TA: &str = "0100100E SSSSx001";
const RPTADD_K: &str = "0100100E kkkkx010";
const RPTSUB_K: &str = "0100100E kkkkx011";
const RPTCC: &str = "0000000E xCCCCCCC kkkkkkkk";
const RPTB: &str = "0000111E llllllll llllllll";
const RPTBLOCAL: &str = "0100101E 1lllllll";
const MOV_BRC0: &str = "0001011E kkkkkkkk kkkk1001";
const MOV_BRC1: &str = "0001011E kkkkkkkk kkkk1010";
const MOV_CSR: &str = "0001011E kkkkkkkk kkkk1000";
const POP: &str = "0101000E DDDDx010";

/// `AADD #-1, SP`, the iteration counter: each run moves SP (and SSP in the 32-bit stack) down by one.
fn dec(a: &mut Asm) {
    a.ins(AADD_SP, &[(b'K', 0xFF)], None, &[]);
}

/// A native-mode core (C54CM = 0) on `code` with SP = 3000h, SSP = 3800h.
fn native(code: &[u8]) -> (Lead3<BareBus>, BareBus) {
    let (mut c, bus) = core_with(Config::lead3(), code);
    set(&mut c, Mode::C54cm, false);
    c.regs_mut().sp = 0x3000;
    c.regs_mut().ssp = 0x3800;
    (c, bus)
}

/// A C54x-compatible core ([`c54_config`], C54CM = 1) on `code` with SP = 3000h, SSP = 3800h.
fn c54(code: &[u8]) -> (Lead3<BareBus>, BareBus) {
    let (mut c, bus) = core_with(c54_config(), code);
    set(&mut c, Mode::C54cm, true);
    assert!(c.mode(Mode::C54cm));
    c.regs_mut().sp = 0x3000;
    c.regs_mut().ssp = 0x3800;
    (c, bus)
}

/// Runs until the pc is `end`; the steps taken.
fn to(c: &mut Lead3<BareBus>, bus: &mut BareBus, end: u32) -> usize {
    let mut n = 0;
    while c.regs().pc != end {
        assert_eq!(c.step(bus), Step::Ran, "{:?}", c.stopped());
        n += 1;
        assert!(n < 10_000, "runaway");
    }
    n
}

#[test]
fn a_single_repeat_runs_its_bundle_count_plus_one_times() {
    // RPT #3; AADD #-1, SP: four runs; RPTC 0 at the end (p. 5-390); each run costs the instruction again
    for (bits, k) in [(RPT_K8, 3u32), (RPT_K16, 3)] {
        let mut a = Asm::default();
        a.ins(bits, &[(b'k', k)], None, &[]);
        dec(&mut a);
        let end = a.here(CODE);
        let (mut c, mut bus) = native(&a.bytes);
        let steps = to(&mut c, &mut bus, end);
        assert_eq!(
            (c.regs().sp, c.regs().rptc, c.regs().loop_ctx),
            (0x3000 - 4, 0, 0),
            "{bits}"
        );
        assert_eq!((steps, c.instret(), c.cycles()), (5, 5, 5), "{bits}");
    }
    // RPT CSR: CSR + 1 runs (p. 5-392); RPTADD CSR, #2 and RPTADD CSR, T1 load RPTC from CSR, then add (pp.
    // 5-395/5-396); RPTSUB CSR, #1 subtracts (p. 5-411)
    for (bits, fields, csr_after) in [
        (RPT_CSR, vec![], 2u16),
        (RPTADD_K, vec![(b'k', 2)], 4),
        (RPTADD_TA, vec![(b'S', 5)], 2 + 7),
        (RPTSUB_K, vec![(b'k', 1)], 1),
    ] {
        let mut a = Asm::default();
        a.ins(MOV_CSR, &[(b'k', 2)], None, &[]);
        a.ins(bits, &fields, None, &[]);
        dec(&mut a);
        let end = a.here(CODE);
        let (mut c, mut bus) = native(&a.bytes);
        c.regs_mut().t[1] = 7;
        to(&mut c, &mut bus, end);
        assert_eq!((c.regs().sp, c.regs().csr), (0x3000 - 3, csr_after), "{bits}");
    }
    // a repeated pair runs both halves each time; the RPT's own partner runs once
    let mut a = Asm::default();
    a.ins(RPT_K8, &[(b'k', 2)], None, &[]);
    a.par("0011110E kkkkDDDD", &[(b'k', 9), (b'D', 12)]); // || MOV #9, AR4: once
    dec(&mut a);
    a.par("0011110E kkkkDDDD", &[(b'k', 3), (b'D', 11)]); // AADD #-1, SP || MOV #3, AR3: three times
    let end = a.here(CODE);
    let (mut c, mut bus) = native(&a.bytes);
    c.regs_mut().ar[3] = 0;
    to(&mut c, &mut bus, end);
    let r = c.regs();
    assert_eq!((r.sp, r.ar[3], r.ar[4], c.instret()), (0x3000 - 3, 3, 9, 2 + 3 * 2));
}

#[test]
fn what_cannot_be_repeated_stops() {
    // Table 1-4: a branch, a status-bit write, and a four-byte opcode with *(#k23) (the dagger)
    let mut cases: Vec<Asm> = Vec::new();
    let mut a = Asm::default();
    a.ins(RPT_K8, &[(b'k', 1)], None, &[]);
    a.ins("0100101E 0LLLLLLL", &[(b'L', 0)], None, &[]);
    cases.push(a);
    let mut a = Asm::default();
    a.ins(RPT_K8, &[(b'k', 1)], None, &[]);
    a.ins("0100011E kkkk0001", &[(b'k', 9)], None, &[]);
    cases.push(a);
    let mut a = Asm::default();
    a.ins(RPT_K8, &[(b'k', 1)], None, &[]);
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', 0x31), (b'K', 1)],
        Some(0x2000),
        &[],
    );
    cases.push(a);
    for a in cases {
        let (mut c, mut bus) = native(&a.bytes);
        assert!(matches!(stop_of(&mut c, &mut bus, 2), Stop::Invalid(_)));
    }
    // the same MOV K16 through *abs16(#k16) repeats
    let mut a = Asm::default();
    a.ins(RPT_K8, &[(b'k', 1)], None, &[]);
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', 0x11), (b'K', 1)],
        Some(0x2000),
        &[],
    );
    let end = a.here(CODE);
    let (mut c, mut bus) = native(&a.bytes);
    to(&mut c, &mut bus, end);
}

/// `RPTCC #7, AR1 != #0; POP AR1` over a stack holding `words`: (RPTC, CSR, SP, AR1) after it.
fn rptcc(words: &[u16], ar1: u16) -> (u16, u16, u16, u16) {
    let mut a = Asm::default();
    a.ins(RPTCC, &[(b'C', 0x19), (b'k', 7)], None, &[]); // cond 001 1001: AR1 != #0
    a.ins(POP, &[(b'D', 9)], None, &[]);
    let end = a.here(CODE);
    let (mut c, mut bus) = native(&a.bytes);
    for (i, w) in words.iter().enumerate() {
        bus.load((0x3000 + i as u32) * 2, &w.to_be_bytes());
    }
    c.regs_mut().ar[1] = ar1;
    to(&mut c, &mut bus, end);
    let r = c.regs();
    (r.rptc, r.csr, r.sp, r.ar[1])
}

#[test]
fn rptcc_follows_its_page_table() {
    // RPTC(15-8) keeps the condition code, 19h ("untouched during the instruction execution", p. 5-408). AR1 = 1, 4,
    // 2, 0 fails the 4th iteration of 8: RPTC(7-0) 5 not performed, CSR 4, and the failing iteration's address phase
    // and the 4 behind it moved SP (p. 5-409's table; "they may have modified the pointer registers")
    assert_eq!(rptcc(&[4, 2, 0, 9, 9, 9, 9, 9], 1), (0x1905, 4, 0x3000 + 3 + 5, 0));
    // failing at the 8th (the last)
    assert_eq!(rptcc(&[1, 1, 1, 1, 1, 1, 0, 9], 1), (0x1901, 0, 0x3000 + 7 + 1, 0));
    // at the 1st: RPTC(7-0) = RPTCinit + 1
    assert_eq!(rptcc(&[9; 8], 0), (0x1908, 4, 0x3000 + 5, 0));
    // never
    assert_eq!(rptcc(&[1; 8], 1), (0x1900, 0, 0x3000 + 8, 1));
}

#[test]
fn rptccs_failing_iteration_still_stores() {
    // RPTCC #9, T0 != #0 over MOV T0, *AR2+:: SUB #1, T0 with T0 = 3: 3, 2, 1 stored; the fourth tests false and still
    // stores 0 (p. 5-409: "the store-to-memory instruction is executed once more than other processing instructions
    // updating CPU registers") but skips its SUB. AR2 moves for it and the 4 behind; RPTC(7-0) 7, CSR 4
    let mut a = Asm::default();
    a.ins(RPTCC, &[(b'C', 0x14), (b'k', 9)], None, &[]); // cond 001 0100: T0 != #0
    a.ins(
        "1100SSSS MMMMMMMM",
        &[(b'S', 4), (b'M', 2 << 5 | 0b0001 << 1 | 1)],
        None,
        &[],
    );
    a.par("0100001E kkkkDDDD", &[(b'k', 1), (b'D', 4)]);
    let end = a.here(CODE);
    let (mut c, mut bus) = native(&a.bytes);
    bus.load(0x0500 * 2, &[0xEE; 8]);
    c.regs_mut().t[0] = 3;
    c.regs_mut().ar[2] = 0x0500;
    to(&mut c, &mut bus, end);
    let stored: Vec<u16> = (0x0500..0x0504)
        .map(|w| c.peek(&mut bus, w).expect("a data word"))
        .collect();
    assert_eq!(stored, vec![3, 2, 1, 0]);
    let r = c.regs();
    assert_eq!((r.t[0], r.ar[2], r.rptc, r.csr), (0, 0x0508, 0x1407, 4));
}

/// `MOV #b0, BRC0; MOV #b1, BRC1; RPTB outer; AADD; RPTBLOCAL inner; AADD; inner: AADD; outer: NOP`.
fn nested(b0: u32, b1: u32) -> (Vec<u8>, u32) {
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', b0)], None, &[]);
    a.ins(MOV_BRC1, &[(b'k', b1)], None, &[]);
    // RPTB (3 bytes), body: AADD (2), RPTBLOCAL (2), AADD (2), AADD (2), NOP (1): REA0 = the NOP, 8 bytes on
    a.ins(RPTB, &[(b'l', 8)], None, &[]);
    dec(&mut a);
    a.ins(RPTBLOCAL, &[(b'l', 2)], None, &[]); // REA1 = the second AADD
    dec(&mut a);
    dec(&mut a);
    a.ins(NOP, &[], None, &[]);
    let end = a.here(CODE);
    (a.bytes, end)
}

#[test]
fn block_repeats_nest_two_levels() {
    // outer BRC0 + 1 = 2 iterations, inner BRS1 + 1 = 3 per outer (BRC1 reloaded from BRS1 by each RPTBLOCAL)
    let (code, end) = nested(1, 2);
    let (mut c, mut bus) = native(&code);
    // into the inner loop: level 0 external, level 1 local (Table 2-11 code 8)
    for _ in 0..5 {
        run(&mut c, &mut bus, 1);
    }
    assert_eq!(c.regs().loop_ctx, 8);
    to(&mut c, &mut bus, end);
    let r = c.regs();
    assert_eq!(r.sp, 0x3000 - 2 * (1 + 3 * 2));
    assert_eq!((r.brc, r.brs1, r.loop_ctx), ([0, 0], 2, 0));
    assert_eq!((r.rsa[0], r.rea[0]), (CODE + 9, CODE + 17));
    assert_eq!((r.rsa[1], r.rea[1]), (CODE + 13, CODE + 15));
    // local in local: code 9; RPTB inside RPTBLOCAL has no code; a third level stops
    let mut a = Asm::default();
    a.ins(RPTBLOCAL, &[(b'l', 4)], None, &[]);
    a.ins(RPTBLOCAL, &[(b'l', 0)], None, &[]);
    dec(&mut a);
    dec(&mut a);
    let (mut c, mut bus) = native(&a.bytes);
    run(&mut c, &mut bus, 2);
    assert_eq!(c.regs().loop_ctx, 9);
    for (inner, third) in [(RPTB, false), (RPTBLOCAL, true)] {
        let mut a = Asm::default();
        a.ins(RPTBLOCAL, &[(b'l', 7)], None, &[]);
        a.ins(inner, &[(b'l', 3)], None, &[]);
        if third {
            a.ins(RPTBLOCAL, &[(b'l', 0)], None, &[]);
        }
        dec(&mut a);
        dec(&mut a);
        let (mut c, mut bus) = native(&a.bytes);
        assert!(matches!(stop_of(&mut c, &mut bus, 4), Stop::Invalid(_)), "{inner}");
    }
}

#[test]
fn a_branch_out_of_a_loop_ends_it_and_one_within_does_not() {
    // RPTB end (BRC0 = 5); BCC out, TC1; AADD; end: AADD; out: NOP
    for (tc1, sp, ctx) in [(true, 0x3000u16, 0u8), (false, 0x3000 - 12, 0)] {
        let mut a = Asm::default();
        a.ins(MOV_BRC0, &[(b'k', 5)], None, &[]);
        a.ins(RPTB, &[(b'l', 5)], None, &[]);
        a.ins("0000010E xCCCCCCC LLLLLLLL", &[(b'C', 0x64), (b'L', 4)], None, &[]); // to `out`
        dec(&mut a);
        dec(&mut a);
        let out = a.here(CODE);
        a.ins(NOP, &[], None, &[]);
        let (mut c, mut bus) = native(&a.bytes);
        set(&mut c, Mode::Tc1, tc1);
        to(&mut c, &mut bus, out);
        assert_eq!((c.regs().sp, c.regs().loop_ctx), (sp, ctx), "TC1 {tc1}");
    }
    // a backward branch within the loop keeps it (RPTB allows it; RPTBLOCAL forbids it, p. 5-399)
    for (bits, stops) in [(RPTB, false), (RPTBLOCAL, true)] {
        let mut a = Asm::default();
        let local = bits == RPTBLOCAL;
        a.ins(bits, &[(b'l', 5)], None, &[]); // the loop: AADD, BCC (3 bytes), and the NOP last
        let top = a.here(CODE);
        dec(&mut a);
        // BCC top, T0 != #0 (T0 = 0: not taken, but a backward target)
        a.ins(
            "0000010E xCCCCCCC LLLLLLLL",
            &[(b'C', 0x14), (b'L', (top.wrapping_sub(a.here(CODE) + 3)) & 0xFF)],
            None,
            &[],
        );
        a.ins(NOP, &[], None, &[]);
        let end = a.here(CODE);
        let (mut c, mut bus) = native(&a.bytes);
        c.regs_mut().t[0] = 1;
        if stops {
            assert!(
                matches!(stop_of(&mut c, &mut bus, 4), Stop::Invalid(_)),
                "local: {local}"
            );
        } else {
            c.regs_mut().brc[0] = 0;
            let mut n = 0;
            // T0 != 0 loops back to `top`; clearing T0 after 9 steps lets it out
            while c.regs().pc != end {
                assert_eq!(c.step(&mut bus), Step::Ran);
                n += 1;
                if n == 9 {
                    c.regs_mut().t[0] = 0;
                }
            }
            assert_eq!(c.regs().loop_ctx, 0, "the loop ended at its own end");
        }
    }
}

#[test]
fn a_pair_with_two_program_flow_effects_stops() {
    // a taken branch or return with a repeat's setup, or two repeats, in one pair: no page gives the next fetch and
    // loop context [U], so the pair stops (as in the N-version reference); a conditional return not taken beside a
    // repeat runs
    const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
    const RETCC: &str = "0000001E xCCCCCCC xxxxxxxx";
    const TC1: u32 = 0x64;
    let stops = |a: &Asm| {
        let (mut c, mut bus) = native(&a.bytes);
        matches!(stop_of(&mut c, &mut bus, 1), Stop::Pair(_))
    };
    // B L16 || RPT #3
    let mut a = Asm::default();
    a.ins(B_L16, &[(b'L', 0x20)], None, &[]);
    a.par(RPT_K8, &[(b'k', 3)]);
    assert!(stops(&a), "B || RPT");
    // RPTB || B L16 (the repeat first)
    let mut a = Asm::default();
    a.ins(RPTB, &[(b'l', 4)], None, &[]);
    a.par(B_L16, &[(b'L', 0x20)]);
    assert!(stops(&a), "RPTB || B");
    // RPT #1 || RPTB
    let mut a = Asm::default();
    a.ins(RPT_K8, &[(b'k', 1)], None, &[]);
    a.par(RPTB, &[(b'l', 4)]);
    assert!(stops(&a), "RPT || RPTB");
    // RETCC TC1 || RPTB: taken, a stop; not taken, the loop set up and the pair's end next
    for (tc1, stop) in [(true, true), (false, false)] {
        let mut a = Asm::default();
        a.ins(RETCC, &[(b'C', TC1)], None, &[]);
        a.par(RPTB, &[(b'l', 4)]);
        let end = a.here(CODE);
        let (mut c, mut bus) = native(&a.bytes);
        set(&mut c, Mode::Tc1, tc1);
        if stop {
            assert!(
                matches!(stop_of(&mut c, &mut bus, 1), Stop::Pair(_)),
                "RETCC taken || RPTB"
            );
        } else {
            assert_eq!(c.step(&mut bus), Step::Ran);
            assert_eq!((c.regs().pc, c.regs().loop_ctx & 0x0F, c.regs().rsa[0]), (end, 2, end));
        }
    }
}

#[test]
fn what_cannot_end_a_loop_stops() {
    // RPT as a loop's last instruction; a standalone XCC as its last (p. 5-399)
    for last in [(RPT_K8, vec![(b'k', 1)]), ("10010110 0CCCCCCC", vec![(b'C', 0x64)])] {
        let mut a = Asm::default();
        a.ins(RPTB, &[(b'l', 2)], None, &[]);
        dec(&mut a);
        a.ins(last.0, &last.1, None, &[]);
        dec(&mut a);
        let (mut c, mut bus) = native(&a.bytes);
        assert!(matches!(stop_of(&mut c, &mut bus, 4), Stop::Invalid(_)), "{}", last.0);
    }
}

#[test]
fn rptc_through_its_mmr_under_a_single_repeat_stops() {
    // SPRU374G p. 5-390: RPTC "must not be accessed when it is being decremented in the repeat single mechanism" [U]:
    // the repeated instruction's write of MMR 44h stops; the same store outside a repeat runs
    let store = |a: &mut Asm| {
        a.ins(
            "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', 0x11), (b'K', 7)],
            Some(0x44),
            &[],
        );
    };
    let mut a = Asm::default();
    a.ins(RPT_K8, &[(b'k', 3)], None, &[]);
    store(&mut a);
    let (mut c, mut bus) = native(&a.bytes);
    assert!(matches!(stop_of(&mut c, &mut bus, 3), Stop::Invalid(_)));
    let mut a = Asm::default();
    store(&mut a);
    let (mut c, mut bus) = native(&a.bytes);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().rptc, 7);
}

#[test]
fn rptc_read_through_its_mmr_under_a_single_repeat() {
    // L3-RPTC-READ: a repeated MOV *AR3, *AR2+ with AR3 on MMR 44h stores the iterations left after each, as the reset
    // handler of the Series 30 builds reads it on the way through data words 0x40 and on; revision 2 stops
    let mut a = Asm::default();
    a.ins(RPT_K8, &[(b'k', 3)], None, &[]);
    a.bytes.extend_from_slice(&[0x80, 0x61, 0x14]); // MOV *AR3, *AR2+
    for cfg in [Config::lead3(), Config::rev2()] {
        let lead3 = cfg.page == PageModel::Lead3Mdp;
        let (mut c, mut bus) = core_with(cfg, &a.bytes);
        let r = c.regs_mut();
        (r.ar[2], r.ar[3]) = (0x0500, 0x0044);
        if lead3 {
            run(&mut c, &mut bus, 5);
            let left: Vec<u16> = (0x0500..0x0504).map(|w| bus.word(w).unwrap()).collect();
            assert_eq!(left, [3, 2, 1, 0]);
            assert_eq!((c.regs().rptc, c.regs().loop_ctx), (0, 0));
        } else {
            assert!(matches!(stop_of(&mut c, &mut bus, 3), Stop::Invalid(_)));
        }
    }
}

#[test]
fn level_0_s_end_with_level_1_active_elsewhere_stops() {
    // loops that do not nest (level 1 active, its REA elsewhere, the pc at REA0), which only a restored context or a
    // rewritten REA1 makes: no page says what the loop does [U]
    let mut a = Asm::default();
    for _ in 0..4 {
        a.ins(NOP, &[], None, &[]);
    }
    let (mut c, mut bus) = native(&a.bytes);
    let r = c.regs_mut();
    r.loop_ctx = 7;
    (r.rsa, r.rea, r.brc) = ([CODE, 0x9000], [CODE + 2, 0x9004], [1, 1]);
    assert!(matches!(stop_of(&mut c, &mut bus, 4), Stop::Invalid(_)));
    assert_eq!(c.regs().pc, CODE + 2);
    // level 1 ending on the same last instruction is the nest's own case: both levels decide there [S]
    let (mut c, mut bus) = native(&a.bytes);
    let r = c.regs_mut();
    r.loop_ctx = 7;
    (r.rsa, r.rea, r.brc) = ([CODE, CODE + 1], [CODE + 2, CODE + 2], [0, 0]);
    to(&mut c, &mut bus, CODE + 3);
    assert_eq!(c.regs().loop_ctx, 0);
}

#[test]
fn a_branch_into_level_1_and_out_of_level_0_stops() {
    // a branch into level 1's code but out of level 0's: loops that do not nest (only a restored context or a
    // rewritten RSA/REA makes them), and no page says which loop the branch leaves [U]. Landing outside both ends both
    // (p. 5-397); inside both keeps them. B L16 +1 skips one NOP
    let mut a = Asm::default();
    a.ins("0000011E LLLLLLLL LLLLLLLL", &[(b'L', 1)], None, &[]);
    for _ in 0..4 {
        a.ins(NOP, &[], None, &[]);
    }
    for (rsa, rea, want) in [
        ([0x9000, CODE], [0x9004, CODE + 6], None),
        ([0x9000, 0x9000], [0x9004, 0x9002], Some(0)),
        ([CODE, CODE], [CODE + 6, CODE + 6], Some(7)),
    ] {
        let (mut c, mut bus) = native(&a.bytes);
        let r = c.regs_mut();
        r.loop_ctx = 7;
        (r.rsa, r.rea, r.brc) = (rsa, rea, [1, 1]);
        match want {
            None => {
                assert!(
                    matches!(stop_of(&mut c, &mut bus, 1), Stop::Invalid(_)),
                    "{rsa:X?} {rea:X?}"
                );
                assert_eq!(c.regs().pc, CODE);
            }
            Some(ctx) => {
                assert_eq!(c.step(&mut bus), Step::Ran);
                assert_eq!((c.regs().pc, c.regs().loop_ctx), (CODE + 4, ctx), "{rsa:X?} {rea:X?}");
            }
        }
    }
}

#[test]
fn the_c54_mode_uses_level_0_and_braf() {
    // C54CM = 1: RPTB sets BRAF; the loop runs BRC0 + 1 times; BRAF clears at the end
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 2)], None, &[]);
    a.ins(RPTB, &[(b'l', 2)], None, &[]);
    dec(&mut a);
    dec(&mut a);
    let end = a.here(CODE);
    let (mut c, mut bus) = c54(&a.bytes);
    run(&mut c, &mut bus, 2);
    assert!(
        c.mode(Mode::Braf) && c.regs().loop_ctx == 0,
        "BRAF, not the loop context"
    );
    to(&mut c, &mut bus, end);
    assert_eq!((c.regs().sp, c.mode(Mode::Braf)), (0x3000 - 6, false));
    // clearing BRAF (BCLR k4, STx_55 at BRAF's place in the layout), or writing 0 to BRC0, stops it at its end
    // (SPRU371F §2.10.2.2)
    let ngfxe_cpu_c55x::Place::At { reg, bit } = ngfxe_cpu_c55x::status::place(c54_config().status, Mode::Braf) else {
        panic!("BRAF has a place")
    };
    const BCLR: [&str; 4] = [
        "0100011E kkkk0000",
        "0100011E kkkk0010",
        "0100011E kkkk0100",
        "0100011E kkkk0110",
    ];
    for stopper in [
        (BCLR[usize::from(reg)], vec![(b'k', u32::from(bit))]),
        (MOV_BRC0, vec![(b'k', 0)]),
    ] {
        let mut a = Asm::default();
        a.ins(MOV_BRC0, &[(b'k', 5)], None, &[]);
        a.ins(RPTB, &[(b'l', if stopper.0 == MOV_BRC0 { 3 } else { 2 })], None, &[]);
        a.ins(stopper.0, &stopper.1, None, &[]);
        dec(&mut a);
        let end = a.here(CODE);
        let (mut c, mut bus) = c54(&a.bytes);
        to(&mut c, &mut bus, end);
        assert_eq!(c.regs().sp, 0x3000 - 1, "{}: one iteration", stopper.0);
    }
    // a branch out does not end a C54 loop; passing its last instruction again goes back (the C54x convention)
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 1)], None, &[]);
    a.ins(RPTB, &[(b'l', 3)], None, &[]); // the loop: B (3 bytes), then the AADD last
    a.ins("0000011E LLLLLLLL LLLLLLLL", &[(b'L', 2)], None, &[]); // B past the loop's last AADD, to `after`
    dec(&mut a);
    let after = a.here(CODE);
    a.ins(NOP, &[], None, &[]);
    let (mut c, mut bus) = c54(&a.bytes);
    to(&mut c, &mut bus, after);
    assert!(c.mode(Mode::Braf), "still active");
}

#[test]
fn a_c54_loop_runs_its_last_iteration_with_braf_clear() {
    // SPRU371F §2.10.2.2: "The last instruction of the loop enters the decode phase, and BRC0 is decremented to 0. BRAF
    // is automatically cleared one cycle later", and the last iteration still runs
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 2)], None, &[]);
    a.ins(RPTB, &[(b'l', 2)], None, &[]);
    let top = a.here(CODE);
    dec(&mut a);
    dec(&mut a);
    let end = a.here(CODE);
    let (mut c, mut bus) = c54(&a.bytes);
    // MOV and RPTB, the first iteration, the second's first instruction
    run(&mut c, &mut bus, 2 + 2 + 1);
    assert_eq!((c.regs().brc[0], c.mode(Mode::Braf)), (1, true));
    // the second iteration's last instruction takes BRC0 to 0: BRAF clears, the loop goes back for its last iteration
    run(&mut c, &mut bus, 1);
    assert_eq!(
        (c.regs().brc[0], c.mode(Mode::Braf), c.regs().pc, c.regs().sp),
        (0, false, top, 0x3000 - 4)
    );
    to(&mut c, &mut bus, end);
    assert_eq!(
        (c.regs().sp, c.mode(Mode::Braf)),
        (0x3000 - 6, false),
        "three iterations"
    );
    // the decision is taken as the last instruction begins: its own clear of BRAF ends the loop at the next pass,
    // not at this one ("you must insert 5 or 6 cycles between the instruction that clears BRAF and the last
    // instruction", §2.10.2.2)
    let ngfxe_cpu_c55x::Place::At { reg, bit } = ngfxe_cpu_c55x::status::place(c54_config().status, Mode::Braf) else {
        panic!("BRAF has a place")
    };
    let bclr = [
        "0100011E kkkk0000",
        "0100011E kkkk0010",
        "0100011E kkkk0100",
        "0100011E kkkk0110",
    ];
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 5)], None, &[]);
    a.ins(RPTB, &[(b'l', 2)], None, &[]);
    dec(&mut a);
    a.ins(bclr[usize::from(reg)], &[(b'k', u32::from(bit))], None, &[]);
    let end = a.here(CODE);
    let (mut c, mut bus) = c54(&a.bytes);
    to(&mut c, &mut bus, end);
    assert_eq!((c.regs().sp, c.regs().brc[0]), (0x3000 - 2, 4), "two iterations");
}

/// Vector 5's handler for the repeat tests: saves RPTC (with `save_rptc`), runs its own repeat, restores RPTC and
/// returns (SPRU374G p. 5-409: "saving and restoring the RPTC content in ISRs").
fn isr(bus: &mut BareBus, save_rptc: bool) {
    let mut a = Asm::default();
    let rptc = 0x44 << 1;
    if save_rptc {
        a.ins("10110101 MMMMMMMM", &[(b'M', rptc)], None, &[Qual::Mmap]); // PSH mmap(@RPTC)
    }
    a.ins(RPT_K8, &[(b'k', 2)], None, &[]);
    a.ins(NOP, &[], None, &[]);
    if save_rptc {
        a.ins("10111011 MMMMMMMM", &[(b'M', rptc)], None, &[Qual::Mmap]); // POP mmap(@RPTC)
    }
    a.ins("0100100E xxxxx101", &[], None, &[]);
    bus.load(handler(5), &a.bytes);
}

/// The program interrupted: a single repeat, then the nested block repeats.
fn program() -> (Vec<u8>, u32) {
    let mut a = Asm::default();
    a.ins(MOV_CSR, &[(b'k', 3)], None, &[]);
    a.ins(RPT_CSR, &[], None, &[]);
    dec(&mut a);
    let (nest, _) = nested(1, 2);
    a.bytes.extend_from_slice(&nest);
    let end = a.here(CODE);
    (a.bytes, end)
}

fn fresh(mode: StackMode) -> (Lead3<BareBus>, BareBus) {
    let (code, _) = program();
    let (mut c, mut bus) = native(&code);
    ready(&mut c, &mut bus);
    c.regs_mut().stack = mode;
    isr(&mut bus, true);
    (c, bus)
}

#[test]
fn nested_repeats_interrupted_at_every_boundary_resume_exactly() {
    let (_, end) = program();
    for mode in [StackMode::Single32, StackMode::DualSlow, StackMode::DualFast] {
        let (mut c, mut bus) = fresh(mode);
        let total = to(&mut c, &mut bus, end);
        let want = *c.regs();
        for k in 0..total {
            let (mut c, mut bus) = fresh(mode);
            for _ in 0..k {
                assert_eq!(c.step(&mut bus), Step::Ran);
            }
            let (at, ctx, sp, ssp) = {
                let r = c.regs();
                (r.pc, r.loop_ctx, u32::from(r.sp), u32::from(r.ssp))
            };
            raise(&mut c, 5);
            assert_eq!(c.step(&mut bus), Step::Ran);
            lower(&mut c);
            // taken here: the saved return address and loop context (each stack's third word, or RETA and CFCT) are
            // the program's
            assert!(
                c.regs().pc >= handler(5) && c.regs().pc < handler(5) + 0x40,
                "{mode:?} k {k}"
            );
            let (ret, loop_bits) = if mode.fast_return() {
                (c.regs().reta, c.regs().cfct)
            } else {
                let (d, s) = (bus.word(sp - 3).unwrap(), bus.word(ssp - 3).unwrap());
                (u32::from(d) | u32::from(s & 0xFF) << 16, (s >> 8) as u8)
            };
            assert_eq!(
                (ret, loop_bits),
                (at, ctx),
                "{mode:?} k {k}: the return address and loop context"
            );
            to(&mut c, &mut bus, end);
            let r = c.regs();
            assert_eq!(
                (r.sp, r.ssp, r.brc, r.brs1, r.rptc, r.csr, r.loop_ctx, r.rsa, r.rea),
                (
                    want.sp,
                    want.ssp,
                    want.brc,
                    want.brs1,
                    want.rptc,
                    want.csr,
                    want.loop_ctx,
                    want.rsa,
                    want.rea
                ),
                "{mode:?}: interrupted at boundary {k} of {total}"
            );
            // the handler's seven bundles on top: PSH, RPT, NOP x3, POP, RETI
            assert_eq!(c.instret(), total as u64 + 7, "{mode:?} k {k}");
        }
    }
}

#[test]
fn a_handler_that_clobbers_rptc_breaks_the_interrupted_repeat() {
    // the negative control of the save above: RPT's count is RPTC's, which the handler's own RPT overwrites
    let (_, end) = program();
    let (mut c, mut bus) = fresh(StackMode::Single32);
    isr(&mut bus, false);
    run(&mut c, &mut bus, 3); // MOV CSR, RPT CSR, the first iteration: RPTC 2 left
    raise(&mut c, 5);
    run(&mut c, &mut bus, 1);
    lower(&mut c);
    to(&mut c, &mut bus, end);
    let (want, _) = {
        let (mut d, mut b) = fresh(StackMode::Single32);
        to(&mut d, &mut b, end);
        (d.regs().sp, 0)
    };
    assert_ne!(c.regs().sp, want, "the repeat ran a count of the handler's");
}

#[test]
fn a_brc_write_near_a_loops_end_trips() {
    // MOV #2, BRC0; RPTB over five instructions, MOV #k, BRC0 at position `at` and NOPs. The last three must not write
    // BRC0 (SPRU371F §2.9.2 note): positions 2-4 trip, 0 and 1 do not, whatever the value (`Exec::set_brc`). A write
    // of 1 renews the counter each pass, so that loop runs its first pass only
    for (at, trips, k) in [
        (0usize, false, 0),
        (1, false, 0),
        (2, true, 0),
        (3, true, 0),
        (4, true, 0),
        (3, true, 1),
    ] {
        let mut a = Asm::default();
        a.ins(MOV_BRC0, &[(b'k', 2)], None, &[]);
        let body: Vec<(&str, Vec<(u8, u32)>)> = (0..5)
            .map(|i| {
                if i == at {
                    (MOV_BRC0, vec![(b'k', k)])
                } else {
                    (NOP, vec![])
                }
            })
            .collect();
        let rea: u32 = body[..4].iter().map(|(b, _)| if *b == NOP { 1 } else { 3 }).sum();
        a.ins(RPTB, &[(b'l', rea)], None, &[]);
        for (b, f) in &body {
            a.ins(b, f, None, &[]);
        }
        let end = a.here(CODE);
        let (mut c, mut bus) = native(&a.bytes);
        if k == 0 {
            to(&mut c, &mut bus, end);
        } else {
            // MOV, RPTB and the five of the first pass
            for _ in 0..7 {
                assert_eq!(c.step(&mut bus), Step::Ran);
            }
        }
        assert_eq!(
            c.tripwires().count(Trip::BrcNearLoopEnd) > 0,
            trips,
            "the write of {k} at {at}"
        );
    }
}

#[test]
fn a_loop_goes_back_where_rsa_said_as_its_last_instruction_began() {
    // the loop decides in its last instruction's address phase (SPRU374G pp. 5-398, 5-405), before that instruction's
    // own writes: a last instruction that rewrites RSA0L (MMR 3Dh) moves the next pass's start, not this one's. Passes:
    // top, alt, last; then alt, last twice.
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 2)], None, &[]);
    a.ins(RPTB, &[(b'l', 2 + 2)], None, &[]);
    dec(&mut a);
    let alt = a.here(CODE);
    dec(&mut a);
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', 0x11), (b'K', alt & 0xFFFF)],
        Some(0x3D),
        &[],
    );
    let end = a.here(CODE);
    for cfg in [Config::lead3(), Config::rev2()] {
        let (mut c, mut bus) = core_with(cfg, &a.bytes);
        set(&mut c, Mode::C54cm, false);
        c.regs_mut().sp = 0x3000;
        c.regs_mut().dph = 0;
        c.regs_mut().mdp05 = 0;
        to(&mut c, &mut bus, end);
        assert_eq!((c.regs().sp, c.regs().rsa[0]), (0x3000 - 5, alt), "{:?}", cfg.page);
    }
}

#[test]
fn a_write_into_a_running_local_loop_trips() {
    // RPTBLOCAL end; first: NOP_16; end: MOV #5E80h, *abs16(#0801h), which rewrites `first` (bytes 1002h-1003h) with
    // its own bytes from the loop's last instruction, before the bundle's window; an RPTB does not trip
    for (bits, trips) in [(RPTBLOCAL, 1u64), (RPTB, 0)] {
        let mut a = Asm::default();
        a.ins(bits, &[(b'l', 2)], None, &[]);
        let first = a.here(CODE);
        a.bytes.extend_from_slice(&[0x5E, 0x80]);
        a.ins(
            "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', 0x11), (b'K', 0x5E80)],
            Some(first / 2),
            &[],
        );
        let end = a.here(CODE);
        let (mut c, mut bus) = native(&a.bytes);
        c.regs_mut().brc[0] = 0;
        to(&mut c, &mut bus, end);
        assert_eq!(c.tripwires().count(Trip::FetchedWindowWrite), trips, "{bits}");
    }
}

#[test]
fn a_local_loop_must_fit_the_queue() {
    // SPRU374G p. 5-399 and Figure 5-4, the loop's first instruction at misalignment 3 (the RPTBLOCAL after one NOP at
    // an aligned address): 60 bytes run (case a), 61 ending in a single instruction stop (b), 61 ending in a pair run
    // (c), 62 stop (e)
    for (n, pair_last, fits) in [
        (60usize, false, true),
        (61, false, false),
        (61, true, true),
        (62, true, false),
    ] {
        let last = if pair_last { 2 } else { 1 };
        let mut a = Asm::default();
        a.ins(NOP, &[], None, &[]);
        a.ins(RPTBLOCAL, &[(b'l', (n - last) as u32)], None, &[]);
        for _ in 0..n - last {
            a.ins(NOP, &[], None, &[]);
        }
        a.ins(NOP, &[], None, &[]);
        if pair_last {
            a.par(NOP, &[]);
        }
        let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
        run(&mut c, &mut bus, 1);
        let stopped = c.step(&mut bus) == Step::Stopped;
        assert_eq!(!stopped, fits, "{n} bytes, pair last {pair_last}");
    }
}

#[test]
fn a_brc_write_near_a_loops_end_trips_in_the_c54x_mode_and_at_level_1() {
    // SPRU371F §2.9.2 note in the C54x mode and at level 1. With C54CM = 1 (level 0 only; the loop-back word's bit 1
    // holds the C54x decision, not a level) MOV #2, BRC0 trips at positions 2-4 of five, not 0 or 1, as natively
    for (at, trips) in [(0usize, false), (1, false), (3, true)] {
        let mut a = Asm::default();
        a.ins(MOV_BRC0, &[(b'k', 2)], None, &[]);
        let body: Vec<&str> = (0..5).map(|i| if i == at { MOV_BRC0 } else { NOP }).collect();
        let rea: u32 = body[..4].iter().map(|b| if *b == NOP { 1 } else { 3 }).sum();
        a.ins(RPTB, &[(b'l', rea)], None, &[]);
        for b in &body {
            let f: &[(u8, u32)] = if *b == NOP { &[] } else { &[(b'k', 2)] };
            a.ins(b, f, None, &[]);
        }
        let (mut c, mut bus) = c54(&a.bytes);
        // MOV, RPTB and the five of the first pass
        for _ in 0..7 {
            assert_eq!(c.step(&mut bus), Step::Ran);
        }
        assert_eq!(
            c.tripwires().count(Trip::BrcNearLoopEnd) > 0,
            trips,
            "C54CM = 1, the write at {at}"
        );
    }
    // level 1: MOV #1, BRC0; RPTB outer; RPTBLOCAL inner; NOP; MOV #2, BRC1; inner: NOP; outer: NOP. BRC1 written one
    // instruction before level 1's last trips there (level 0's last is later, its BRC0 long written)
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 1)], None, &[]);
    // RPTB (3 bytes), body: RPTBLOCAL (2), NOP (1), MOV (3), NOP (1), NOP (1): REA0 = the last NOP, 7 bytes on
    a.ins(RPTB, &[(b'l', 7)], None, &[]);
    a.ins(RPTBLOCAL, &[(b'l', 4)], None, &[]); // REA1 = the NOP after the MOV
    a.ins(NOP, &[], None, &[]);
    a.ins(MOV_BRC1, &[(b'k', 2)], None, &[]);
    a.ins(NOP, &[], None, &[]);
    a.ins(NOP, &[], None, &[]);
    let (mut c, mut bus) = native(&a.bytes);
    // MOV, RPTB, RPTBLOCAL and level 1's first pass
    for _ in 0..6 {
        assert_eq!(c.step(&mut bus), Step::Ran);
    }
    assert_eq!(c.regs().loop_ctx & 8, 8, "level 1 running");
    assert!(c.tripwires().count(Trip::BrcNearLoopEnd) > 0, "level 1's BRC1");
}

#[test]
fn a_single_repeat_counts_on_sixteen_bits() {
    // RPT #k16 (p. 5-390): RPTC holds the count on 16 bits, so RPT #256 runs its instruction 257 times; only RPTCC's
    // count is RPTC's low byte (p. 5-408)
    let mut a = Asm::default();
    a.ins(RPT_K16, &[(b'k', 256)], None, &[]);
    dec(&mut a);
    let end = a.here(CODE);
    let (mut c, mut bus) = native(&a.bytes);
    to(&mut c, &mut bus, end);
    assert_eq!((c.regs().sp, c.regs().rptc, c.regs().loop_ctx), (0x3000 - 257, 0, 0));
}

#[test]
fn a_single_repeat_at_a_block_loops_end_decides_the_loop_after_its_last_run() {
    // MOV #1, BRC0; RPTB end; RPT #2; end: AADD #-1, SP. The repeated instruction is the block loop's last, and the
    // loop decides after its last run (p. 5-399: a repeat "cannot" end the loop, the instruction it repeats can): two
    // passes of three runs
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 1)], None, &[]);
    // RPTB (3 bytes), body: RPT #2 (2), AADD (2): REA0 = the AADD, 2 bytes on
    a.ins(RPTB, &[(b'l', 2)], None, &[]);
    a.ins(RPT_K8, &[(b'k', 2)], None, &[]);
    dec(&mut a);
    let end = a.here(CODE);
    let (mut c, mut bus) = native(&a.bytes);
    to(&mut c, &mut bus, end);
    let r = c.regs();
    assert_eq!((r.sp, r.brc[0], r.rptc, r.loop_ctx), (0x3000 - 6, 0, 0, 0));
}

#[test]
fn a_loops_own_decrement_of_brc_is_no_write() {
    // MOV #2, BRC0; RPTB over five NOPs: the loop's own countdown of BRC0 is no instruction's write, so the BRC
    // tripwire (SPRU371F §2.9.2 note) never trips
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 2)], None, &[]);
    a.ins(RPTB, &[(b'l', 4)], None, &[]);
    for _ in 0..5 {
        a.ins(NOP, &[], None, &[]);
    }
    let end = a.here(CODE);
    let (mut c, mut bus) = native(&a.bytes);
    to(&mut c, &mut bus, end);
    assert_eq!((c.regs().brc[0], c.regs().loop_ctx), (0, 0));
    assert_eq!(c.tripwires().count(Trip::BrcNearLoopEnd), 0);
}

#[test]
fn nested_loops_ending_together_go_back_by_the_outer_level_once_the_inner_ends() {
    // both levels ending on one instruction (the nest's own case): level 1 decides first, then level 0. BRC1 = 0 ends
    // level 1, BRC0 = 1 sends level 0 back once: two passes of three NOPs (p. 5-397's nesting)
    let mut a = Asm::default();
    for _ in 0..4 {
        a.ins(NOP, &[], None, &[]);
    }
    let (mut c, mut bus) = native(&a.bytes);
    let r = c.regs_mut();
    r.loop_ctx = 7;
    (r.rsa, r.rea, r.brc) = ([CODE, CODE + 1], [CODE + 2, CODE + 2], [1, 0]);
    let steps = to(&mut c, &mut bus, CODE + 3);
    assert_eq!(steps, 6);
    assert_eq!((c.regs().loop_ctx, c.regs().brc), (0, [0, 0]));
}

#[test]
fn a_branch_to_itself_inside_a_local_loop_stops() {
    // p. 5-399: inside a local repeat block only a forward branch within it is allowed, and a branch to its own address
    // is not forward
    let mut a = Asm::default();
    // RPTBLOCAL (2 bytes), body: NOP (1), B L7 (2), NOP (1): REA0 = the last NOP, 3 bytes on
    a.ins(RPTBLOCAL, &[(b'l', 3)], None, &[]);
    a.ins(NOP, &[], None, &[]);
    a.ins("0100101E 0LLLLLLL", &[(b'L', 0x7E)], None, &[]); // B -2: its own address
    a.ins(NOP, &[], None, &[]);
    let (mut c, mut bus) = native(&a.bytes);
    assert!(matches!(
        stop_of(&mut c, &mut bus, 3),
        Stop::Invalid(w) if w.contains("not forward")
    ));
    assert_eq!(c.regs().pc, CODE + 3);
}

#[test]
fn the_local_loop_rules_are_the_native_modes() {
    // the local loop's rules (p. 5-399: no call inside it) are the native mode's; with C54CM = 1 only level 0 and BRAF
    // count (SPRU371F §2.10.2.2), so a call after C54CM is set inside a local loop runs [S]
    const BSET_ST1: &str = "0100011E kkkk0011";
    const CALL_L16: &str = "0000100E LLLLLLLL LLLLLLLL";
    let mut a = Asm::default();
    // RPTBLOCAL (2 bytes), body: BSET (2), CALL (3), NOP (1): REA0 = the NOP, 5 bytes on
    a.ins(RPTBLOCAL, &[(b'l', 5)], None, &[]);
    a.ins(BSET_ST1, &[(b'k', 5)], None, &[]); // C54CM, ST1_55 bit 5 in revision 2's layout
    a.ins(CALL_L16, &[(b'L', 0x40)], None, &[]);
    a.ins(NOP, &[], None, &[]);
    let (mut c, mut bus) = core_with(c54_config(), &a.bytes);
    set(&mut c, Mode::C54cm, false);
    c.regs_mut().sp = 0x3000;
    c.regs_mut().ssp = 0x3800;
    for _ in 0..3 {
        assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    }
    assert!(c.mode(Mode::C54cm));
    assert_eq!(c.regs().pc, CODE + 7 + 0x40, "the call taken");
}
