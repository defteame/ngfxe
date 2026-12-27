// SPDX-License-Identifier: MPL-2.0

//! An interrupt controller's empty SOURCE and the timers' registers read inside a translated block (`ngfxe_node_wd2`'s
//! `mcu_xlat`, its `sources`) against the machine's own steps, on programs made here ([`support::mcu`]). Each test has
//! a place that is learnt to read one, and then meets what a block must leave to the interpreter: every section's
//! bytes, the poll detector, the bus's counts, the lines printed and the passes repeated are the same.

mod support;

use support::asm::Asm;
use support::mcu::*;

use ngfxe_emu_core::PhoneIo;
use ngfxe_emu_core::diag::DiagEvent;
use ngfxe_ip_wd2::sysicv::{FIQ_BASE, IRQ_BASE, reg};
use ngfxe_ip_wd2::systimer::{self, COUNT, DELTA, ID, MODE, ONCE, PERIOD, PRESCALER, RELOAD, SLEEP, STATE, STRIDE};
use ngfxe_node_wd2::Wd2Node;

const POINTS: [u64; 5] = [901, 2_003, 5_009, 9_973, 20_011];

const SOURCE: u32 = IRQ_BASE + reg::SOURCE;
/// The page of the two controllers and the timers, and a source's place in it.
const DEVICES: u32 = SOURCE & !0xFFF;
const AT: u32 = SOURCE & 0xFFF;
/// Where [`LOAD`] lies.
const PLACE: u32 = DIE1 + 0x1000;

/// c8: the TLB emptied; the entry of the address in r4 dropped.
const EMPTY: u32 = 0xEE08_0F17;
const DROP_R4: u32 = 0xEE08_4F36;

/// One load, called with its address in r4: its values summed in r7, the calls counted in r8.
const LOAD: [u32; 4] = [
    0xE594_6000, // LDR r6, [r4]
    0xE087_7006, // ADD r7, r7, r6
    0xE288_8001, // ADD r8, r8, #1
    0xE1A0_F00E, // MOV pc, lr
];

/// `turns` calls of [`LOAD`].
fn calls(m: &mut Asm, turns: u32, name: &'static str) {
    m.op(0xE3A0_3000 | turns) // MOV r3, #turns
        .label(name)
        .op(0xE1A0_E00F) // MOV lr, pc
        .op(0xE1A0_F005) // MOV pc, r5
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, name);
}

/// The calls counted and the sum written, then the turn again.
fn turn(m: &mut Asm) {
    m.op(0xE582_8008).op(0xE582_7020).b(0xEA, "turn"); // STR r8, [r2, #8]; STR r7, [r2, #0x20]
}

/// The program with [`LOAD`] at [`PLACE`].
fn with_load(m: &mut Asm) -> Program {
    let mut p = Program::new(m.done());
    p.nor = (0..).step_by(4).zip(LOAD).map(|(k, w)| (PLACE + k, w)).collect();
    p
}

/// Timer1 from `period` down again and again, its interrupt let through the controller where `on`: r9 0 for its
/// acknowledge at r12, the core's own mask left on.
fn timer(m: &mut Asm, period: u32, on: bool) {
    m.lit(11, IRQ_BASE).lit(12, systimer::BASE).op(0xE3A0_9000); // MOV r9, #0
    m.lit(1, period)
        .op(0xE58C_1000 | (STRIDE + PERIOD))
        .op(0xE58C_1000 | (STRIDE + COUNT))
        .op(0xE3A0_1000 | RELOAD)
        .op(0xE58C_1000 | (STRIDE + MODE));
    if on {
        m.op(0xE3A0_1002).op(0xE58B_1000 | reg::ENABLE); // Timer1's source, bit 1
    }
}

/// `STR r9, [r12, #STATE1]`: Timer1's request taken back.
const ACK: u32 = 0xE58C_9000 | (STRIDE + STATE);

/// [`LOAD`] at `a` 40 times, then at `b` `n` times, and again.
fn two_addresses(a: u32, b: u32, n: u32) -> Program {
    let mut m = head(CLIENTS);
    timer(&mut m, 50_021, false);
    m.lit(5, PLACE).label("turn").lit(4, a);
    calls(&mut m, 40, "one");
    m.lit(4, b);
    calls(&mut m, n, "two");
    turn(&mut m);
    with_load(&mut m)
}

