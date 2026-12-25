// SPDX-License-Identifier: MPL-2.0

//! The DSP's writes of what the API RAM holds already (`ngfxe_node_wd2::levers`'s `quiet-writes`) against the machine's
//! own steps, on programs made here ([`support::two`]).

mod support;

use support::asm::Asm;
use support::two::*;

use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::levers::QUIET_WRITES;

/// A word of the API RAM behind the mailboxes' cursors, and the MCU's halfword there.
const WORD: u32 = 0x6210;
const WORD_MCU: u32 = 0x0C10_0420;

/// The app's switches, then the rule with them, the DSP interpreted and in blocks.
const ROWS: [&[&str]; 3] = [&[], &[QUIET_WRITES], &[QUIET_WRITES, BLOCKS]];

/// One value written again and again, then another: the MCU at work and one that waits read each, the node is as the steps
/// leave it, and the values written again are no events.
#[test]
fn a_value_written_again_leaves_the_node_as_it_was() {
    let mut p = Vec::new();
    for v in [0x1234, 0x1235] {
        for k in 0..12 {
            put(&mut p, WORD, v);
            work(&mut p, 2 + 3 * k);
        }
        add_one(&mut p, 0x3000);
    }
    p.extend_from_slice(&far(CODE));
    for (period, turns, how) in [(4_001, 30, Meets::Waited), (1_607, 5, Meets::Taken)] {
        let code = at_the_timer_and(period, turns, how, |m| {
            m.lit(10, WORD_MCU)
                .op(0xE1DA_A0B0) // LDRH r10, [r10]
                .op(0xE088_800A) // ADD r8, r8, r10
                .op(0xE582_8008); // STR r8, [r2, #8]
        });
        let make = || stacked(build(&code, &p), CODE);
        let [_, on, blocks] = same(&make, ROWS, &[2_001, 33_331, 200_009]);
        let mut off = make();
        run(&mut off, 200_009);
        let events = |n: &Wd2Node| n.fab().dsp.as_deref().unwrap().events;
        assert!(own(&on, 0x3000) > 10 && own(&on, WORD) & !1 == 0x1234);
        assert!(events(&on) * 4 < events(&off), "{} of {}", events(&on), events(&off));
        assert_eq!(events(&on), events(&blocks));
    }
}

/// `n` `NOP`s, a cycle each: what follows lies elsewhere in its step.
fn nops(p: &mut Vec<u8>, n: u32) {
    for _ in 0..n {
        ins(p, "0010000E", &[], None);
    }
}

/// The MCU in a loop that only reads the word until it changes: it leaves at the read it would, with the reads counted that
/// it would have made, whether the values written meanwhile are events or not.
#[test]
fn a_word_waited_for_changes_at_the_same_read() {
    let mut m = Asm::default();
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(10, WORD_MCU)
        .label("poll")
        .op(0xE1DA_40B0) // LDRH r4, [r10]
        .op(0xE154_0005) // CMP r4, r5
        .b(0x0A, "poll")
        .op(0xE1A0_5004) // MOV r5, r4
        .op(0xE088_8004) // ADD r8, r8, r4
        .op(0xE287_7001) // ADD r7, r7, #1
        .op(0xE582_7020) // STR r7, [r2, #0x20]
        .op(0xE582_8024) // STR r8, [r2, #0x24]
        .b(0xEA, "poll");
    let code = m.done();
    let mut p = Vec::new();
    for (k, v) in (0..).zip([0x1234, 0x1235, 0x0055]) {
        for n in 0..9 {
            put(&mut p, WORD, v);
            nops(&mut p, n % 6);
            work(&mut p, 1 + 7 * n + k);
        }
    }
    p.extend_from_slice(&far(CODE));
    let make = || stacked(build(&code, &p), CODE);
    for n in same(&make, ROWS, &[2_001, 33_331, 200_009]) {
        let met = n.fab().word(0x0A00_1020).unwrap();
        assert!(met > 100, "{met}");
    }
}

/// The ring's head moved behind words written again, and before some, at every cycle of a step: the mail wakes the MCU in
/// its step.
#[test]
fn mail_behind_values_written_again_wakes_the_mcu_in_its_step() {
    let mut p = Vec::new();
    put(&mut p, D2M + 126 + 2, 2);
    let top = CODE + p.len() as u32;
    for k in 0..14 {
        for _ in 0..3 {
            put(&mut p, WORD, 0x55AA);
            work(&mut p, 60);
        }
        nops(&mut p, k);
        let head = [126, 0][k as usize % 2];
        put(&mut p, D2M_HEAD, head);
        put(&mut p, D2M_HEAD, head);
        put(&mut p, WORD, 0x55AA);
    }
    p.extend_from_slice(&far(top));
    for how in [Some(Meets::Waited), Some(Meets::Taken), None] {
        let make = || stacked(build(&at_the_mail(5, how), &p), CODE);
        let all = same(&make, ROWS, &[2_001, 33_331, 200_009, 600_011]);
        for n in &all {
            let met = n.fab().word(0x0A00_1020).unwrap();
            assert!(met > 5, "{how:?}: {met}");
        }
    }
}

/// The codec interface started by a port, a value written again right behind it, at every cycle of a step: the step stays
/// touched, so the frames fall due in the steps they would.
#[test]
fn a_port_s_touch_stays_behind_a_value_written_again() {
    let make = |k| {
        let mut p = Vec::new();
        put(&mut p, WORD, 0x55AA);
        port16(&mut p, CTSI_DSPIMCR5, AUDIO);
        work(&mut p, 2_000);
        nops(&mut p, k);
        port16(&mut p, UIFCRCR, 0x3C00);
        put(&mut p, WORD, 0x55AA);
        let top = CODE + p.len() as u32;
        work(&mut p, 9);
        from_port(&mut p, CTSI_IIDR5, 0x3020);
        port16(&mut p, CTSI_IIDR5, AUDIO);
        add_one(&mut p, 0x3000);
        p.extend_from_slice(&far(top));
        powered(stacked(build(&at_the_timer(200_003, 9, Meets::Waited), &p), CODE))
    };
    for k in 0..7 {
        let all = same(&|| make(k), ROWS, &[2_001, 11_003, 40 * FRAME_STEPS + 7]);
        for n in &all {
            assert!(own(n, 0x3000) > 10);
        }
    }
}
