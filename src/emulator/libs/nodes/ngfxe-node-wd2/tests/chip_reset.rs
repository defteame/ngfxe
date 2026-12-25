// SPDX-License-Identifier: MPL-2.0

//! A reset of the chip the MCU's code asks while the DSP is at work ([`support::two`]): the step it falls in, both cores
//! after it and every section's bytes are the machine's own steps', with every way the node runs ahead of them.

mod support;

use support::asm::Asm;
use support::two::*;

use ngfxe_emu_core::{Node, StepNode};
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::levers::{DSP_BATCH, MCU_LEAD, MCU_LEAD_BACK, MCU_STRETCH, QUIET_PORTS, TWO_CORES};

const POINTS: [u64; 4] = [9_001, 33_331, 80_003, 200_009];

/// The MCU's starts, counted in the SDRAM.
const STARTS: u32 = 0x0A00_1040;

/// The MCU at the memory it shares with the DSP, which it releases at each start: `turns` turns of `rounds` rounds of a
/// count, then a reset of the chip, `CTSIARR` ← `value`. `memory` is where the two meet at each turn.
fn restarts(turns: u32, rounds: u32, value: u32, memory: u32) -> Vec<u32> {
    let mut m = Asm::default();
    m.lit(2, 0x0A00_1000)
        .op(0xE592_7040) // LDR r7, [r2, #0x40]
        .op(0xE287_7001) // ADD r7, r7, #1
        .op(0xE582_7040); // STR r7, [r2, #0x40]
    release(&mut m);
    m.lit(11, memory)
        .op(0xE3A0_4000 | turns) // MOV r4, #turns
        .label("turn")
        .op(0xE3A0_3000 | rounds) // MOV r3, #rounds
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round")
        .op(0xE1DB_A0B0) // LDRH r10, [r11]
        .op(0xE088_800A) // ADD r8, r8, r10
        .op(0xE582_8008) // STR r8, [r2, #8]
        .op(0xE1CB_61B0) // STRH r6, [r11, #0x10]
        .op(0xE254_4001) // SUBS r4, r4, #1
        .b(0x1A, "turn")
        .lit(0, CTSI)
        .op(0xE3A0_1000 | value) // MOV r1, #value
        .op(0xE1C0_10B0) // STRH r1, [r0]
        // nothing after the store runs
        .op(0xE582_1044) // STR r1, [r2, #0x44]
        .label("stay")
        .b(0xEA, "stay");
    m.done()
}

/// Resets again and again beside a DSP at work: step by step, in batches, with the MCU ahead of the DSP and the DSP on a
/// processor core of its own, its code interpreted and in blocks, the same bytes at each point. No instruction after the
/// store runs, the DSP starts again each time and its memory is kept.
#[test]
fn a_reset_beside_the_dsp_is_the_machine_s_own() {
    /// The API RAM: the MCU at the large RAM has the DSP home before the reset does.
    const API_RAM: u32 = 0x0C10_0700;
    let all = [MCU_LEAD_BACK, MCU_LEAD, MCU_STRETCH, DSP_BATCH, QUIET_PORTS];
    let apart = [TWO_CORES, "two-cores.idle", "two-cores.turns"];
    let p = dsp();
    for (turns, rounds, value) in [(90, 23, 4), (17, 170, 8)] {
        let make = || build(&restarts(turns, rounds, value, SHARED_MCU), &p);
        let [n, ..] = same(&make, [&[MCU_LEAD], &all[1..], &all, &apart], &POINTS);
        let starts = n.fab().word(STARTS).unwrap();
        assert!(starts > 8, "{starts} starts");
        assert_eq!(n.fab().word(STARTS + 4), Some(0), "an instruction after the reset ran");
        assert_eq!(n.fab().d.ctsi.arr, value as u16, "what the start reads");
        assert!(own(&n, 0x3000) > 2 * starts as u16, "the DSP ran at each start");
        assert!(n.lead_stats().leads > 50, "{:?}", n.lead_stats());
        let [two] = same(
            &|| build(&restarts(turns, rounds, value, API_RAM), &p),
            [&apart],
            &POINTS,
        );
        let s = two.two_cores_stats();
        assert!(s.outs > 2 && s.homes[5] > 2 && s.late == 0, "out at a reset: {s:?}");
        let blocks = [MCU_LEAD_BACK, MCU_LEAD, DSP_BATCH, QUIET_PORTS, BLOCKS];
        for n in same(&|| stacked(make(), CODE), [&blocks[1..], &blocks], &POINTS) {
            let (instrs, _, made) = ran(&n);
            assert!(made > 1 && instrs > 0, "{instrs} instructions in {made} blocks");
        }
    }
}

