// SPDX-License-Identifier: MPL-2.0

//! **Instructions a later core's manual has others for**, in the reserved bits (`ngfxe_isa_c55x::later`): the core stops,
//! or its bus has it go on, when it is about to run one. A block ends before it, so the interpreter's bundle asks; and
//! the translator reading over such bytes, where the program branches past them, asks nobody and stops nothing.

use super::*;
use ngfxe_cpu_c55x::{LaterForm, Stop};

/// `AMOV AR1, AR3` with one of its reserved bits set, and its row.
const FORM: [u8; 3] = [0x14, 0x91, 0xB1];
const AMOV: u16 = 30;
/// `ADD #1, AC0`.
const ADD: [u8; 2] = [0x40, 0x10];

/// [`loop_case`]'s cores and buses with `code` in its place, and a translator that makes a block at once.
fn world(code: &[u8]) -> ([Box<Lead3<SynthBus>>; 2], [SynthBus; 2], Dispatcher<Safe>) {
    let (a, b, mut ba, mut bb) = loop_case(1);
    let at = synth::CODE as usize;
    for bus in [&mut ba, &mut bb] {
        bus.ram[at..at + code.len()].copy_from_slice(code);
    }
    let o = DispatchOptions {
        hot: 1,
        min_start: 1,
        ..DispatchOptions::default()
    };
    ([a, b], [ba, bb], Dispatcher::new(Safe::new(), o))
}

/// A `NOP` behind a program: what the memory holds there may read as its last instruction's second.
const NOP: [u8; 1] = [0x20];

/// Four additions, the instruction, an addition and a branch back to the first.
fn turning() -> Vec<u8> {
    [&ADD[..], &ADD, &ADD, &ADD, &FORM, &ADD, &[0x4A, 0x71], &NOP].concat()
}

#[test]
fn a_block_ends_before_it_and_the_core_stops_there() {
    let ([mut a, mut b], [mut ba, mut bb], mut xl) = world(&turning());
    let blocks = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 5).unwrap();
    assert_eq!(blocks, 4, "{}", report_of(&xl));
    for c in [&a, &b] {
        let s = c.stopped().expect("stopped");
        assert_eq!((s.pc, s.stop, s.instret), (synth::CODE + 8, Stop::Later(AMOV), 4));
    }
}

#[test]
fn a_bus_that_goes_on_is_asked_each_turn() {
    let ([mut a, mut b], [mut ba, mut bb], mut xl) = world(&turning());
    (ba.went_on, bb.went_on) = (Some(Vec::new()), Some(Vec::new()));
    let blocks = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 700).unwrap();
    assert!(blocks > 500, "{}", report_of(&xl));
    let told: Vec<LaterForm> = bb.went_on.unwrap();
    assert_eq!(ba.went_on.as_ref(), Some(&told));
    assert_eq!(told.len(), 100, "{}", report_of(&xl));
    for (turn, f) in told.iter().enumerate() {
        assert_eq!((f.pc, f.row, f.instret), (synth::CODE + 8, AMOV, 7 * turn as u64 + 4));
    }
}

#[test]
fn reading_over_such_bytes_stops_nothing() {
    // ADD, B past two such instructions, ADD, B back to the first
    let code = [&ADD[..], &[0x4A, 0x06], &FORM, &FORM, &ADD, &[0x4A, 0x72], &NOP].concat();
    let ([mut a, mut b], [mut ba, mut bb], mut xl) = world(&code);
    let blocks = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 400).unwrap();
    assert!(blocks > 300, "{}", report_of(&xl));
    assert!(a.stopped().is_none() && b.stopped().is_none());
}
