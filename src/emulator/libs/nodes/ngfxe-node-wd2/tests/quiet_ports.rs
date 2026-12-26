// SPDX-License-Identifier: MPL-2.0

//! The DSP's quiet ports (`ngfxe_node_wd2`'s `quiet`) against the machine's own steps, on programs made here
//! ([`support::two`]).

mod support;

use support::asm::Asm;
use support::two::*;

use ngfxe_emu_core::{Jump, Node, PhoneIo, StepNode};
use ngfxe_ip_upp::ctsi::{dsp as dsp_half, iidr_off, tdma};
use ngfxe_ip_upp::{coder, ctsi, mfi, scu, uif};
use ngfxe_ip_wd2::sysicv::{IRQ_BASE, reg};
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::levers::{CTSI_EDGES, DSP_BATCH, QUIET_PORTS};
use ngfxe_subsys_lead3::bus::Lead3Host;

/// The blocks' first ports: the 2G body's CTSI, coder, UIF, SCU and MFI.
const CTSI0: u32 = 0x8000;
const CODER: u32 = 0x8180;
const UIF: u32 = 0x8200;
const SCU: u32 = 0x8380;
const MFI: u32 = 0x8480;
/// The RHEA bridge's `RHEA_ICR`.
const ICR: u32 = 1;

/// The rows apart, then all of them: with the CTSI due at its acting ticks alone, without, and with the DSP's batch.
const ROWS: [&[&str]; 11] = [
    &["quiet-ports.rx-fifo"],
    &["quiet-ports.tx-fifo"],
    &["quiet-ports.mfi-program"],
    &["quiet-ports.mfi-latch"],
    &["quiet-ports.coder-scu"],
    &["quiet-ports.codec"],
    &["quiet-ports.ctsi"],
    &["quiet-ports.rhea"],
    &[QUIET_PORTS, CTSI_EDGES],
    &[QUIET_PORTS],
    &[QUIET_PORTS, DSP_BATCH],
];

/// The DSP at each row's ports, with its own steps between: what it reads in its memory from `0x3020` on, its turns at
/// `0x3000`.
fn at_the_ports() -> Vec<u8> {
    let mut p = Vec::new();
    let reads = [
        MFI + mfi::RXSR / 2,
        MFI + 0x012 / 2,
        MFI + mfi::SIOAAR / 2,
        CODER + coder::CR / 2,
        SCU + scu::AR / 2,
        UIF + uif::CTDB / 2,
        UIF + uif::CSTR / 2,
        CTSI0 + dsp_half::dsp_imcr(4) / 2,
        CTSI0 + iidr_off(4) / 2,
        CTSI0 + dsp_half::RTCSR / 2,
        CTSI0 + tdma::FTC / 2,
        ICR,
    ];
    let writes = [
        (MFI + mfi::tx::TXSR / 2, 0x1234),
        (MFI + mfi::fsm::RXPTR / 2, 0),
        (MFI + mfi::fsm::FPRAR / 2, 0x0055),
        (MFI + mfi::SIOALDR / 2, 0x0AA0),
        (SCU + scu::LDR / 2, 0x0F0F),
        (UIF + uif::CRDB / 2, 0x0102),
        (CTSI0 + dsp_half::dsp_imsr(6) / 2, 0x0400),
        (CTSI0 + dsp_half::dsp_imcr(6) / 2, 0x0400),
        (CTSI0 + tdma::SCSBFTCR / 2, 0x7FFF),
        (ICR, 1),
    ];
    for (k, port) in (0u32..).zip(reads) {
        from_port(&mut p, port, 0x3020 + k);
        work(&mut p, 1 + k);
    }
    for (k, (port, v)) in (0u32..).zip(writes) {
        port16(&mut p, port, v);
        work(&mut p, 2 + 3 * k);
    }
    add_one(&mut p, 0x3000);
    p.extend_from_slice(&far(CODE));
    p
}

/// The quiet accesses `n` counted.
fn quiet(n: &Wd2Node) -> u64 {
    n.fab().quiet_accesses()
}