/// The DSP is held from the reset until the MCU releases it, and does not run in the rest of the step the reset is asked
/// in.
#[test]
fn a_reset_holds_the_dsp() {
    // one start that releases the DSP, then a start that does not
    let mut m = Asm::default();
    m.lit(2, 0x0A00_1000)
        .op(0xE592_7040) // LDR r7, [r2, #0x40]
        .op(0xE287_7001) // ADD r7, r7, #1
        .op(0xE582_7040) // STR r7, [r2, #0x40]
        .op(0xE357_0001) // CMP r7, #1
        .b(0x1A, "stay");
    release(&mut m);
    m.lit(3, 5_000)
        .label("round")
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round")
        .lit(0, CTSI)
        .op(0xE3A0_1008) // MOV r1, #8
        .op(0xE1C0_10B0) // STRH r1, [r0]
        .label("stay")
        .b(0xEA, "stay");
    let mut n = build(&m.done(), &dsp());
    let count = |n: &Wd2Node| own(n, 0x3000);
    let mut at = 0;
    while n.fab().word(STARTS) != Some(2) {
        at += 1;
        assert!(at < 40_000, "no reset");
        run(&mut n, at);
    }
    let (was, open) = (count(&n), n.agents()[1].gate().is_open());
    assert!(was > 2 && !open, "the DSP ran ({was}) and is held");
    run(&mut n, at + 20_000);
    assert_eq!(count(&n), was, "the DSP is held");
    assert!(n.powered(), "the phone is on");
}

/// The DSP does nothing after the MCU's store in the step a reset is asked in. It counts without a pause here, so that one
/// step more shows in its count, and the reset meets it at several places of its loop.
#[test]
fn a_reset_ends_the_dsp_s_step() {
    let mut p = Vec::new();
    for _ in 0..64 {
        add_one(&mut p, TURNS);
    }
    p.extend_from_slice(&far(CODE));
    for rounds in 20..28 {
        let mut n = build(&restarts(90, rounds, 8, SHARED_MCU), &p);
        let (mut before, mut last) = (0, 0);
        while !n.fab().d.chip_reset.asked && n.fab().d.ctsi.arr != 8 {
            (before, last) = (last, own(&n, TURNS));
            let next = n.clock().steps + 1;
            assert!(next < 40_000, "no reset");
            run(&mut n, next);
        }
        assert_ne!(last, before, "{rounds}: it counts in the step before");
        assert_eq!(own(&n, TURNS), last, "{rounds}: it ran on after the store");
    }
}

/// A transfer of the DSP's own DMA under way at a reset of the chip goes with it, and its end is not asked for. The DSP's
/// next start finds the DMA as at power-on, and the transfer it starts ends in its own time.
#[test]
fn a_reset_drops_a_transfer_of_the_dsp_s_own_dma() {
    // one transfer ends between two resets, and the reset meets the next
    let program = at_its_dma(&|p| transfer(p, 1, 2_500, 0, dsp_word(0x0A10_0000), 0x0201));
    let make = || build(&restarts(90, 23, 4, SHARED_MCU), &program);
    let dma = |n: &Wd2Node| n.fab().d.lle.as_deref().unwrap().dma.clone();
    let until = |n: &mut Wd2Node, there: &dyn Fn(&Wd2Node) -> bool| {
        while !there(n) {
            let next = n.clock().steps + 1;
            assert!(next < 40_000, "not there: {:?}", dma(n));
            run(n, next);
        }
    };
    let mut n = make();
    until(&mut n, &|n| dma(n).n_started == 2);
    let due = dma(&n).due();
    until(&mut n, &|n| n.fab().word(STARTS) == Some(2));
    assert!(n.clock().steps < due, "the second one is under way");
    let d = dma(&n);
    assert_eq!(
        (d.due(), d.n_done, d.n_started),
        (u64::MAX, 1, 2),
        "it goes with the chip"
    );
    assert!(d.word.iter().all(|w| *w == 0), "the ports at reset: {:X?}", d.word);
    until(&mut n, &|n| dma(n).n_started == 3);
    let next = dma(&n).due();
    assert!(next > due + 1, "{next}, {due}");
    run(&mut n, next - 1);
    assert_eq!((dma(&n).n_done, own(&n, ENDS)), (1, 1), "nothing of the second");
    run(&mut n, next);
    assert_eq!(dma(&n).n_done, 2);
    until(&mut n, &|n| own(n, ENDS) == 2);
    // and the same with every way the node runs ahead of the DSP, reset after reset
    let all = [MCU_LEAD_BACK, MCU_LEAD, MCU_STRETCH, DSP_BATCH, QUIET_PORTS];
    let [_, n] = same(&make, [&[MCU_LEAD], &all], &POINTS);
    let (d, starts) = (dma(&n), n.fab().word(STARTS).unwrap());
    let dropped = (d.n_started - d.n_done) as u32;
    assert!(
        starts > 50 && dropped + 1 >= starts,
        "{dropped} dropped in {starts} starts"
    );
    assert!(d.n_done as u32 + 1 >= starts, "{d:?}");
}
