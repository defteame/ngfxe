// SPDX-License-Identifier: MPL-2.0

//! mGBA's cycle accounting as the binding runs it (`cycles`, `nextEvent`, `shifterOperand`, all in the `cpu` section),
//! worked by hand at known wait states: the prefetch `1 + S`, a data access's `N − S`, a register-specified shift's 1,
//! a multiplier's wait, a refill's `2 + N + S` at the new window, a failed condition's prefetch, the event hook around
//! each step (and its rebase), a state switch's `nextEvent = cycles`, and a prefetch abort with no hook.

mod support;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, CYCLE_REBASE_AT};
use ngfxe_cpu_arm::{Arm7tdmiBe32, StepResult, WaitStates};
use support::FlatBus;

type Cpu = Arm7tdmi<Arm7tdmiBe32, FlatBus>;

const S16: i32 = 1;
const N16: i32 = 3;
const S32: i32 = 2;
const N32: i32 = 5;
const WAITS: WaitStates = WaitStates {
    seq16: S16 as u8,
    nonseq16: N16 as u8,
    seq32: S32 as u8,
    nonseq32: N32 as u8,
};
const ENTRY: u32 = 0x1000;

fn cpu_on(words: &[u32]) -> (Cpu, FlatBus) {
    let mut bus = FlatBus::new(0x1_0000);
    bus.waits = WAITS;
    bus.lay_arm(ENTRY, words);
    let mut cpu: Cpu = Arm7tdmi::new();
    cpu.reset(&mut bus, ENTRY);
    (cpu, bus)
}

/// One step: the cycles it added, and `nextEvent` after it.
fn step(cpu: &mut Cpu, bus: &mut FlatBus, n: u64) -> (i32, i32) {
    let before = cpu.core().cycles;
    assert_eq!(cpu.step(bus, n), StepResult::Ran, "step {n}");
    (cpu.core().cycles - before, cpu.core().next_event)
}

#[test]
fn a_reset_counts_the_entry_refill() {
    let (cpu, _) = cpu_on(&[]);
    let k = cpu.core();
    assert_eq!(
        (k.cycles, k.next_event, k.shifter_operand),
        (2 + N32 + S32, 0, 0),
        "ARMReset zeroes cycles and nextEvent; the binding reset's refill at the entry counts"
    );
}

#[test]
fn each_instruction_costs_what_mgba_charges() {
    let (mut cpu, mut bus) = cpu_on(&[
        0xE3A0_0A08, // mov r0, #0x8000
        0xE3A0_2004, // mov r2, #4
        0xE1A0_1210, // mov r1, r0, lsl r2
        0xE590_3000, // ldr r3, [r0]
        0xE580_3004, // str r3, [r0, #4]
        0xE003_0291, // mul r3, r1, r2          (r2 = 4: the multiplier's top three bytes clear)
        0xE350_0000, // cmp r0, #0
        0x0A00_0000, // beq                      (not taken)
        0xEA00_0000, // b +8
        0xE1A0_0000, // (skipped)
        0xE004_0391, // mul r4, r1, r3          (r3 = 0x200000: one byte clear)
        0xE086_5393, // umull r5, r6, r3, r3    (one byte clear, and the long form's one more)
    ]);
    let expect: [(&str, i32, u32); 11] = [
        ("mov #imm: the prefetch", 1 + S32, 0x8000),
        ("mov #imm", 1 + S32, 4),
        ("mov, lsl by a register: and the shift's 1", 1 + S32 + 1, 0x8_0000),
        ("ldr: N - S more", 1 + N32, 0x8_0000),
        ("str", 1 + N32, 0x8_0000),
        ("mul: the wait of Rs, and N - S", 1 + 1 + N32, 0x8_0000),
        ("cmp #imm", 1 + S32, 0),
        ("a condition that fails: the prefetch", 1 + S32, 0),
        ("b: the refill at the target", 1 + S32 + 2 + N32 + S32, 0),
        ("mul: a wait of 3", 1 + 3 + N32, 0),
        ("umull: a wait of 3 + 1", 1 + 4 + N32, 0),
    ];
    for (n, (what, cycles, shifter_operand)) in expect.into_iter().enumerate() {
        let (d, next) = step(&mut cpu, &mut bus, n as u64);
        assert_eq!(d, cycles, "{what}");
        assert_eq!(
            next,
            cpu.core().cycles + 1,
            "{what}: the hook after the step sets nextEvent"
        );
        assert_eq!(cpu.core().shifter_operand, shifter_operand, "{what}: shifterOperand");
    }
}

