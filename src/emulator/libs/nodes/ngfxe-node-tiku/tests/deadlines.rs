// SPDX-License-Identifier: MPL-2.0

//! Timer4 driven as 05.50's deadline queue drives it (`ngfxe_ip_wd2::timer`, the node's wiring): its handler never
//! acknowledges at the IRQ controller. A periodic entry re-arms the counter with `DELTA` at each zero; the queue's last
//! entry disables the source and stops the counter, and the next first deadline arms it again with `COUNT`. Neither
//! keeps the core in its interrupt, and a deadline armed again is taken at its zero, not at once. Timer0–3, which the
//! firmware runs through its timer table, come at theirs the same way.

mod support;

use support::asm::Asm;

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::{AgentId, Node, StepNode, Time};
use ngfxe_ip_wd2::timer;
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, board_facts, wiring};
use ngfxe_products_tiku::products::rh12::RH12_0660;

const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// BRAIN's `SCR.SET`: bit 0 selects the PLL as the MCU's clock.
const SCR_SET: u32 = 0x0C3A_0004;
/// The IRQ controller (`ngfxe_ip_wd2::icv`): bank 0's `ENABLE` at 8, `DISABLE` at 0xC.
const ICV: u32 = 0x0C3A_1000;
/// Timer4, wired to the IRQ controller's bank 0 bit 7: `MODE` at 4, `PRESCALER` at 0xC, `COUNT` at 0x10, `DELTA` at
/// 0x14.
const TIMER4: u32 = 0x0C3C_0080;
/// The counts between deadlines: some 5,050 steps at the counter's 20.583 MHz.
const PERIOD: u32 = 4000;
/// How long each program runs, in steps.
const STEPS: u64 = 200_000;

const B: u32 = 0xEA;
const BEQ: u32 = 0x0A;
const BNE: u32 = 0x1A;