/// Each row's ports beside an MCU at work and one that waits: the same state, fewer events.
#[test]
fn each_row_s_ports_leave_the_node_as_it_was() {
    for code in [mcu(57), at_the_timer(4_001, 30, Meets::Waited)] {
        let p = at_the_ports();
        let all = same(&|| build(&code, &p), ROWS, &[2_001, 33_331, 200_009]);
        for (n, row) in all.iter().zip(ROWS) {
            assert!(own(n, 0x3000) > 10 && quiet(n) > 10, "{row:?}: {}", quiet(n));
        }
        let events = |n: &Wd2Node| n.fab().dsp.as_deref().unwrap().events;
        let [first, .., every, _] = &all;
        assert!(
            quiet(every) > 200 && events(every) * 4 < events(first),
            "{}",
            quiet(every)
        );
    }
}

/// The timing engine's compare armed a few quarter bits ahead, again and again: each match wakes the DSP in its step.
#[test]
fn a_compare_armed_near_is_met_in_its_step() {
    let mut a = Vec::new();
    put(&mut a, 0x18, 0x1000); // SP
    put(&mut a, 0x4C, 0x1100); // SSP
    put(&mut a, 0x00, 1 << 10); // IER0: vector 10
    port16(&mut a, CTSI0 + dsp_half::dsp_imcr(6) / 2, 1 << 10);
    port16(&mut a, CTSI0 + tdma::FTCLR / 2, 4_999); // a TDMA frame
    let top = CODE + a.len() as u32;
    for k in 0..12 {
        // past the step of the acknowledge, whose device phase would weigh the dues again
        work(&mut a, 4);
        port16(&mut a, CTSI0 + tdma::FTCITR / 2, 400 + 9 * k);
        idle(&mut a);
        put(&mut a, 0x01, 1 << 10); // IFR0
        add_one(&mut a, FRAMES);
        port16(&mut a, CTSI0 + iidr_off(6) / 2, 1 << 10);
    }
    a.extend_from_slice(&far(top));
    for code in [mcu(57), at_the_timer(90_001, 9, Meets::Waited)] {
        let every = same(
            &|| build(&code, &a),
            [&[QUIET_PORTS], &[QUIET_PORTS, DSP_BATCH], &[QUIET_PORTS, CTSI_EDGES]],
            &[2_001, 150_001, 400_009],
        );
        for n in &every {
            assert!(own(n, FRAMES) > 20 && quiet(n) > 20, "{} {}", own(n, FRAMES), quiet(n));
        }
    }
}

/// A mask of the DSP's opened over a frame's request that waits: the interrupt is taken at that step's end.
#[test]
fn a_mask_opened_over_a_request_interrupts_in_its_step() {
    let turn = |a: &mut Vec<u8>| {
        port16(a, CTSI0 + dsp_half::dsp_imsr(4) / 2, AUDIO);
        work(a, 300);
        port16(a, CTSI0 + dsp_half::dsp_imcr(4) / 2, AUDIO);
        work(a, 21);
        add_one(a, 0x3000);
    };
    for code in [mcu(57), at_the_timer(200_003, 9, Meets::Waited)] {
        let every = same(
            &|| interrupted_at(&code, 0x1000, 0x1100, &turn),
            [&[QUIET_PORTS], &[QUIET_PORTS, DSP_BATCH]],
            &[2_001, 40 * FRAME_STEPS + 7, 90 * FRAME_STEPS + 7],
        );
        for n in &every {
            assert!(own(n, FRAMES) > 20 && quiet(n) > 40, "{} {}", own(n, FRAMES), quiet(n));
        }
    }
}