/// The report's counts: the places learnt, those given up, the reads answered in a block, the reads asked for.
#[derive(Clone, Copy, Debug)]
struct Counts {
    places: u64,
    given_up: u64,
    answered: u64,
    asked: u64,
}

fn counts(n: &Wd2Node) -> Counts {
    let said = n.mcu_xlat_report().unwrap();
    Counts {
        places: said_count(&said, " place(s) found to read an empty source"),
        given_up: said_count(&said, " given up,"),
        answered: said_count(&said, " of their "),
        asked: said_count(&said, " read(s) made in a block"),
    }
}

/// The program as [`same_translated`] has it, and with the source reads in the blocks against without: the lines printed
/// are the steps', and as many passes are repeated. The node with them, the one step by step, the lines.
#[track_caller]
fn compared(p: &Program, least: u64) -> ([Wd2Node; 2], Vec<DiagEvent>) {
    let mut slow = same_translated(p, &POINTS, least);
    let end = POINTS[POINTS.len() - 1];
    let mut all = [p.build(), fast(p, ON), fast_without(p, "mcu-xlat.sources", ON)].map(|mut n| {
        let mut lines = Vec::new();
        run_said(&mut n, end, &mut lines);
        (n, lines)
    });
    let want = state(&mut slow);
    let looked = seen(&slow);
    let lines = all[0].1.clone();
    for (i, (n, said)) in all.iter_mut().enumerate() {
        alike(&want, n, &format!("run {i}"));
        assert_eq!(seen(n), looked, "run {i}");
        assert_eq!(*said, lines, "run {i}");
    }
    let [_, (with, _), (without, _)] = all;
    assert_eq!(with.poll_replays(), without.poll_replays(), "the passes repeated");
    let none = counts(&without);
    assert_eq!((none.places, none.asked), (0, 0), "{none:?}");
    ([with, slow], lines)
}

/// Places in both states of the core: they are learnt, and then read in the blocks, one of a controller's sources each.
/// The detector's line comes at the read that reaches its level.
#[test]
fn an_empty_source_is_read_in_its_block() {
    let mut arm = head(CLIENTS);
    arm.lit(11, IRQ_BASE).label("turn");
    for k in 0..6 {
        let at = if k < 3 { 0 } else { FIQ_BASE - IRQ_BASE } + 0x40 * (k % 3) + reg::SOURCE;
        arm.op(0xE59B_6000 | at) // LDR r6, [r11, #at]
            .op(0xE087_7006) // ADD r7, r7, r6
            .op(0xE288_8001); // ADD r8, r8, #1
    }
    turn(&mut arm);
    let mut thumb = head(CLIENTS);
    thumb.lit(3, IRQ_BASE).lit(5, PLACE + 1).op(0xE12F_FF15); // BX r5
    let mut t = Program::new(thumb.done());
    // LDR r6, [r3, #SOURCE]; ADD r7, r7, r6; ADD r0, #1; B to the first
    t.nor = vec![(PLACE, 0x19BF_695E), (PLACE + 4, 0xE7FB_3001)];

    for (p, places) in [(Program::new(arm.done()), 6), (t, 1)] {
        let ([n, _], lines) = compared(&p, 1_000);
        let c = counts(&n);
        assert_eq!((c.places, c.given_up), (places, 0), "{c:?}");
        assert!(c.answered > 2_000 && c.answered * 10 > c.asked * 9, "{c:?}");
        assert!(lines.len() as u64 >= places, "{lines:?}");
    }
}

