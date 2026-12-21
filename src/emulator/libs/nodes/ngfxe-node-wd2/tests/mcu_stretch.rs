// SPDX-License-Identifier: MPL-2.0

//! The MCU's stretch (`ngfxe_node_wd2`'s switch `mcu-stretch`) against the machine's own steps, on programs made here
//! ([`support::mcu`]): what ends one (a device due, an interrupt a write raises or lets in, the DSP's answer, a
//! breakpoint, a sleep, a key, a snapshot), and every section's bytes the same at each of several points.

mod support;

use support::asm::Asm;
use support::board::{UP, UP_LINE};
use support::mcu::*;

use ngfxe_emu_core::surface::{Applied, Input, PhoneIo};
use ngfxe_emu_core::{AgentId, Node, RunExit, StepNode, Time};
use ngfxe_ip_wd2::sysctl;
use ngfxe_ip_wd2::sysicv::{BANK, IRQ_BASE, reg};
use ngfxe_ip_wd2::systimer::{self, COUNT, MODE, PERIOD, RELOAD, STRIDE};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_node_wd2::keys::gpio_source;
use ngfxe_node_wd2::{TIME_BASE, Wd2Node, wiring};

const POINTS: [u64; 5] = [901, 2_003, 5_009, 9_973, 20_011];

/// `turns` times 1 added to the word at r4 and to r8 what it was, the count in r3.
fn counts(m: &mut Asm, turns: u32, name: &'static str) {
    m.op(0xE3A0_3000 | turns)
        .label(name)
        .op(0xE594_6000) // LDR r6, [r4]
        .op(0xE088_8006) // ADD r8, r8, r6
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE584_6000) // STR r6, [r4]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, name);
}

/// Timer1 at r12 counts down from `period` again and again.
fn timer(m: &mut Asm, period: u32) {
    m.lit(12, systimer::BASE)
        .lit(1, period)
        .op(0xE58C_1000 | (STRIDE + PERIOD)) // STR r1, [r12, #PERIOD1]
        .op(0xE58C_1000 | (STRIDE + COUNT))
        .op(0xE3A0_1000 | RELOAD)
        .op(0xE58C_1000 | (STRIDE + MODE));
}

/// The core the same at each of `points`.
fn walk(all: &mut [Wd2Node; 4], points: impl Iterator<Item = u64>) {
    for at in points {
        let [want, others @ ..] = all.each_mut().map(|n| {
            run(n, at);
            (n.core().count(), n.core().regs().r, n.core().cpsr(), n.next_due())
        });
        for (i, got) in others.iter().enumerate() {
            assert_eq!(*got, want, "step {at}, side {}", i + 1);
        }
    }
}

/// How the MCU meets Timer1's interrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Meets {
    /// Where it falls.
    Taken,
    /// Masked but for one instruction a round.
    Between,
    /// Masked, the controller's source read until it is there.
    Polled,
    /// Masked, the core's clock stopped until it is there, then let in, as the cellular software sleeps.
    Asleep,
    /// The same with the coprocessor's wait.
    Waiting,
}

/// Counts, with Timer1's zeros every `period` of its counts; `more` instructions between the count and the meeting.
fn at_the_timer(period: u32, how: Meets, more: u32) -> Program {
    let mut m = head(CLIENTS);
    m.lit(11, IRQ_BASE).lit(4, COUNTS + 0x100).op(0xE3A0_9000); // MOV r9, #0
    timer(&mut m, period);
    m.op(0xE3A0_1002) // Timer1's source, bit 1
        .op(0xE58B_1000 | reg::ENABLE)
        .lit(10, sysctl::BASE)
        .lit(5, sysctl::CCR_MCU_STOP);
    if how == Meets::Taken {
        m.op(0xE321_F013); // MSR CPSR_c, #0x13
    }
    m.label("turn");
    counts(&mut m, 37, "round");
    for _ in 0..more {
        m.op(0xE289_9000); // ADD r9, r9, #0
    }
    match how {
        Meets::Taken => {}
        Meets::Between => {
            m.op(0xE321_F013).op(0xE321_F093); // MSR CPSR_c, #0x93
        }
        Meets::Asleep | Meets::Waiting => {
            m.op(if how == Meets::Asleep {
                0xE58A_5018 // STR r5, [r10, #CCR.CLEAR]
            } else {
                0xEE07_0F90 // MCR p15, 0, r0, c7, c0, 4
            })
            .op(0xE289_9000) // ADD r9, r9, #0
            .op(0xE321_F013)
            .op(0xE321_F093);
        }
        Meets::Polled => {
            m.label("poll")
                .op(0xE59B_6000 | reg::SOURCE) // LDR r6, [r11, #SOURCE]
                .op(0xE356_0000) // CMP r6, #0
                .b(0x0A, "poll")
                .op(0xE58C_9000 | (STRIDE + systimer::STATE))
                .op(0xE287_7001) // ADD r7, r7, #1
                .op(0xE582_7020); // STR r7, [r2, #0x20]
        }
    }
    m.b(0xEA, "turn");
    Program::new(m.done())
}

