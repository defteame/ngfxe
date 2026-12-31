// SPDX-License-Identifier: MPL-2.0

//! A phone whose software stops itself, on the node's core against the real reset path: a program whose assertion fails
//! at every start, its handler ending in a reset of the chip as the firmware's does. A run halts at the assertion; an
//! app's phone ([`Switch::Restarts`]) goes on into the reset and starts again, three times, then halts there too.

mod support;

use ngfxe_emu_core::surface::{PhoneIo, Switch};
use ngfxe_emu_core::{AgentId, Node, RunExit, StepNode, Time};
use ngfxe_emu_instruments::landmarks::{Landmark, Landmarks};
use ngfxe_emu_instruments::panic::Restarts;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::config::UppOptions;
use support::{facts, lay, node_from, sections_of, words};

const ENTRY: u32 = 0x0000_1000;
const ASSERT: u32 = 0x0000_1100;
const RESET: u32 = 0x0000_1200;
/// More steps than one start of the program takes, its reset included.
const A_START: u64 = 64;

/// The program on a node whose landmarks are its assertion handler and its reset. `fails` false: it runs on instead.
fn phone(fails: bool) -> UppNode {
    let o = UppOptions {
        landmarks: Some(Landmarks {
            entries: [("assert_fail", ASSERT), ("hw_reset_generate", RESET)]
                .map(|(name, at)| Landmark {
                    name: name.into(),
                    value: Some(at),
                })
                .into(),
        }),
        ..UppOptions::default()
    };
    let mut n = node_from(&facts("rh20-0901"), &o, ENTRY);
    let start = if fails { 0xEA00_003B } else { 0xEAFF_FFFE };
    lay(
        &mut n,
        ENTRY,
        &words(&[
            0xE3A0_0000, // mov r0,#0
            0xE3A0_1000, // mov r1,#0
            0xE3A0_2E55, // mov r2,#0x550
            start,       // b ASSERT, or b .
        ]),
    );
    lay(
        &mut n,
        ASSERT,
        &words(&[
            0xE3A0_000D, // mov r0,#0x0D
            0xEA00_003D, // b RESET
        ]),
    );
    lay(
        &mut n,
        RESET,
        &words(&[
            0xE59F_4008, // ldr r4,[pc,#8]
            0xE3A0_1004, // mov r1,#4
            0xE1C4_10B0, // strh r1,[r4]
            0xEAFF_FFFE, // b .
            ngfxe_ip_upp::ctsi::BASE,
        ]),
    );
    n
}

/// Runs `n` until it halts or for `steps`, its resets performed as the machine performs them: the resets, and whether
/// it halted.
fn run(n: &mut UppNode, steps: u64) -> (u32, bool) {
    let mut resets = 0;
    for _ in 0..steps {
        if n.run_agent(AgentId(0), Time(u64::MAX)) == RunExit::Stop {
            return (resets, true);
        }
        resets += u32::from(n.sw_reset().is_some());
        n.tail_observe();
    }
    (resets, false)
}

#[test]
fn a_run_halts_at_the_assertion() {
    let mut n = phone(true);
    assert_eq!(run(&mut n, A_START), (0, true));
    assert_eq!(n.cpu().exec_pc(), ASSERT, "before its first instruction");
}

#[test]
fn an_app_s_phone_restarts_by_its_own_reset_and_halts_when_it_never_gets_going() {
    let mut n = phone(true);
    assert!(n.set_switch(Switch::Restarts(true)));
    assert_eq!(run(&mut n, A_START * 10), (Restarts::MOST, true));
    assert_eq!(n.cpu().exec_pc(), ASSERT, "before its first instruction");
}

/// The switch is no part of the state, and a phone that never stops itself is the same with it.
#[test]
fn a_phone_that_runs_is_the_same_either_way() {
    let mut left = phone(false);
    let mut right = phone(false);
    assert!(right.set_switch(Switch::Restarts(true)));
    assert_eq!(run(&mut left, 5_000), (0, false));
    assert_eq!(run(&mut right, 5_000), (0, false));
    assert_eq!(sections_of(&mut left), sections_of(&mut right));
}