/// Every register of a timer that runs, by the MCU's clock and by the sleep clock, and a stopped one's: read in their
/// blocks, each count as of its instruction.
#[test]
fn a_timer_is_read_in_its_block() {
    let mut m = head(CLIENTS);
    timer(&mut m, 50_021, false);
    let sleep = SLEEP as u32 * STRIDE;
    m.lit(1, 0x7FFF_FFFF)
        .op(0xE58C_1000 | (sleep + COUNT))
        .op(0xE3A0_1000 | ONCE)
        .op(0xE58C_1000 | (sleep + MODE))
        .lit(1, 0x8765_4321)
        .op(0xE58C_1000 | ID)
        .op(0xE58C_1000 | COUNT)
        .label("turn");
    let places = [0, STRIDE, sleep].map(|t| [ID, MODE, STATE, PRESCALER, COUNT, PERIOD].map(|r| t + r));
    for at in places.into_iter().flatten() {
        m.op(0xE59C_6000 | at) // LDR r6, [r12, #at]
            .op(0xE027_7006) // EOR r7, r7, r6
            .op(0xE087_71A7) // ADD r7, r7, r7, LSR #3
            .op(0xE288_8001); // ADD r8, r8, #1
    }
    // no place to learn: a halfword, a byte, a controller's register that is no SOURCE
    let count = STRIDE + COUNT;
    m.op(0xE1DC_60B0 | (count & 0xF0) << 4 | count & 0xF) // LDRH r6, [r12, #COUNT1]
        .op(0xE5DC_6000 | count) // LDRB
        .op(0xE59B_6000 | reg::ENABLE); // LDR r6, [r11, #ENABLE]
    turn(&mut m);
    let ([n, _], _) = compared(&Program::new(m.done()), 1_000);
    let c = counts(&n);
    assert_eq!((c.places, c.given_up), (18, 0), "{c:?}");
    assert!(c.answered > 2_000 && c.answered * 10 > c.asked * 9, "{c:?}");
}

/// The loop that waits for a timer's zero by its `STATE`, and one by its count: the zero comes in the step it comes in
/// without, and the request is taken back.
#[test]
fn a_timer_s_zero_is_met_in_its_step() {
    let mut m = head(CLIENTS);
    timer(&mut m, 97, false);
    m.label("turn")
        .label("state")
        .op(0xE59C_6000 | (STRIDE + STATE)) // LDR r6, [r12, #STATE1]
        .op(0xE288_8001) // ADD r8, r8, #1
        .op(0xE356_0000) // CMP r6, #0
        .b(0x0A, "state")
        .op(ACK)
        .op(0xE59C_1000 | (STRIDE + COUNT)) // LDR r1, [r12, #COUNT1]
        .label("count")
        .op(0xE59C_6000 | (STRIDE + COUNT))
        .op(0xE288_8001)
        .op(0xE156_0001) // CMP r6, r1
        .op(0xE1A0_1006) // MOV r1, r6
        .b(0x9A, "count") // BLS: down until the count is reloaded
        .op(0xE087_7006) // ADD r7, r7, r6
        .op(ACK);
    turn(&mut m);
    let ([n, _], _) = compared(&Program::new(m.done()), 1_000);
    let c = counts(&n);
    assert!(c.places >= 2 && c.answered > 2_000, "{c:?}");
    assert!(n.fab().d.timers.t[1].zeros > 100, "{}", n.fab().d.timers.t[1].zeros);
}

/// The timer's interrupt is taken where it is taken without, whatever the block was reading.
#[test]
fn a_timer_s_interrupt_comes_in_its_step() {
    let mut m = head(CLIENTS);
    timer(&mut m, 97, true);
    m.op(0xE321_F013) // MSR CPSR_c, #0x13
        .label("turn")
        .op(0xE59C_6000 | (STRIDE + COUNT)) // LDR r6, [r12, #COUNT1]
        .op(0xE021_1006) // EOR r1, r1, r6
        .op(0xE582_1008) // STR r1, [r2, #8]
        .b(0xEA, "turn");
    let ([n, _], _) = compared(&Program::new(m.done()), 1_000);
    let c = counts(&n);
    assert!(c.places == 1 && c.answered > 2_000, "{c:?}");
    assert!(word(&n, COUNTS + 0x20) > 100, "interrupts taken");
}

/// A request that stands: the interpreter reads its number.
#[test]
fn a_source_with_a_request_is_left_to_the_interpreter() {
    let mut m = head(CLIENTS);
    timer(&mut m, 1_607, true);
    m.lit(4, SOURCE).lit(5, PLACE).label("turn");
    calls(&mut m, 90, "round");
    m.op(ACK);
    turn(&mut m);
    let ([n, _], _) = compared(&with_load(&mut m), 1_000);
    let c = counts(&n);
    assert!(word(&n, COUNTS + 0x20) > 100, "requests met");
    assert!(
        c.places == 1 && c.answered > 1_000 && c.asked > c.answered + 50,
        "{c:?}"
    );
}

