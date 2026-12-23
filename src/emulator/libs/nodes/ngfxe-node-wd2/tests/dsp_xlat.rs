// SPDX-License-Identifier: MPL-2.0

//! The DSP's translated code (`ngfxe_node_wd2::dsp_xlat`) in the runs of the switch `dsp-batch`, against the machine's own
//! steps, on programs made here ([`support::two`]): every section the same at each point, and blocks really made and run.
//! The executor is the safe one, a block made at an address's first meeting.

mod support;

use support::two::*;

use ngfxe_emu_core::inspect::{Inspect, Inspection, names};
use ngfxe_emu_core::{Node, PhoneIo};
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::dsp_views::{LARGE_RAM, RESET_IN_RAM};
use ngfxe_node_wd2::levers::{ALL, DSP_XLAT};
use ngfxe_xlat::exec::Safe;

/// How many instructions of the DSP's ran in blocks, of how many, and how many blocks were made.
fn ran(n: &Wd2Node) -> (u64, u64, u64) {
    let r = n.dsp_xlat_report().expect("a translator");
    let count = |end: &str| {
        r.split(end)
            .next()
            .and_then(|t| t.rsplit(' ').next())
            .and_then(|t| t.parse().ok())
            .unwrap_or_else(|| panic!("{r}"))
    };
    (
        count(" instruction(s) run translated"),
        n.dsp().lead3().unwrap().agent.core().instret(),
        count(" block(s) made"),
    )
}

/// The node with the DSP's two stacks laid and its instruction cache on before it enters `at`: no block is entered while a
/// stack pointer was never written, and none is made of code in memory that waits but through the cache.
fn stacked(mut n: Wd2Node, at: u32) -> Wd2Node {
    const FIRST: usize = 0x1_0000;
    let mut p = Vec::new();
    put(&mut p, 0x18, 0x1000); // SP
    put(&mut p, 0x4C, 0x1100); // SSP
    ins(&mut p, "0100011E kkkk0111", &[(b'k', 14)], None); // BSET CAEN
    ins(&mut p, "0100011E kkkk0111", &[(b'k', 13)], None); // BSET CACLR
    p.extend_from_slice(&far(at));
    let f = n.fab_mut();
    let ram = f.mem.stores.bytes_mut(f.dsp_ram);
    ram[FIRST..][..p.len()].copy_from_slice(&p);
    ram[RESET_IN_RAM as usize..][..4].copy_from_slice(&far(LARGE_RAM + FIRST as u32));
    n
}

/// The node of `make` step by step, against the batch interpreted and in blocks, every section the same at each of
/// `points`; the last, at least one in `share` of whose DSP's instructions ran in blocks.
fn same_in_blocks(make: &dyn Fn() -> Wd2Node, share: u64, points: &[u64]) -> Wd2Node {
    let mut slow = make();
    let [mut plain, mut fast] = [make(), make()];
    for n in [&mut plain, &mut fast] {
        for name in ALL.iter().filter(|s| **s != DSP_XLAT) {
            assert!(n.set_speed(name, true), "{name}");
        }
    }
    assert!(fast.use_dsp_executor(Safe::new(), 1));
    for &p in points {
        run(&mut slow, p);
        let want = state(&mut slow);
        for (who, n) in [("interpreted", &mut plain), ("in blocks", &mut fast)] {
            run(n, p);
            for (w, g) in want.iter().zip(state(n)) {
                assert!(*w == g, "section {} differs at step {p}, {who}", w.0);
            }
        }
    }
    let (blocks, all, made) = ran(&fast);
    assert!(
        made > 1 && blocks > all / share,
        "{blocks} of {all} instructions in {made} blocks\n{}",
        fast.dsp_xlat_report().unwrap()
    );
    fast
}

/// The DSP at its memory, the words it shares with the MCU and a port, while the MCU waits for a timer.
#[test]
fn a_dsp_at_work_runs_in_blocks_as_in_the_steps() {
    let p = dsp();
    for (period, turns) in [(4_001, 30), (1_607, 5), (90_001, 200)] {
        let n = same_in_blocks(
            &|| stacked(build(&at_the_timer(period, turns, Meets::Waited), &p), CODE),
            2,
            &[2_001, 33_331, 80_003, 200_009],
        );
        assert!(own(&n, 0x3000) > 50, "{period}");
    }
}