/// The MCU at the CTSI's timer, `turns` rounds of a count between: each match, two input edges a count and nine counts on,
/// is met as `how`, acknowledged, counted at `0x0A001020`, the counter read, and the next match set.
fn at_the_tick(turns: u32, how: Meets) -> Vec<u32> {
    let mut m = Asm::default();
    m.b(0xEA, "start");
    for _ in 0..5 {
        m.op(0xE1A0_0000);
    }
    m.label("irq") // 0x18
        .op(0xE1CC_90B0) // STRH r9, [r12]
        .op(0xE287_7001) // ADD r7, r7, #1
        .op(0xE582_7020) // STR r7, [r2, #0x20]
        .op(0xE150_60B2) // LDRH r6, [r0, #-2]: MTCR
        .op(0xE582_6024) // STR r6, [r2, #0x24]
        .op(0xE285_5009) // ADD r5, r5, #9
        .op(0xE1C0_50B0) // STRH r5, [r0]: MTITR
        .op(0xE25E_F004) // SUBS pc, lr, #4
        .label("start");
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(5, 9)
        .lit(9, 1 << 7) // the timer's match, bit 7 of the third group
        .lit(11, IRQ_BASE)
        .lit(12, CTSI + 0x100)
        .lit(1, CTSI_SOURCE)
        .op(0xE58B_1000 | reg::ENABLE)
        .lit(0, CTSI + 0x12)
        .op(0xE1C0_90B0) // STRH r9, [r0]
        .lit(0, CTSI + ctsi::MTPLR)
        .lit(1, 1)
        .op(0xE1C0_10B0) // STRH r1, [r0]
        .lit(0, CTSI + ctsi::MTITR)
        .op(0xE1C0_50B0)
        .op(0xE321_F013) // MSR CPSR_c, #0x13
        .label("turn")
        .op(0xE3A0_3000 | (turns & 0xFF)) // MOV r3, #turns
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round");
    if how == Meets::Waited {
        m.op(0xEE07_9F90); // MCR p15, 0, r9, c7, c0, 4
    }
    m.b(0xEA, "turn");
    m.done()
}

/// The CTSI's timer matches and its sleep clock runs on with a device phase at its acting ticks alone: the interrupts come
/// in their steps, every save is the steps' own, and the quiet window passes input edges, one each 793 steps.
#[test]
fn the_clock_s_idle_edges_bring_no_device_phase() {
    for how in [Meets::Waited, Meets::Taken] {
        for p in [dsp(), at_the_ports()] {
            let points: Vec<u64> = (1..9).map(|k| 75_011 * k).collect();
            let make = || build(&at_the_tick(9, how), &p);
            let [_, on] = same(&make, [&[], &[CTSI_EDGES]], &points);
            let mut off = make();
            run(&mut off, points[7]);
            let met = on.fab().word(0x0A00_1020).unwrap();
            assert!(met > 15, "{how:?}: {met}");
            let ahead = |n: &Wd2Node| n.fab().quiet_until.saturating_sub(n.fab().cx.now);
            assert!(ahead(&off) <= 794, "{}", ahead(&off));
        }
    }
    // with nothing else due, the window reaches the match
    let mut n = build(&at_the_tick(9, Meets::Waited), &idles());
    assert!(n.set_speed(CTSI_EDGES, true));
    run(&mut n, 300_007);
    let ahead = n.fab().quiet_until - n.fab().cx.now;
    assert!(ahead > 2 * 794, "{ahead}");
    // the switch off again: a tick at every edge goes on from there
    let mut slow = build(&at_the_tick(9, Meets::Waited), &idles());
    run(&mut slow, 300_007);
    assert!(n.set_speed(CTSI_EDGES, false));
    assert!(state(&mut n) == state(&mut slow));
    for until in [301_811, 400_009] {
        for n in [&mut n, &mut slow] {
            run(n, until);
        }
        assert!(state(&mut n) == state(&mut slow), "{until}");
    }
}