/// A device's due time ends the stretch: its interrupt comes at the instruction the steps have it at, where it falls,
/// where the core lets it in and where a loop reads that it stands. The loop's passes are still passed over, the stretch
/// ending at its read.
#[test]
fn a_device_s_interrupt_finds_the_instruction_the_steps_have_it_at() {
    for how in [Meets::Taken, Meets::Between, Meets::Polled] {
        for period in [1_607, 5_009] {
            let least = if how == Meets::Polled { 1_000 } else { 5_000 };
            let all = same(&at_the_timer(period, how, 0), &POINTS, least);
            let zeros = all[0].fab().d.timers.t[1].zeros;
            let met = word(&all[0], COUNTS + 0x20);
            assert!(
                met >= 2 && u64::from(met) + 2 >= zeros,
                "{how:?} {period}: {met} of {zeros}"
            );
            let [want, got] = [1, 3].map(|i: usize| all[i].poll_replays().1);
            assert!(
                (got > 0) == (how == Meets::Polled) && got >= want / 2,
                "{how:?} {period}: {got} instructions passed over in stretches, {want} without"
            );
        }
    }
}

/// Where the core waits, its clock stopped or by the coprocessor's wait, the stretch ends: it counts no more until the
/// interrupt, one round for each.
#[test]
fn a_sleep_ends_the_stretch() {
    for how in [Meets::Asleep, Meets::Waiting] {
        for period in [1_607, 5_009] {
            let all = same(&at_the_timer(period, how, 0), &POINTS, 200);
            let met = word(&all[0], COUNTS + 0x20);
            let rounds = word(&all[0], COUNTS + 0x100) / 37;
            assert!(met >= 2 && rounds <= met + 1, "{how:?} {period}: {rounds} for {met}");
        }
    }
}

/// A wait belongs to the step it starts in, also where its instruction runs over that step's end and the run ends there:
/// the batch asks for the step's tail ([`run`]). From one wait to the next the core runs the same instructions, so `more`
/// moves the wait within its step: 19 cycles are four steps.
#[test]
fn a_run_that_ends_at_a_wait_ends_in_its_step() {
    let mut over = 0;
    for more in 0..19 {
        let mut all = sides(&at_the_timer(601, Meets::Waiting, more));
        for _ in 0..2 {
            // the steps alone to the next wait, the others there at once
            let mut waited = true;
            while waited || !all[0].core().waiting() {
                waited &= all[0].core().waiting();
                let next = all[0].clock().steps + 1;
                run(&mut all[0], next);
            }
            let core = all[0].core();
            over += u32::from(core.end_of(core.count()) > all[0].clock().now);
            let at = all[0].clock().steps;
            walk(&mut all, [at].into_iter());
        }
    }
    assert!(over >= 3, "{over} of 38 waits run over their step's end");
}