/// The loop that waits for a request is found and its passes repeated as without.
#[test]
fn a_loop_that_waits_for_a_request_is_still_found() {
    let mut m = head(CLIENTS);
    timer(&mut m, 5_009, true);
    m.label("turn")
        .op(0xE3A0_3000 | 200) // MOV r3, #200
        .label("ahead")
        .op(0xE59B_6000 | reg::SOURCE) // LDR r6, [r11, #SOURCE]
        .op(0xE088_8006) // ADD r8, r8, r6
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "ahead")
        .label("poll")
        .op(0xE59B_6000 | reg::SOURCE)
        .op(0xE356_0000) // CMP r6, #0
        .b(0x0A, "poll")
        .op(ACK)
        .op(0xE287_7001); // ADD r7, r7, #1
    turn(&mut m);
    let ([n, _], _) = compared(&Program::new(m.done()), 1_000);
    let c = counts(&n);
    assert!(n.poll_replays().0 > 100, "{:?}", n.poll_replays());
    assert!(c.places >= 1 && c.answered > 200, "{c:?}");
}

/// A place that reads other registers of the same page too: one of the controller's own, a source's address no word
/// begins at, and what the timers' block has no register to read at.
#[test]
fn a_place_s_other_registers_are_left_to_the_interpreter() {
    let others = [
        IRQ_BASE + reg::ENABLE,
        systimer::BASE + STRIDE + DELTA,
        systimer::BASE + STRIDE + PERIOD + 4,
        systimer::BASE + STRIDE + COUNT + 2,
        systimer::BASE + systimer::SPAN,
        SOURCE + 2,
        // the word after the controllers' last source
        SOURCE + 4,
    ];
    for other in others {
        let ([n, _], _) = compared(&two_addresses(SOURCE, other, 3), 1_000);
        let c = counts(&n);
        assert_eq!((c.places, c.given_up), (1, 0), "{other:#x}: {c:?}");
        assert!(c.answered > 1_000 && c.asked > c.answered + 50, "{other:#x}: {c:?}");
    }
}

/// A place that reads plain memory too is made as it was, and stays so; the second address is the source's own place in
/// a page 64 times some pages away from the controllers'.
#[test]
fn a_place_that_reads_plain_memory_too_is_given_up() {
    for other in [SPARE, SPARE + (DEVICES & 0x3_F000) + AT] {
        let mut p = two_addresses(SOURCE, other, 10);
        p.sdram.push((other, 3));
        let ([n, _], _) = compared(&p, 1_000);
        let c = counts(&n);
        assert_eq!((c.places, c.given_up), (1, 1), "{other:#x}: {c:?}");
        assert!(word(&n, COUNTS + 0x20) > 200, "{other:#x}: {c:?}");
        assert!(c.answered < 1_000, "{other:#x}: given up early: {c:?}");
    }
}

/// The page the place reads is the controllers' now and memory's then, the core told by an emptied TLB, by a dropped
/// entry, or not at all.
#[test]
fn a_page_mapped_elsewhere_is_read_there() {
    for told in [Some(EMPTY), Some(DROP_R4), None] {
        let va = 0x2020_0000;
        let entries = [page(DEVICES, ALL), page(SPARE, ALL)];
        let mut p = Program::new(Vec::new());
        let table = p.pages(va, 1, &entries[..1]);
        let mut m = head(CLIENTS);
        m.lit(4, va + AT)
            .lit(5, PLACE)
            .lit(9, table)
            .lit(10, entries[0])
            .lit(11, entries[0] ^ entries[1])
            .label("turn");
        for (n, name) in [(40, "device"), (1, "memory")] {
            calls(&mut m, n, name);
            m.op(0xE02A_A00B).op(0xE589_A000); // EOR r10, r10, r11; STR r10, [r9]
            if let Some(op) = told {
                m.op(op);
            }
        }
        turn(&mut m);
        p.code = m.done();
        p.nor = with_load(&mut Asm::default()).nor;
        p.sdram.push((SPARE + AT, 5));
        let ([n, _], _) = compared(&p, 1_000);
        let c = counts(&n);
        let sum = word(&n, COUNTS + 0x20);
        assert!(c.places == 1 && c.answered > 1_000, "{told:x?}: {c:?}");
        assert!(
            (sum > 100) == told.is_some() && sum.is_multiple_of(5),
            "{told:x?}: {sum}"
        );
    }
}