/// A phone that is off ticks no CTSI, and the machine jumps over the time. A save then holds the block as the power-off
/// left it, the edges by then taken: the timer's next match, about 14,300 steps on, is not met, one step after the
/// power-off or ten seconds. A match would leave an interrupt waiting, with which no machine can be saved.
#[test]
fn a_phone_that_is_off_is_saved_as_the_power_off_left_it() {
    let make = || build(&at_the_tick(9, Meets::Waited), &idles());
    for at in [300_007, 301_811, 307_013] {
        let [mut every, mut acting] = [make(), make()];
        assert!(acting.set_speed(CTSI_EDGES, true));
        for n in [&mut every, &mut acting] {
            run(n, at);
        }
        let passed = every.fab().quiet_until < acting.fab().quiet_until;
        assert!(passed, "{at}: no edge is passed over");
        for n in [&mut every, &mut acting] {
            n.power_off();
        }
        for steps in [1, 260_000_000] {
            for n in [&mut every, &mut acting] {
                n.jump(steps, Jump::Off);
            }
            assert!(state(&mut every) == state(&mut acting), "off at {at}, {steps} on");
        }
        // and the switch moves nothing there
        assert!(acting.set_speed(CTSI_EDGES, false));
        assert!(state(&mut every) == state(&mut acting), "off at {at}, the switch off");
    }
}

/// What the machine sleeps by, the node's next due, stays the next input edge while the quiet window passes over it: a
/// sleep taken whole over a slice's end is as long as with a tick at every edge.
#[test]
fn a_sleep_ends_at_the_next_input_edge_still() {
    let make = || build(&at_the_timer(90_001, 9, Meets::Waited), &idles());
    let [mut off, mut on] = [make(), make()];
    assert!(on.set_speed(CTSI_EDGES, true));
    let mut passed = 0;
    for until in (0..400).map(|k| 40_013 + 331 * k) {
        for n in [&mut off, &mut on] {
            run(n, until);
        }
        assert_eq!(on.next_due(), off.next_due(), "{until}");
        passed += u32::from(on.fab().quiet_until > off.fab().quiet_until);
    }
    assert!(passed > 200, "{passed}");
}

/// An access to a port holds the DSP for the wait states its program set in the bridge's `RHEA_CMR`: a turn with twenty
/// of them grows by as many cycles for each wait state more, read or written, and the switches and blocks keep to it.
#[test]
fn a_port_s_access_waits_as_the_program_set_the_bridge() {
    const CMR: u32 = 0;
    const WRITES: u32 = 8;
    const READS: u32 = 12;
    let program = |cmr: u32| {
        let mut p = Vec::new();
        port16(&mut p, CMR, cmr);
        let top = CODE + p.len() as u32;
        for k in 0..READS {
            from_port(&mut p, MFI + mfi::RXSR / 2, 0x3020 + k);
        }
        for k in 0..WRITES {
            port16(&mut p, MFI + mfi::tx::TXSR / 2, k);
        }
        add_one(&mut p, 0x3000);
        p.extend_from_slice(&far(top));
        p
    };
    // the MCU lets the DSP go and does nothing more
    let mut m = Asm::default();
    release(&mut m);
    let code = m.label("rest").b(0xEA, "rest").done();
    // the cycles from one turn's end to a later one's, a turn
    let turn = |cmr: u32| {
        let mut n = build(&code, &program(cmr));
        let mut at = |turns: u16| {
            while own(&n, 0x3000) < turns {
                let next = n.clock().steps + 1;
                assert!(next < 100_000, "{} turns", own(&n, 0x3000));
                run(&mut n, next);
            }
            let c = n.dsp().lead3().unwrap().agent.core();
            (c.cycles(), u64::from(own(&n, 0x3000)))
        };
        let (a, b) = (at(20), at(220));
        (b.0 - a.0) as f64 / (b.1 - a.1) as f64
    };
    // the fields of the bridge's timeout and priority cost nothing, nor do the wait states of its own registers
    let [none, rest, four, seven] = [0x0000, 0xFE3C, 0xFF20, 0x01C0].map(turn);
    let more = |t: f64| ((t - none) / f64::from(READS + WRITES) * 10.0).round() / 10.0;
    assert_eq!([rest, four, seven].map(more), [0.0, 4.0, 7.0], "{none} cycles a turn");
    let [batches, blocks] = same(
        &|| stacked(build(&mcu(57), &program(0xFF20)), CODE),
        [&[DSP_BATCH, QUIET_PORTS], &[BLOCKS]],
        &[2_001, 33_331],
    );
    for n in [batches, blocks] {
        assert!(own(&n, 0x3000) > 150, "{}", own(&n, 0x3000));
    }
}