#[test]
fn thumb_and_the_state_switches() {
    let (mut cpu, mut bus) = cpu_on(&[
        0xE321_F013, // msr cpsr_c, #0x13       (Supervisor, I and F clear)
        0xE3A0_7A02, // mov r7, #0x2000
        0xE387_7001, // orr r7, r7, #1
        0xE12F_FF17, // bx r7
    ]);
    bus.lay_arm(0x18, &[0xE1A0_0000]); // the IRQ vector: mov r0, r0
    bus.lay_thumb(
        0x2000,
        &[
            0x2101, // movs r1, #1
            0x2002, // movs r0, #2
            0x4088, // lsls r0, r1              (by a register: one more)
            0x4A00, // ldr r2, [pc, #0]         (N16 - S16 more)
            0x4348, // muls r0, r1              (the wait of Rd = 4: one byte clear; N16 - S16)
            0xE7FE, // b .
        ],
    );
    let mut n = 0;
    let mut go = |cpu: &mut Cpu, bus: &mut FlatBus| {
        let r = step(cpu, bus, n);
        n += 1;
        r.0
    };
    assert_eq!(go(&mut cpu, &mut bus), 1 + S32, "msr");
    assert_eq!(go(&mut cpu, &mut bus), 1 + S32, "mov");
    assert_eq!(go(&mut cpu, &mut bus), 1 + S32, "orr");
    assert_eq!(
        go(&mut cpu, &mut bus),
        1 + S32 + 2 + N16 + S16,
        "bx: ThumbWritePC's refill"
    );
    assert!(cpu.is_thumb());
    assert_eq!(go(&mut cpu, &mut bus), 1 + S16, "movs");
    assert_eq!(go(&mut cpu, &mut bus), 1 + S16, "movs");
    assert_eq!(go(&mut cpu, &mut bus), 1 + S16 + 1, "lsls by a register");
    assert_eq!(go(&mut cpu, &mut bus), 1 + N16, "ldr pc-relative");
    assert_eq!(go(&mut cpu, &mut bus), 1 + 1 + N16, "muls");
    assert_eq!(go(&mut cpu, &mut bus), 1 + S16 + 2 + N16 + S16, "b .");

    // an interrupt entry from Thumb: the switch to ARM sets nextEvent to the cycles before its refill, and no hook
    // runs until the next step
    let before = cpu.core().cycles;
    cpu.take_irq(&mut bus);
    assert!(!cpu.is_thumb());
    assert_eq!(
        (cpu.core().cycles, cpu.core().next_event),
        (before + 2 + N32 + S32, before),
        "ARMRaiseIRQ: _ARMSetMode's nextEvent, then ARMWritePC's cycles"
    );
    let (d, next) = step(&mut cpu, &mut bus, n);
    assert_eq!((d, next), (1 + S32, cpu.core().cycles + 1), "the vector's mov");
}

#[test]
fn the_event_hook_rebases_and_waits() {
    let (mut cpu, mut bus) = cpu_on(&[0xE1A0_0000; 8]); // mov r0, r0
    let mut run = |cpu: &mut Cpu, cycles: i32, next_event: i32, n: u64| {
        cpu.core_mut().cycles = cycles;
        cpu.core_mut().next_event = next_event;
        assert_eq!(cpu.step(&mut bus, n), StepResult::Ran);
        (cpu.core().cycles, cpu.core().next_event)
    };
    assert_eq!(
        run(&mut cpu, CYCLE_REBASE_AT - 1, 0, 0),
        (0, 1),
        "past 2^30 after the step: back to 0"
    );
    assert_eq!(
        run(&mut cpu, -5, -10, 1),
        (1 + S32, 2 + S32),
        "below 0 before the step: from 0"
    );
    assert_eq!(
        run(&mut cpu, 100, 1000, 2),
        (100 + 1 + S32, 1000),
        "an event ahead: no hook"
    );
    assert_eq!(
        run(&mut cpu, 100, 100 + 1 + S32, 3),
        (100 + 1 + S32, 100 + 2 + S32),
        "reached by the step: the hook after it"
    );
}

#[test]
fn a_prefetch_abort_runs_no_hook() {
    let (mut cpu, mut bus) = cpu_on(&[
        0xE3A0_7802, // mov r7, #0x20000         (past the RAM)
        0xE12F_FF17, // bx r7
    ]);
    step(&mut cpu, &mut bus, 0);
    let (d, _) = step(&mut cpu, &mut bus, 1);
    assert_eq!(
        d,
        1 + S32 + 2 + 1 + 1,
        "bx: the refill on the sentinel page, one wait of each"
    );
    let (cycles, next) = (cpu.core().cycles, cpu.core().next_event);
    assert_eq!(cpu.step(&mut bus, 2), StepResult::PrefetchAbort);
    assert_eq!(
        (cpu.core().cycles, cpu.core().next_event),
        (cycles + 2 + N32 + S32, next),
        "take_pabt: the vector's refill counts; neither hook runs"
    );
}
