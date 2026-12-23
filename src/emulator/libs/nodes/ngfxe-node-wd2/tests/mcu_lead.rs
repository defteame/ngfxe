// SPDX-License-Identifier: MPL-2.0

//! The MCU ahead of the DSP and the devices (`ngfxe_node_wd2`'s `lead`) against the machine's own steps, on programs made
//! here ([`support::two`]): each of what the MCU would have seen of a step before it ends the lead or sets the MCU back,
//! and every section's bytes are the same at each of several points.

mod support;

use support::asm::Asm;
use support::two::{self, *};

use ngfxe_node_wd2::dsp_views::{SDRAM_WINDOW, SDRAM_WINDOW_AT};
use ngfxe_node_wd2::levers::{DSP_BATCH, MCU_LEAD, MCU_LEAD_BACK, MCU_STRETCH, QUIET_PORTS};
use ngfxe_node_wd2::{LeadStats, Wd2Node};

const POINTS: [u64; 4] = [2_001, 33_331, 80_003, 200_009];

/// A halfword of the SDRAM the MCU writes and the DSP reads, as the DSP's word and the MCU's address; another the DSP
/// writes and the MCU reads, in another page.
const TO_DSP: (u32, u32) = sdram(0x1010);
const TO_MCU: (u32, u32) = sdram(0x3010);

const fn sdram(at: u32) -> (u32, u32) {
    ((SDRAM_WINDOW + at) / 2, 0x0A00_0000 + SDRAM_WINDOW_AT + at)
}

/// The node of `make` step by step, against the MCU in leads, set back in every one, and that with the node's other
/// switches, the same at each of `points`; the first two's counts and the second node. Then with the DSP's code in
/// blocks, the MCU set back in every lead and not.
fn same(make: &dyn Fn() -> Wd2Node, points: &[u64]) -> ([LeadStats; 2], Wd2Node) {
    let all = [MCU_LEAD_BACK, MCU_LEAD, MCU_STRETCH, DSP_BATCH, QUIET_PORTS];
    let [a, b, c] = two::same(make, [&[MCU_LEAD], &all[..2], &all], points);
    let [s @ .., x] = [a.lead_stats(), b.lead_stats(), c.lead_stats()];
    assert!(s[0].leads > 100 && s[1].back[6] > 100 && x.back[6] > 100, "{s:?} {x:?}");
    let blocks = [MCU_LEAD_BACK, MCU_LEAD, DSP_BATCH, QUIET_PORTS, BLOCKS];
    for n in two::same(&|| stacked(make(), CODE), [&blocks[1..], &blocks], points) {
        // most instructions of a DSP that waits for its frames are `NOP`s the core passes as time
        let (instrs, all, made) = ran(&n);
        assert!(
            made > 1 && instrs > all / 200,
            "{instrs} of {all} instructions in {made} blocks"
        );
    }
    (s, b)
}

/// The MCU at the memory it shares with the DSP, its ports' and the interrupts' blocks beside: every access finds what
/// the steps before it leave there.
#[test]
fn an_access_of_the_shared_memory_waits_for_the_steps_before_it() {
    let p = dsp();
    for turns in [3, 41, 170] {
        let ([on, _], n) = same(&|| build(&mcu(turns), &p), &POINTS);
        assert!(on.accesses > 100 && on.steps > 20_000, "{turns}: {on:?}");
        assert!(own(&n, 0x3000) > 50 && own(&n, 0x3008) != 0, "{turns}");
    }
}

/// The two at the SDRAM, which the MCU reaches with no access of the full path: a word the MCU wrote waits for the MCU
/// before the DSP reads it, and so does every write of the DSP's. A port's access in the bundle before is made once.
#[test]
fn the_dsp_s_accesses_of_the_sdram_wait_for_the_mcu() {
    let mut m = Asm::default();
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(4, TO_DSP.1)
        .lit(11, TO_MCU.1)
        .label("turn")
        .op(0xE3A0_3000 | 23) // MOV r3, #23
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round")
        .op(0xE1DB_A0B0) // LDRH r10, [r11]
        .op(0xE088_800A) // ADD r8, r8, r10
        .op(0xE582_8008) // STR r8, [r2, #8]
        .op(0xE285_5001) // ADD r5, r5, #1
        .op(0xE1C4_50B0) // STRH r5, [r4]
        .b(0xEA, "turn");
    let code = m.done();
    let program = |reads: bool, writes: bool, port: bool| {
        let mut p = Vec::new();
        work(&mut p, 11);
        add_one(&mut p, 0x3000);
        if port {
            port16(&mut p, CTSI_DSPIMCR5, 1);
        }
        if reads {
            copy(&mut p, TO_DSP.0, 0x3008);
        }
        work(&mut p, 17);
        if writes {
            add_one(&mut p, TO_MCU.0);
        }
        add_one(&mut p, 0x3001);
        p.extend_from_slice(&far(CODE));
        p
    };
    for (reads, writes, port) in [
        (true, false, false),
        (true, false, true),
        (false, true, false),
        (true, true, true),
    ] {
        let p = program(reads, writes, port);
        let ([on, _], n) = same(&|| build(&code, &p), &POINTS);
        let [.., read, write, _] = on.back;
        assert!((read > 100) == reads && (write > 100) == writes, "{on:?}");
        assert!(own(&n, 0x3000) > 50 && (own(&n, 0x3008) != 0) == reads);
    }
}

