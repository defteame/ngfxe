// SPDX-License-Identifier: MPL-2.0

//! A reset of the chip the MCU's code asks while the DSP is at work ([`support::two`]): the step it falls in, both cores
//! after it and every section's bytes are the machine's own steps', with every way the node runs ahead of them.

mod support;

use support::asm::Asm;
use support::two::*;

use ngfxe_emu_core::{Node, StepNode};
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::levers::{DSP_BATCH, MCU_LEAD, MCU_LEAD_BACK, MCU_STRETCH, QUIET_PORTS};

const POINTS: [u64; 4] = [9_001, 33_331, 80_003, 200_009];

/// The MCU's starts, counted in the SDRAM.
const STARTS: u32 = 0x0A00_1040;

/// The MCU at the memory it shares with the DSP, which it releases at each start: `turns` turns of `rounds` rounds of a
/// count, then a reset of the chip, `CTSIARR` ← `value`.
fn restarts(turns: u32, rounds: u32, value: u32) -> Vec<u32> {
    let mut m = Asm::default();
    m.lit(2, 0x0A00_1000)
        .op(0xE592_7040) // LDR r7, [r2, #0x40]
        .op(0xE287_7001) // ADD r7, r7, #1
        .op(0xE582_7040); // STR r7, [r2, #0x40]
    release(&mut m);
    m.lit(11, SHARED_MCU)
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

/// Resets again and again beside a DSP at work: step by step, in batches and with the MCU ahead of the DSP, its code
/// interpreted and in blocks, the same bytes at each point. No instruction after the store runs, the DSP starts again
/// each time and its memory is kept.
#[test]
fn a_reset_beside_the_dsp_is_the_machine_s_own() {
    let all = [MCU_LEAD_BACK, MCU_LEAD, MCU_STRETCH, DSP_BATCH, QUIET_PORTS];
    let p = dsp();
    for (turns, rounds, value) in [(90, 23, 4), (17, 170, 8)] {
        let make = || build(&restarts(turns, rounds, value), &p);
        let [n, ..] = same(&make, [&[MCU_LEAD], &all[1..], &all], &POINTS);
        let starts = n.fab().word(STARTS).unwrap();
        assert!(starts > 8, "{starts} starts");
        assert_eq!(n.fab().word(STARTS + 4), Some(0), "an instruction after the reset ran");
        assert_eq!(n.fab().d.ctsi.arr, value as u16, "what the start reads");
        assert!(own(&n, 0x3000) > 2 * starts as u16, "the DSP ran at each start");
        assert!(n.lead_stats().leads > 50, "{:?}", n.lead_stats());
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