/// A write that lets a standing request through ends the stretch: the interrupt is taken at its step's end, not where
/// the next device is due. The handler takes the source out in its last step but one, so it may be entered once more.
#[test]
fn an_interrupt_a_write_raises_is_taken_after_its_step() {
    // the line of a key at rest is high, so its source stands
    let source = u32::from(gpio_source(UP_LINE, true));
    // STR r9, [r12, #DISABLE]
    let mut m = head_with(CLIENTS, 0xE58C_9000 | reg::DISABLE);
    m.lit(12, IRQ_BASE + BANK * (source / 32))
        .lit(9, 1 << (source % 32))
        .lit(4, COUNTS + 0x100)
        .op(0xE321_F013)
        .label("turn");
    counts(&mut m, 37, "before");
    m.op(0xE58C_9000 | reg::ENABLE);
    counts(&mut m, 61, "after");
    m.b(0xEA, "turn");
    let all = same(&Program::new(m.done()), &POINTS, 10_000);
    let met = word(&all[0], COUNTS + 0x20);
    let rounds = word(&all[0], COUNTS + 0x100) / 98;
    assert!(
        rounds > 50 && (rounds - 1..=2 * rounds + 2).contains(&met),
        "{met} in {rounds}"
    );
}

/// A key pressed and released between two runs: each stretch ends at the run's horizon, and the key's interrupt comes
/// where the steps have it.
#[test]
fn a_key_finds_the_step_it_is_pressed_at() {
    let source = u32::from(gpio_source(UP_LINE, false));
    let mut m = head_with(CLIENTS, 0xE58C_9000 | reg::DISABLE);
    m.lit(12, IRQ_BASE + BANK * (source / 32))
        .lit(9, 1 << (source % 32))
        .lit(4, COUNTS + 0x100)
        .op(0xE321_F013)
        .label("turn")
        .op(0xE58C_9000 | reg::ENABLE);
    counts(&mut m, 250, "round");
    m.b(0xEA, "turn");
    let mut all = sides(&Program::new(m.done()));
    for (k, at) in [1_201, 1_777, 3_019, 3_020, 6_007, 9_001, 9_973]
        .into_iter()
        .enumerate()
    {
        level(&mut all, at);
        for n in &mut all {
            assert!(matches!(
                n.input(&Input::Key {
                    id: UP,
                    down: k % 2 == 0
                }),
                Applied::Done { .. }
            ));
        }
    }
    level(&mut all, 12_007);
    in_stretches(&all, 5_000);
    let met = word(&all[0], COUNTS + 0x20);
    assert!((4..40).contains(&met), "{met}");
}

/// A state saved in the middle of the count, at each of many steps in a row, is the steps' own; one saved with the
/// stretch goes on without it as the steps do, and the other way.
#[test]
fn a_state_saved_between_is_the_steps_own() {
    let p = at_the_timer(1_607, Meets::Taken, 0);
    let mut all = sides(&p);
    level(&mut all, 2_003);
    walk(&mut all, 2_004..2_304);
    level(&mut all, 2_311);
    let saved = all.each_mut().map(state);
    level(&mut all, 9_973);
    let end = state(&mut all[0]);
    let mut on = stretched(&p);
    restore(&mut on, &saved[0]);
    run(&mut on, 9_973);
    alike(&end, &mut on, "saved by the steps, gone on in stretches");
    let mut off = p.build();
    restore(&mut off, &saved[3]);
    run(&mut off, 9_973);
    alike(&end, &mut off, "saved between stretches, gone on by the steps");
}

/// A breakpoint stops the core before its instruction, each time, at the step's own count.
#[test]
fn a_breakpoint_ends_the_stretch_before_its_instruction() {
    let mut m = head(CLIENTS);
    m.lit(4, COUNTS + 0x100).label("turn");
    counts(&mut m, 200, "round");
    m.op(0xE1A0_0000).label("here").op(0xE1A0_0000).b(0xEA, "turn");
    let at = m.addr("here");
    let p = Program::new(m.done());
    let mut all = sides(&p);
    let met = all.each_mut().map(|n| {
        run(n, 3_001);
        assert!(n.break_at(at));
        let mut met = Vec::new();
        while met.len() < 12 {
            let p = n.run_plain(AgentId(0), 90_000, &[]);
            let stopped = if p.steps == 0 {
                let b = Time(n.clock().now.0 + TIME_BASE.master_hz() / TIME_BASE.step_hz());
                let exit = n.run_agent(AgentId(0), b);
                n.device_phase(b);
                exit == RunExit::Breakpoint { pc: u64::from(at) }
            } else {
                p.tail
            };
            if stopped {
                assert_eq!(n.core().pc(), at);
                met.push((n.clock().steps, n.core().count(), n.core().regs().r));
            }
        }
        met
    });
    in_stretches(&all, 2_000);
    for (i, m) in met.iter().enumerate().skip(1) {
        assert_eq!(*m, met[0], "side {i}");
    }
}