/// A device's interrupt while the MCU is ahead: it finds the MCU at the instruction the steps have it at, taken, polled or
/// waited for.
#[test]
fn an_interrupt_finds_the_mcu_where_the_steps_have_it() {
    let p = dsp();
    for how in [Meets::Taken, Meets::Polled, Meets::Waited] {
        for (period, turns) in [(4_001, 30), (1_607, 5)] {
            let ([on, _], n) = same(&|| build(&at_the_timer(period, turns, how), &p), &POINTS);
            // a core that waits leads nothing: its interrupt finds it by turns
            assert!(on.back[0] > 20 || how == Meets::Waited, "{how:?} {period}: {on:?}");
            let zeros = n.fab().d.timers.t[1].zeros;
            let met = n.fab().word(0x0A00_1020).unwrap();
            assert!(
                u64::from(met) + 2 >= zeros && met > 20,
                "{how:?} {period}: {met} of {zeros}"
            );
        }
    }
}

/// The DSP's mail while the MCU is ahead: its interrupt finds the MCU at the instruction the steps have it at, taken,
/// polled or waited for, and a look at the ring's head finds what the steps before it posted.
#[test]
fn the_dsp_s_mail_finds_the_mcu_where_the_steps_have_it() {
    for how in [Some(Meets::Taken), Some(Meets::Polled), Some(Meets::Waited), None] {
        for (n, turns) in [(30, 12), (7, 60)] {
            let ([on, _], n) = same(&|| build(&at_the_mail(turns, how), &posts(n)), &POINTS);
            assert!(on.back[0] > 10 || how != Some(Meets::Taken), "{how:?} {turns}: {on:?}");
            assert!(on.accesses > 10 || how.is_some(), "{turns}: {on:?}");
            let posted = n.fab().d.lle.as_deref().unwrap().irq.n_d2m;
            let met = n.fab().word(0x0A00_1020).unwrap();
            assert!(met > 20 && posted > 20, "{how:?} {turns}: {met} of {posted}");
        }
    }
}

/// Beside a DSP that idles no lead starts, and the timer's interrupt finds the MCU as the steps do.
#[test]
fn beside_an_idle_dsp_no_lead_starts() {
    let p = idles();
    for how in [Meets::Never, Meets::Taken, Meets::Polled, Meets::Waited] {
        for (period, turns) in [(401, 30), (4_001, 5)] {
            let make = || build(&at_the_timer(period, turns, how), &p);
            let [a, b] = two::same(&make, [&[MCU_LEAD], &[MCU_LEAD_BACK, MCU_LEAD]], &POINTS);
            for n in [&a, &b] {
                let s = n.lead_stats();
                assert!(
                    s.leads > 0 && s.steps < 2_000,
                    "until the DSP idles: {how:?} {period}: {s:?}"
                );
                assert!(n.fab().d.timers.t[1].zeros > 20, "{how:?} {period}");
            }
        }
    }
}

/// A bundle that reads a port, then writes one, and one that writes the DSP's own word, then one the MCU can read: where
/// the DSP stops between the two, the first access is not made again.
#[test]
fn a_bundle_stopped_after_an_access_makes_it_once() {
    let mut p = Vec::new();
    put(&mut p, 0x12, 0x3010); // AR2
    put(&mut p, 0x13, 0x6700); // AR3
    let top = CODE + p.len() as u32;
    for _ in 0..12 {
        ins(
            &mut p,
            "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', PORT16), (b'K', 1)],
            Some(CTSI_DSPIMCR5),
        );
        add_one(&mut p, 0x3000);
        ins(&mut p, "1010DDDD MMMMMMMM", &[(b'M', ABS23)], Some(0x3000)); // MOV *(#0x3000), AC0
        let to = [
            (b'm', ngfxe_isa_c55x::operand::dual_indirect(2, 0)),
            (b'n', ngfxe_isa_c55x::operand::dual_indirect(3, 0)),
        ];
        ins(&mut p, "10000000 mmmmmmnn nnnn10ss", &to, None); // MOV AC0, *AR2, *AR3
    }
    p.extend_from_slice(&far(top));
    let ([_, back], n) = same(&|| build(&mcu(41), &p), &POINTS);
    assert!(back.replayed > 100, "{back:?}");
    assert!(own(&n, 0x3010) > 100);
}

/// The DSP's interrupts, their stacks in its own memory or the API RAM: an entry the DSP stops in is made again whole.
#[test]
fn an_interrupt_s_entry_the_dsp_stops_in_is_made_once() {
    for (sp, ssp) in [(0x1000, 0x1100), (0x6780, 0x1100)] {
        let ([_, back], n) = same(&|| interrupted(sp, ssp), &[2_001, 80_003, 200_009]);
        assert!(back.entries > 5, "{back:?}");
        assert!(own(&n, FRAMES) > 40 && own(&n, 0x3000) > 50);
    }
}

/// The DSP in its `IDLE` between the codec interface's frames, woken by each.
#[test]
fn a_dsp_that_idles_and_wakes_does_so_in_the_steps() {
    let ([on, _], n) = same(&|| codec(400), &[2_001, 40 * FRAME_STEPS + 7, 90 * FRAME_STEPS + 7]);
    assert!(own(&n, FRAMES) > 40, "{on:?}");
}
