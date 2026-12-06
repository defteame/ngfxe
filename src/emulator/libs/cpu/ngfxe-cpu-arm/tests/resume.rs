// SPDX-License-Identifier: MPL-2.0

//! The core set where another runner left it:
//!
//! - A translated run's landing (`Arm7tdmi::land`) leaves the core, the tripwire and the fetch window as the
//!   interpreter's steps over the same instructions do, with the pipeline refilled at the next instruction; in ARM and
//!   across a `BX` either way, at wait states that make every charge differ.
//! - A waiting loop's recorded step, set again (`Arm7tdmi::set_iteration`) after the core went on into ARM, runs on as
//!   the core that stopped there, down to the fetch mask's bit 1 the Thumb state reads (without it the next fetch
//!   reads the halfword before).

mod support;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, Landing, TripCounts};
use ngfxe_cpu_arm::{Arm7tdmiBe32, WaitStates};
use support::FlatBus;

const RAM: u32 = 0x1_0000;
const ENTRY: u32 = 0x100;
/// Where the Thumb code goes back to the ARM state.
const ARM_AGAIN: u32 = 0x200;

type Cpu = Arm7tdmi<Arm7tdmiBe32, FlatBus>;

/// ARM code that sets the flags and the shifter's carry and stores a word, then Thumb code that sets the flags, then
/// ARM again (8 steps to the Thumb code, 11 to the ARM code again).
fn program(bus: &mut FlatBus) {
    let arm = [
        0xE3A0_0001, // mov r0, #1
        0xE290_1003, // adds r1, r0, #3
        0xE1B0_2081, // movs r2, r1, lsl #1 (the shifter's carry)
        0xE3A0_3B02, // mov r3, #0x800
        0xE583_1000, // str r1, [r3] (a data access's charge)
        0xE3A0_5C02, // mov r5, #0x200 (ARM_AGAIN)
        0xE28F_6001, // add r6, pc, #1
        0xE12F_FF16, // bx r6 (into Thumb, at the next word)
    ];
    bus.lay_arm(ENTRY, &arm);
    bus.lay_thumb(
        ENTRY + 4 * arm.len() as u32,
        &[
            0x2003, // movs r0, #3
            0x1C42, // adds r2, r0, #1
            0x4728, // bx r5 (into ARM)
            0x46C0, // nop (mov r8, r8)
        ],
    );
    bus.lay_arm(
        ARM_AGAIN,
        &[
            0xE3A0_1007, // mov r1, #7
            0xE1A0_4004, // mov r4, r4
            0xE1A0_4004, // mov r4, r4
        ],
    );
}

/// A core reset at the program's entry and run `n` steps by the interpreter.
fn ran(n: u64) -> (Cpu, FlatBus) {
    let mut bus = FlatBus::new(RAM as usize);
    bus.waits = WaitStates {
        seq16: 1,
        nonseq16: 3,
        seq32: 2,
        nonseq32: 5,
    };
    program(&mut bus);
    let mut cpu: Cpu = Arm7tdmi::new();
    cpu.reset(&mut bus, ENTRY);
    for s in 0..n {
        cpu.trip_insn(&mut bus, s);
        cpu.step(&mut bus, s);
    }
    (cpu, bus)
}

/// What a translated run from `from` to `to` hands the core: what `to` holds and what it counted since `from`.
fn landing(from: &Cpu, to: &Cpu) -> Landing {
    let (a, b) = (from.core(), to.core());
    Landing {
        r: core::array::from_fn(|i| b.gprs[i]),
        nzcv: b.cpsr & 0xF000_0000,
        shifter_operand: b.shifter_operand,
        shifter_carry_out: b.shifter_carry_out,
        cycles: b.cycles.wrapping_sub(a.cycles),
        arm_insns: to.trip().n_arm - from.trip().n_arm,
        thumb_insns: to.trip().n_thumb - from.trip().n_thumb,
        pc: to.exec_pc(),
        thumb: to.is_thumb(),
    }
}

#[test]
fn a_landing_leaves_the_core_as_the_interpreter_does() {
    for (from, to) in [(1, 5), (1, 10), (0, 8), (8, 10), (9, 12)] {
        let (mut cpu, mut bus) = ran(from);
        let (want, _) = ran(to);
        let l = landing(&cpu, &want);
        cpu.land(&mut bus, &l);
        let at = format!("steps {from} to {to}");
        assert_eq!(cpu.core(), want.core(), "{at}: the core");
        assert_eq!(cpu.core().next_event, cpu.core().cycles + 1, "{at}: nextEvent");
        assert_eq!(cpu.binding(), want.binding(), "{at}: the binding and its tripwire");
        assert_eq!(cpu.active_mask(), want.active_mask(), "{at}: the fetch mask");
        assert_eq!(cpu.fetch_region(), want.fetch_region(), "{at}: the fetch window");
        assert_eq!(cpu.exec_pc(), want.exec_pc(), "{at}: the next instruction");
    }
}

/// The tripwire's counts and taint.
fn counts(cpu: &Cpu) -> TripCounts {
    let t = cpu.trip();
    TripCounts {
        n_arm: t.n_arm,
        n_thumb: t.n_thumb,
        n_thumb_mul: t.n_thumb_mul,
        n: t.n,
        c_taint: t.c_taint,
        c_taint_pc: t.c_taint_pc,
    }
}

/// Asserts the two cores alike, fetch window included.
fn same(a: &Cpu, b: &Cpu, at: &str) {
    assert_eq!(a.core(), b.core(), "{at}: the core");
    assert_eq!(a.binding(), b.binding(), "{at}: the binding and its tripwire");
    assert_eq!(a.active_mask(), b.active_mask(), "{at}: the fetch mask");
    assert_eq!(a.fetch_region(), b.fetch_region(), "{at}: the fetch window");
}

#[test]
fn a_recorded_step_set_again_runs_on_as_the_core_that_stopped_there() {
    // the record: the core after 9 steps, in the Thumb code, where `want` stops
    let (mut want, mut want_bus) = ran(9);
    assert!(want.is_thumb());
    let (mut cpu, mut bus) = ran(9);
    let (core, trip) = (cpu.core().clone(), counts(&cpu));
    // on into the ARM code again, whose state drops the fetch mask's bit 1
    for s in 9..13 {
        cpu.trip_insn(&mut bus, s);
        cpu.step(&mut bus, s);
    }
    assert!(!cpu.is_thumb() && cpu.exec_pc() > ARM_AGAIN);
    assert_eq!(cpu.active_mask() & 2, 0, "the ARM state's mask");

    // the cycles are the caller's, `nextEvent` the event hook's after them
    cpu.set_iteration(&core, core.cycles + 1000, &trip);
    assert_eq!(
        (cpu.core().cycles, cpu.core().next_event),
        (core.cycles + 1000, core.cycles + 1001)
    );

    // set again with the record's cycles: the two run on alike
    cpu.set_iteration(&core, core.cycles, &trip);
    same(&cpu, &want, "set");
    assert_eq!(cpu.active_mask() & 2, 2, "the Thumb state's mask");
    for s in 9..14 {
        for (c, b) in [(&mut cpu, &mut bus), (&mut want, &mut want_bus)] {
            c.trip_insn(b, s);
            c.step(b, s);
        }
        same(&cpu, &want, &format!("step {s}"));
    }
}