/// A loop over five pages, each with other rights, the last not there: it faults at the instructions the steps have it
/// fault at, in either mode.
#[test]
fn a_fault_comes_at_its_instruction() {
    // for all; for none to write; for the privileged; for User to read; none
    let pages = [
        page(SPARE, ALL),
        page(SPARE, READ_ONLY),
        page(SPARE + 0x1000, PRIVILEGED),
        page(SPARE + 0x1000, USER_READS),
        0,
    ];
    for (mode, faults) in [(0x13, 8 + 16), (0x10, 8 + 16 + 8 + 16)] {
        let va = 0x2000_0000;
        let mut m = head(CLIENTS);
        m.op(0xE321_F000 | mode) // MSR CPSR_c, #mode
            .label("turn")
            .lit(4, va)
            .op(0xE3A0_3028) // MOV r3, #40: eight in each page
            .label("round")
            .op(0xE584_3000) // STR r3, [r4]
            .op(0xE594_0004) // LDR r0, [r4, #4]
            .op(0xE088_8000) // ADD r8, r8, r0
            .op(0xE284_4C02) // ADD r4, r4, #0x200
            .op(0xE253_3001)
            .b(0x1A, "round")
            .op(0xE582_8008) // STR r8, [r2, #8]
            .op(0xE287_7001)
            .op(0xE582_7020)
            .b(0xEA, "turn");
        let mut p = Program::new(m.done());
        p.pages(va, 1, &pages);
        let all = same(&p, &POINTS, 10_000);
        let (turns, met) = (word(&all[0], COUNTS + 0x20), word(&all[0], ABORTS + 0x20));
        assert!(turns > 50 && met.abs_diff(turns * faults) <= faults, "{met} in {turns}");
    }
}

/// A device read in a stretch has its instruction's time, by a load and by the walk of a page table that lies in the
/// device: Timer1's count as a second-level entry, a page or a fault by its low bits; at the MCU's default clock and
/// at a board's own.
#[test]
fn a_device_is_read_at_its_instruction_s_step() {
    let va = 0x2050_0000;
    let count = systimer::BASE + STRIDE + COUNT;
    let own = Some(104_000_000);
    for (walked, mcu_hz) in [(false, None), (true, None), (false, own), (true, own)] {
        let mut m = head(CLIENTS);
        timer(&mut m, 60_013);
        m.lit(4, COUNTS + 0x100)
            .lit(10, if walked { va | (count & 0x3FF) >> 2 << 12 } else { count })
            .label("turn");
        counts(&mut m, 37, "round");
        m.op(0xEE08_0F17) // the TLB emptied
            .op(0xE59A_0000) // LDR r0, [r10]
            .op(0xE088_8000)
            .op(0xE582_8008)
            .op(0xE287_7001)
            .op(0xE582_7020)
            .b(0xEA, "turn");
        let mut p = Program::new(m.done());
        p.mcu_hz = mcu_hz;
        p.sdram.push((first(va), count & !0x3FF | 1));
        let all = same(&p, &POINTS, 10_000);
        let (turns, met) = (word(&all[0], COUNTS + 0x20), word(&all[0], ABORTS + 0x20));
        assert!(
            turns > 100 && (met > turns / 4 && met < turns) == walked,
            "{met} in {turns}"
        );
    }
}

fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
    let i = encode_bits(bits, fields, false, ext, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
    out.extend_from_slice(i.bytes());
}

/// The CTSI on the MCU's bus.
const CTSI: u32 = 0x0C15_0000;
/// The rings' cursors in the API RAM, as the DSP's data words: the m2d head, which the MCU writes, and the m2d tail.
const M2D_HEAD: u32 = 0x61F4;
const M2D_TAIL: u32 = 0x61F5;