/// The DSP's posts: the API RAM, whose words no block touches, and the head whose move wakes the MCU in its step.
#[test]
fn the_dsp_s_mail_is_the_interpreter_s_in_its_step() {
    let n = same_in_blocks(
        &|| stacked(build(&at_the_mail(5, Some(Meets::Waited)), &posts(60)), CODE),
        2,
        &[2_001, 33_331, 200_009, 600_011],
    );
    assert!(n.fab().word(0x0A00_1020).unwrap() > 5);
}

/// The DSP woken from its `IDLE` by the codec interface's frames, most of whose instructions there are the `NOP`s the core
/// passes as time, and interrupted by them at its work.
#[test]
fn the_codec_interface_s_frames_reach_the_blocks_at_their_steps() {
    let waits = at_the_timer(200_003, 9, Meets::Waited);
    let n = same_in_blocks(
        &|| codec_beside(&waits, 400),
        200,
        &[2_001, 40 * FRAME_STEPS + 7, 90 * FRAME_STEPS + 7],
    );
    assert!(own(&n, FRAMES) > 40);
    let n = same_in_blocks(
        &|| interrupted_beside(&waits, 0x1000, 0x1100),
        2,
        &[2_001, 40 * FRAME_STEPS + 7, 90 * FRAME_STEPS + 7],
    );
    assert!(own(&n, FRAMES) > 40 && own(&n, 0x3000) > 50);
}

/// The MCU writes the DSP's code while the DSP runs it: the blocks over it are dropped, as the core's decoded bundles are.
#[test]
fn the_mcu_s_write_to_the_dsp_s_code_drops_its_blocks() {
    let points: Vec<u64> = (1..12).map(|k| k * 20_011).collect();
    let n = same_in_blocks(&|| stacked(rewritten(30_011), LOOP), 2, &points);
    let (turns, sum) = (own(&n, TURNS), own(&n, SUM));
    assert!(turns > 500 && sum > 5 * turns, "{sum} in {turns} turns");
    let r = n.dsp_xlat_report().unwrap();
    assert!(!r.contains(" 0 dropped"), "{r}");
}

/// The MCU programs the die the DSP's code lies in: until the program ends the die answers its status, and a fill of the
/// instruction cache there is counted. The blocks' fills find the die as the steps' do.
#[test]
fn a_block_in_the_flash_window_finds_the_die_as_it_is() {
    let make = || stacked(beside_a_program(30_011), FLASH_LOOP);
    let points: Vec<u64> = (1..12).map(|k| k * 20_011).collect();
    let n = same_in_blocks(&make, 2, &points);
    let mut slow = make();
    run(&mut slow, points[10]);
    let busy = |n: &Wd2Node| n.fab().dsp.as_deref().unwrap().n_flash_fetch_busy;
    assert!(own(&n, TURNS) > 500 && busy(&n) > 0);
    assert_eq!(busy(&n), busy(&slow));
}

/// The switch: off as built, one of the apps', a translator while it is on, its report at the DSP's place then alone.
#[test]
fn the_switch_sets_a_translator_and_takes_it_away() {
    let mut n = build(&at_the_timer(4_001, 5, Meets::Waited), &dsp());
    let listed = |n: &Wd2Node| {
        let mut v = Vec::new();
        n.inspectors(&mut v);
        v.iter().any(|i| i.at == "wd2.dsp" && i.name == names::XLAT_REPORT)
    };
    assert!(n.app_speed_switches().contains(&DSP_XLAT));
    assert!(!listed(&n) && n.inspect("wd2.dsp", names::XLAT_REPORT).is_none());
    assert!(!n.set_speed("dsp-xlat.other", true));
    assert!(n.set_speed("dsp-xlat.hot-1", true) && !listed(&n));
    assert!(n.set_speed(DSP_XLAT, true) && listed(&n));
    assert!(matches!(
        n.inspect("wd2.dsp", names::XLAT_REPORT),
        Some(Inspection::Text(t)) if t.contains("block(s) made")
    ));
    assert!(n.set_speed(DSP_XLAT, false) && !listed(&n));
    assert_eq!(n.kind(), "wd2");
}