/// A die with the PLL selected, then `a`'s code at the entry, the IRQ vector branching to its label `irq`.
fn build(a: &mut Asm) -> TikuNode {
    let mut code = vec![
        0xE59F_C008, // LDR r12, [pc, #8]: SCR.SET
        0xE3A0_B001, // MOV r11, #1
        0xE58C_B000, // STR r11, [r12]
        0xEA00_0000, // B over the literal
        SCR_SET,
    ];
    let to = a.addr("irq") + 4 * code.len() as u32;
    code.extend(a.done());
    let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
    for (k, w) in code.iter().enumerate() {
        die[ENTRY as usize + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
    }
    let vector = 0xEA00_0000 | (to.wrapping_sub(0x18 + 8) >> 2) & 0x00FF_FFFF;
    die[0x18..][..4].copy_from_slice(&vector.to_le_bytes());
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    TikuBuilder::build(
        &r,
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media,
        &Accel::default(),
    )
    .unwrap()
}

/// The SDRAM's address on the board.
fn sdram() -> u32 {
    let n = build(Asm::default().label("irq"));
    let f = n.fab();
    f.view
        .regions()
        .iter()
        .find(|r| r.backing.is_some_and(|b| b.store == f.ids.sdram))
        .unwrap()
        .base
}

/// Runs to step `until`: the node's plain batch, else the general step.
fn run(n: &mut TikuNode, until: u64) {
    let mut lines = Vec::new();
    while n.clock().steps < until {
        let p = n.run_plain(AgentId(0), until, &[]);
        assert!(p.halt.is_none(), "no DSP runs here");
        if p.steps == 0 {
            let b = Time(n.clock().now.0 + TPS);
            let _ = n.run_agent(AgentId(0), b);
            n.device_phase(b);
        }
        assert_eq!(n.take_stop(), None);
        n.take_diags(&mut lines);
    }
}

/// The stacks (IRQ's, SVC's), Timer4 armed as the queue's first deadline (`MODE ← 1`, `PRESCALER ← 0`, `COUNT ← n`,
/// then its source enabled), `r8` (the handler's entries) and `r10` (the main loop's passes) zero, interrupts on.
fn start(a: &mut Asm) {
    let s = sdram();
    a.lit(13, s + 0x8000)
        .op(0xE321_F0D2) // MSR CPSR_c, #0xD2: IRQ mode, masked
        .lit(13, s + 0x9000)
        .op(0xE321_F0D3) // MSR CPSR_c, #0xD3: SVC, masked
        .lit(6, TIMER4)
        .op(0xE3A0_1001) // MOV r1, #1
        .op(0xE586_1004) // STR r1, [r6, #4]: MODE ← 1
        .op(0xE3A0_1000) // MOV r1, #0
        .op(0xE586_100C) // STR r1, [r6, #0xC]: PRESCALER ← 0
        .lit(1, PERIOD)
        .op(0xE586_1010) // STR r1, [r6, #0x10]: COUNT ← n
        .lit(5, ICV)
        .op(0xE3A0_1080) // MOV r1, #0x80
        .op(0xE585_1008) // STR r1, [r5, #8]: the source enabled
        .op(0xE3A0_8000) // MOV r8, #0
        .op(0xE3A0_A000) // MOV r10, #0
        .op(0xE321_F013); // MSR CPSR_c, #0x13: SVC, interrupts on
}

/// The handler's head: `r0`–`r3` and `lr` saved, one entry more in `r8`, Timer4's count as it enters in `r7`.
fn irq_in(a: &mut Asm) {
    a.label("irq")
        .op(0xE92D_400F) // STMDB sp!, {r0-r3, lr}
        .op(0xE288_8001) // ADD r8, r8, #1
        .lit(0, TIMER4)
        .op(0xE590_7010); // LDR r7, [r0, #0x10]: the count
}

/// The handler's return.
fn irq_out(a: &mut Asm) {
    a.op(0xE8BD_400F) // LDMIA sp!, {r0-r3, lr}
        .op(0xE25E_F004); // SUBS pc, lr, #4
}

/// A periodic entry: each zero's handler writes the next interval to `DELTA` and nothing to the controller, as the
/// media player's 20 ms clock is served. The handler runs once a period and the main loop runs between.
#[test]
fn a_periodic_deadline_re_armed_with_delta_takes_one_interrupt_a_period() {
    let mut a = Asm::default();
    start(&mut a);
    a.label("main").op(0xE28A_A001).b(B, "main"); // ADD r10, r10, #1
    irq_in(&mut a);
    a.lit(1, PERIOD).op(0xE580_1014); // STR r1, [r0, #0x14]: DELTA ← the next interval
    irq_out(&mut a);
    let mut n = build(&mut a);
    run(&mut n, STEPS);
    let (entries, passes) = (n.core().gpr(8), n.core().gpr(10));
    // the counts by the end, less the start's few hundred steps: a zero every PERIOD of them
    let (num, den) = timer::clock_on(TIME_BASE.master_hz()).unwrap().ratio();
    let want = (STEPS * TPS * den / num / u64::from(PERIOD)) as u32;
    assert!(
        entries + 1 >= want && entries <= want,
        "{entries} entries, about {want} wanted"
    );
    assert!(
        passes > 20 * entries,
        "the main loop ran between the interrupts: {passes} passes"
    );
}

/// The queue's last entry: its handler disables the source and stops the counter, and acknowledges nothing; the next
/// first deadline arms it again (`MODE ← 1`, `PRESCALER ← 0`, `COUNT ← n`, then the source enabled). That deadline is
/// taken at its zero, the count just past it, not as the source is enabled.
#[test]
fn a_deadline_armed_again_after_the_queue_emptied_is_taken_at_its_zero() {
    let mut a = Asm::default();
    start(&mut a);
    a.label("first")
        .op(0xE358_0000) // CMP r8, #0
        .b(BEQ, "first")
        .op(0xE3A0_1001) // MOV r1, #1
        .op(0xE586_1004) // STR r1, [r6, #4]: MODE ← 1
        .op(0xE3A0_1000) // MOV r1, #0
        .op(0xE586_100C) // STR r1, [r6, #0xC]: PRESCALER ← 0
        .lit(1, PERIOD)
        .op(0xE586_1010) // STR r1, [r6, #0x10]: COUNT ← n
        .op(0xE3A0_1080) // MOV r1, #0x80
        .op(0xE585_1008) // STR r1, [r5, #8]: the source enabled again
        .label("second")
        .op(0xE28A_A001) // ADD r10, r10, #1
        .op(0xE358_0002) // CMP r8, #2
        .b(BNE, "second")
        .label("end")
        .b(B, "end");
    irq_in(&mut a);
    a.lit(1, ICV)
        .op(0xE3A0_2080) // MOV r2, #0x80
        .op(0xE581_200C) // STR r2, [r1, #0xC]: the source disabled
        .op(0xE3A0_2000) // MOV r2, #0
        .op(0xE580_2004); // STR r2, [r0, #4]: MODE ← 0, the counter stopped
    irq_out(&mut a);
    let mut n = build(&mut a);
    run(&mut n, STEPS);
    let (entries, count, passes) = (n.core().gpr(8), n.core().gpr(7), n.core().gpr(10));
    assert_eq!(entries, 2, "both deadlines taken, each once");
    assert!(
        count >= 0x00FF_FF00,
        "the second taken just past its zero, not at once: the count {count:#X}"
    );
    assert!(passes > 100, "the main loop waited for it: {passes} passes");
}

/// Timer0–3 as the timer table's driver runs them: the source masked and the counter stopped, then `PRESCALER`, `COUNT`
/// and `MODE` written and the source enabled, with no acknowledge. The timer's routine stops it from its handler, which
/// leaves the request unacknowledged, and starts it again later. Each start is taken once, at its zero.
#[test]
fn each_timer_of_the_table_is_taken_at_its_zero_each_time_it_is_started() {
    for (k, &(bank, bit)) in wiring::TIMER_LINES.iter().enumerate() {
        assert_eq!(bank, 0, "the test drives bank 0");
        let mask = 1u32 << bit; // an immediate of its own below: bits 3 to 6
        let base = timer::base(k);
        let arm = |a: &mut Asm| {
            a.op(0xE3A0_1000) // MOV r1, #0
                .op(0xE586_100C) // STR r1, [r6, #0xC]: PRESCALER ← 0
                .lit(1, PERIOD)
                .op(0xE586_1010) // STR r1, [r6, #0x10]: COUNT ← n
                .op(0xE3A0_1001) // MOV r1, #1
                .op(0xE586_1004) // STR r1, [r6, #4]: MODE ← 1
                .op(0xE3A0_1000 | mask) // MOV r1, #mask
                .op(0xE585_1008); // STR r1, [r5, #8]: the source enabled
        };
        let s = sdram();
        let mut a = Asm::default();
        a.lit(13, s + 0x8000)
            .op(0xE321_F0D2) // MSR CPSR_c, #0xD2: IRQ mode, masked
            .lit(13, s + 0x9000)
            .op(0xE321_F0D3) // MSR CPSR_c, #0xD3: SVC, masked
            .lit(6, base)
            .lit(5, ICV)
            .op(0xE3A0_8000) // MOV r8, #0
            .op(0xE3A0_A000); // MOV r10, #0
        arm(&mut a);
        a.op(0xE321_F013) // MSR CPSR_c, #0x13: SVC, interrupts on
            .label("first")
            .op(0xE358_0000) // CMP r8, #0
            .b(BEQ, "first");
        arm(&mut a);
        a.label("second")
            .op(0xE28A_A001) // ADD r10, r10, #1
            .op(0xE358_0002) // CMP r8, #2
            .b(BNE, "second")
            .label("end")
            .b(B, "end")
            .label("irq")
            .op(0xE92D_400F) // STMDB sp!, {r0-r3, lr}
            .op(0xE288_8001) // ADD r8, r8, #1
            .op(0xE596_7010) // LDR r7, [r6, #0x10]: the count
            .op(0xE3A0_2000 | mask) // MOV r2, #mask
            .op(0xE585_200C) // STR r2, [r5, #0xC]: the source disabled
            .op(0xE3A0_2000) // MOV r2, #0
            .op(0xE586_2004); // STR r2, [r6, #4]: MODE ← 0, the counter stopped
        irq_out(&mut a);
        let mut n = build(&mut a);
        run(&mut n, STEPS);
        let (entries, count, passes) = (n.core().gpr(8), n.core().gpr(7), n.core().gpr(10));
        assert_eq!(entries, 2, "timer {k}: both starts taken, each once");
        assert!(
            count >= 0x00FF_FF00,
            "timer {k}: the second taken just past its zero, not at once: the count {count:#X}"
        );
        assert!(passes > 100, "timer {k}: the main loop waited for it: {passes} passes");
    }
}
