// SPDX-License-Identifier: MPL-2.0

//! The MCU lead's two-part marks (`Arm7tdmi::lead_mark`, `Arm7tdmi::lead_set`): a stretch of instructions is marked
//! after each one, then the core is set back to every mark, and must be exactly where the interpreter left it there.

mod support;

use ngfxe_cpu_arm::Arm7tdmiBe32;
use ngfxe_cpu_arm::mgba::{Arm7tdmi, Binding, LeadMark, MgbaCore};
use support::FlatBus;

const RAM: u32 = 0x1_0000;
const ENTRY: u32 = 0x100;

type Cpu = Arm7tdmi<Arm7tdmiBe32, FlatBus>;

/// What a set-back restores: the core, and the tripwire's counts and taint.
fn seen(cpu: &Cpu) -> (MgbaCore, [u64; ngfxe_cpu_arm::mgba::TRIP_N], u64, u64, u64, bool, u32) {
    let t = cpu.trip();
    (
        cpu.core().clone(),
        t.n,
        t.n_arm,
        t.n_thumb,
        t.n_thumb_mul,
        t.c_taint,
        t.c_taint_pc,
    )
}

/// A stretch through every change a mark copies only when it happens: into IRQ mode and back (a bank switch each), a
/// user-bank `STM^` (two switches in one instruction), `MULS` (a tripwire form), a misaligned load (the tripwire's bus
/// form), then a Thumb `MUL` (the carry taint).
fn program(bus: &mut FlatBus) -> usize {
    let arm = [
        0xE3A0_0001, // mov r0, #1
        0xE3A0_D902, // mov sp, #0x8000
        0xE321_F0D2, // msr cpsr_c, #0xD2 (IRQ, I and F set)
        0xE3A0_D901, // mov sp, #0x4000 (IRQ's own)
        0xE3A0_E005, // mov lr, #5 (IRQ's own)
        0xE321_F0D3, // msr cpsr_c, #0xD3 (back to Supervisor)
        0xE011_0090, // muls r1, r0, r0
        0xE280_2003, // add r2, r0, #3
        0xE94D_0003, // stmdb sp, {r0, r1}^ (the user bank)
        0xE51D_3008, // ldr r3, [sp, #-8]
        0xE3A0_4C01, // mov r4, #0x100
        0xE594_5002, // ldr r5, [r4, #2] (misaligned)
        0xE28F_6001, // add r6, pc, #1
        0xE12F_FF16, // bx r6 (into Thumb, at the next word)
    ];
    bus.lay_arm(ENTRY, &arm);
    let thumb = [
        0x2003u16, // mov r0, #3
        0x1C42,    // add r2, r0, #1
        0x4341,    // mul r1, r0 (the carry taint: no later instruction writes C)
        0x46C0,    // nop (mov r8, r8)
        0x46C0,
    ];
    bus.lay_thumb(ENTRY + 4 * arm.len() as u32, &thumb);
    arm.len() + thumb.len() - 2
}

#[test]
fn every_mark_sets_the_core_back_exactly() {
    let mut bus = FlatBus::new(RAM as usize);
    let k = program(&mut bus);
    let mut cpu: Cpu = Arm7tdmi::new();
    cpu.reset(&mut bus, ENTRY);
    let start: Binding = cpu.binding().clone();
    let mut marks = vec![LeadMark::default(); k + 1];
    let mut states = Vec::new();
    cpu.lead_mark(&mut marks, 0);
    states.push(seen(&cpu));
    for j in 0..k {
        let n = j as u64;
        cpu.trip_insn(&mut bus, n);
        cpu.step(&mut bus, n);
        cpu.lead_mark(&mut marks, j + 1);
        states.push(seen(&cpu));
    }
    let end = seen(&cpu);
    assert_ne!(states[0].0.banked_registers, end.0.banked_registers, "a bank switch");
    assert_ne!(states[0].1, end.1, "a tripwire form");
    assert!(end.0.thumb && end.5, "Thumb, and the carry taint");
    // set back to each mark, latest first, then in order
    for i in (0..=k).rev().chain(0..=k) {
        cpu.lead_set(&start, &marks, i, i as u64);
        assert_eq!(seen(&cpu), states[i], "mark {i}");
    }
}