/// The DSP idles until the MCU's head has moved, works `n` + 1 times 16 `NOP`s, takes the source down and moves its
/// tail to the head, which is the MCU's interrupt.
fn answers(n: u32) -> Vec<u8> {
    const ABS23: u32 = 0x31;
    const PORT16: u32 = 0x51;
    // MOV #v, port(#port), the CTSI's register `off`
    let ctsi = |p: &mut Vec<u8>, off: u32, v: u32| {
        let port = (CTSI - 0x0C14_0000 + off) / 2;
        ins(
            p,
            "11100110 MMMMMMMM KKKKKKKK",
            &[(b'M', PORT16), (b'K', v)],
            Some(port),
        );
    };
    let mut p = Vec::new();
    ins(&mut p, "01111000 kkkkkkkk kkkkkkkk xxx1000x", &[(b'k', 0x5000)], None); // MOV #5000h, SP
    ins(&mut p, "01111000 kkkkkkkk kkkkkkkk xxx0001x", &[(b'k', 0x5400)], None); // MOV #5400h, SSP
    ctsi(&mut p, 0x064, 1); // CTSIDSPIMCR5: the m2d source let through
    let v14 = |p: &mut Vec<u8>, reg: u32| {
        ins(
            p,
            "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', ABS23), (b'K', 1 << 14)],
            Some(reg),
        );
    };
    v14(&mut p, 0x00); // IER0: its vector ends the idle
    let again = DSP_CODE + p.len() as u32;
    // MOV #1, port(#1), the CPU's domain; IDLE
    ins(
        &mut p,
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', PORT16), (b'K', 1)],
        Some(1),
    );
    ins(&mut p, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
    ins(&mut p, "0001011E kkkkkkkk kkkk1001", &[(b'k', n)], None);
    ins(&mut p, "0000111E llllllll llllllll", &[(b'l', 15)], None);
    for _ in 0..16 {
        ins(&mut p, "0010000E", &[], None);
    }
    // MOV *(#head), AR1; MOV AR1, *(#tail)
    ins(&mut p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', ABS23)], Some(M2D_HEAD));
    ins(&mut p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(M2D_TAIL));
    ctsi(&mut p, 0x104, 1); // CTSIIIDR5
    v14(&mut p, 0x01); // IFR0
    let to = again.to_be_bytes();
    p.extend_from_slice(&[0x6A, to[1], to[2], to[3]]);
    p
}

/// The DSP, asleep while the MCU counts, wakes in the step of the MCU's write to it, and its answer interrupts the MCU
/// where the steps have it. The handler takes the source out as late as in the test of a write.
#[test]
fn the_dsp_wakes_at_the_write_and_its_answer_finds_the_mcu() {
    // STRH r9, [r12]: CTSIIIDR3
    let mut m = head_with(CLIENTS, 0xE1CC_90B0);
    m.lit(12, CTSI + 0x100).lit(9, 0x0600);
    for (at, v) in [
        (CTSI + 0x12, 0x0600), // CTSIMCUIMCR3: the MDI's two let through
        (0x0C14_B004, 0x0500), // the DSP's hold taken off
        (CTSI + 2, 1),         // the rings ready
    ] {
        m.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
    m.lit(0, IRQ_BASE)
        .lit(1, 1 << wiring::CASCADE_IRQ)
        .op(0xE580_1000 | reg::ENABLE)
        .lit(4, COUNTS + 0x100)
        .lit(10, 0x0C10_0000 + 2 * (M2D_HEAD - 0x6000))
        .op(0xE3A0_5001) // MOV r5, #1
        .op(0xE321_F013)
        .label("turn");
    counts(&mut m, 250, "round");
    m.op(0xE1CA_50B0) // STRH r5, [r10]
        .op(0xE225_5003); // EOR r5, r5, #3
    counts(&mut m, 151, "beside");
    m.b(0xEA, "turn");
    let mut p = Program::new(m.done());
    p.dsp = answers(3);
    let all = same(&p, &[3_001, 9_973, 20_011, 40_009], 15_000);
    let met = word(&all[0], COUNTS + 0x20);
    let turns = word(&all[0], COUNTS + 0x100) / 401;
    let g = all[0].dsp().lead3().unwrap().agent.stats();
    assert!(
        turns > 20 && (turns - 1..=2 * turns + 2).contains(&met),
        "{met} in {turns}: {g:?}"
    );
    assert!(g.wakes.abs_diff(u64::from(turns)) <= 1, "{turns}: {g:?}");
}