/// User reads a source through a page it may read, and faults at the same one through a page it may not.
#[test]
fn a_page_closed_to_user_faults() {
    let va = 0x2020_0000;
    let mut m = head(CLIENTS);
    m.lit(4, va + AT)
        .lit(5, PLACE)
        .op(0xE321_F010) // MSR CPSR_c, #0x10
        .label("turn");
    for (n, name) in [(40, "open"), (2, "closed")] {
        calls(&mut m, n, name);
        m.op(0xE224_4A01); // EOR r4, r4, #0x1000
    }
    turn(&mut m);
    let mut p = with_load(&mut m);
    p.pages(va, 1, &[page(DEVICES, ALL), page(DEVICES, PRIVILEGED)]);
    let ([n, _], _) = compared(&p, 1_000);
    let c = counts(&n);
    assert!(c.places == 1 && c.answered > 1_000, "{c:?}");
    let (faults, met) = (word(&n, ABORTS + 0x20), word(&n, COUNTS + 8));
    assert!(faults > 100 && faults.abs_diff(met / 21) <= 2, "{faults} of {met}");
}

/// A state loaded into a node whose blocks read the controllers in a page that is memory's in the state, and back.
#[test]
fn a_loaded_state_s_page_is_read_there() {
    let va = 0x2020_0000;
    let entries = [page(DEVICES, ALL), page(SPARE, ALL)];
    let mut p = Program::new(Vec::new());
    let table = p.pages(va, 1, &entries[..1]);
    let mut m = head(CLIENTS);
    m.lit(4, va + AT)
        .lit(5, PLACE)
        .lit(9, table)
        .lit(10, entries[0])
        .lit(11, entries[0] ^ entries[1])
        .label("turn");
    // long enough for a state to be taken in each half
    for (n, name) in [(250, "device"), (250, "memory")] {
        calls(&mut m, n, name);
        m.op(0xE02A_A00B).op(0xE589_A000).op(EMPTY);
    }
    turn(&mut m);
    p.code = m.done();
    p.nor = with_load(&mut Asm::default()).nor;
    p.sdram.push((SPARE + AT, 5));

    let mut slow = p.build();
    let mut at = Vec::new();
    for k in 1..=24 {
        run(&mut slow, 400 * k);
        at.push((400 * k, state(&mut slow)));
    }
    let mut asked = 0;
    for k in 0..at.len() - 1 {
        let mut n = fast(&p, ON);
        run(&mut n, 700);
        asked += counts(&n).answered;
        restore(&mut n, &at[k].1);
        run(&mut n, at[k + 1].0);
        alike(&at[k + 1].1, &mut n, &format!("from step {}", at[k].0));
    }
    assert!(asked > 1_000, "{asked}");
}

/// The blocks carried into another machine with these reads on, and into one with them off: there they leave them to the
/// interpreter.
#[test]
fn carried_blocks_read_there_as_the_switch_says() {
    let p = two_addresses(SOURCE, SOURCE, 200);
    let mut slow = p.build();
    run(&mut slow, POINTS[4]);
    let want = state(&mut slow);
    for on in [true, false] {
        let mut from = fast(&p, ON);
        run(&mut from, POINTS[4]);
        let mut n = if on {
            fast(&p, ON)
        } else {
            fast_without(&p, "mcu-xlat.sources", ON)
        };
        let caches = from.take_xlat_caches().unwrap();
        assert!(n.put_xlat_caches(caches).is_ok());
        let before = counts(&n);
        assert!(before.answered > 1_000, "{before:?}");
        run(&mut n, POINTS[4]);
        let after = counts(&n);
        assert_eq!(after.answered > before.answered, on, "{before:?}, {after:?}");
        alike(&want, &mut n, &format!("switch {on}"));
    }
}
