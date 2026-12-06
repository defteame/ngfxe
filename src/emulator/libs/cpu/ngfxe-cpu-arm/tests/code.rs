// SPDX-License-Identifier: MPL-2.0

//! The code pages (`ngfxe_cpu_arm::mgba::code`), the ARM translator's first layer.

mod support;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, SECTION};
use ngfxe_cpu_arm::{Arm7tdmiBe32, StepResult};
use ngfxe_emu_core::{AddrRange, Processor, ResetKind};
use ngfxe_emu_state::{load, save};
use support::FlatBus;

type Cpu = Arm7tdmi<Arm7tdmiBe32, FlatBus>;

const ENTRY: u32 = 0x1000;

fn r(start: u64, end: u64) -> AddrRange {
    AddrRange { start, end }
}

/// Every store form into page 0x2000 (marked) and one into page 0x3000 (not).
fn program(bus: &mut FlatBus) {
    bus.lay_arm(
        ENTRY,
        &[
            0xE3A0_0A02, // mov r0, #0x2000
            0xE3A0_1A03, // mov r1, #0x3000
            0xE3A0_2055, // mov r2, #0x55
            0xE580_2010, // str r2, [r0, #0x10]
            0xE1C0_22B2, // strh r2, [r0, #0x22]
            0xE5C0_2031, // strb r2, [r0, #0x31]
            0xE581_2000, // str r2, [r1]         (no mark)
            0xE280_3040, // add r3, r0, #0x40
            0xE883_0007, // stmia r3, {r0-r2}
            0xE280_4050, // add r4, r0, #0x50
            0xE104_5092, // swp r5, r2, [r4]
            0xE580_2013, // str r2, [r0, #0x13]  (misaligned: the bus's word at 0x2010)
            0xEAFF_FFFE, // b .
        ],
    );
}

fn fresh() -> (Cpu, FlatBus) {
    let mut bus = FlatBus::new(0x1_0000);
    program(&mut bus);
    let mut cpu: Cpu = Arm7tdmi::new();
    cpu.reset(&mut bus, ENTRY);
    (cpu, bus)
}

fn run(cpu: &mut Cpu, bus: &mut FlatBus, steps: u64) {
    for s in 0..steps {
        cpu.trip_insn(bus, s);
        assert_eq!(cpu.step(bus, s), StepResult::Ran, "step {s}");
        cpu.set_steps(s + 1);
    }
}

fn taken(cpu: &mut Cpu) -> (bool, Vec<(u64, u64)>) {
    let mut v = Vec::new();
    let whole = cpu.take_code_writes(|r| v.push((r.start, r.end)));
    (whole, v)
}

/// The MCU's stores into a marked page are kept in order as the bus's aligned ranges, a block transfer as one range;
/// a store into an unmarked page is not.
#[test]
fn the_stores_into_a_marked_page_are_kept() {
    let (mut cpu, mut bus) = fresh();
    cpu.set_code_pages(true);
    assert!(taken(&mut cpu).0, "the switch drops whole");
    cpu.mark_code(r(0x2000, 0x2001));
    assert!(cpu.code_page(0x2FFF) && !cpu.code_page(0x3000) && !cpu.code_page(0x1FFF));
    run(&mut cpu, &mut bus, 12);
    assert_eq!(
        taken(&mut cpu),
        (
            false,
            vec![
                (0x2010, 0x2014),
                (0x2022, 0x2024),
                (0x2031, 0x2032),
                (0x2040, 0x204C),
                (0x2050, 0x2054),
                (0x2010, 0x2014),
            ]
        )
    );
    assert_eq!(cpu.code_stats().stores, 8);
    assert_eq!(taken(&mut cpu), (false, vec![]), "a take empties them");
}

/// Off, nothing is kept and nothing marked.
#[test]
fn off_the_pages_keep_nothing() {
    let (mut cpu, mut bus) = fresh();
    cpu.mark_code(r(0x2000, 0x3000));
    assert!(!cpu.code_page(0x2000));
    run(&mut cpu, &mut bus, 12);
    assert_eq!(taken(&mut cpu), (false, vec![]));
    assert_eq!(cpu.code_stats().stores, 0);
}

/// Others' writes that reach a marked page are kept as given (clipped to the space), merged with the last where they
/// meet; the rest are not.
#[test]
fn others_writes_are_kept_through_invalidate_code() {
    let (mut cpu, _bus) = fresh();
    cpu.set_code_pages(true);
    let _ = taken(&mut cpu);
    cpu.mark_code(r(0x2000, 0x2001));
    cpu.invalidate_code(r(0x3000, 0x4000));
    cpu.invalidate_code(r(0x1000, 0x2001));
    cpu.invalidate_code(r(0x2FFF, 0x5000));
    cpu.invalidate_code(r(0, 1 << 40));
    // the last two meet: one range
    assert_eq!(taken(&mut cpu), (false, vec![(0x1000, 0x2001), (0, 1 << 32)]));
    assert_eq!(cpu.code_stats().writes, 3);
}

/// The counter moves only for a newly marked page; after a whole drop the page counts again.
#[test]
fn the_counter_moves_on_new_marks() {
    let (mut cpu, _bus) = fresh();
    cpu.set_code_pages(true);
    let m0 = cpu.code_marks();
    cpu.mark_code(r(0x2000, 0x4000));
    assert_eq!(cpu.code_marks(), m0 + 2);
    cpu.mark_code(r(0x2800, 0x2900));
    assert_eq!(cpu.code_marks(), m0 + 2);
    cpu.drop_code();
    assert!(taken(&mut cpu).0);
    assert!(!cpu.code_page(0x2000));
    cpu.mark_code(r(0x2000, 0x2001));
    assert_eq!(cpu.code_marks(), m0 + 3);
}

/// A reset (either path) and a load drop the pages whole.
#[test]
fn a_reset_and_a_load_drop_whole() {
    let (mut cpu, mut bus) = fresh();
    cpu.set_code_pages(true);
    let _ = taken(&mut cpu);
    cpu.mark_code(r(0x2000, 0x2001));
    Processor::reset(&mut cpu, ResetKind::Software);
    assert_eq!(taken(&mut cpu), (true, vec![]));
    assert!(!cpu.code_page(0x2000));
    cpu.mark_code(r(0x2000, 0x2001));
    cpu.reset(&mut bus, ENTRY);
    assert_eq!(taken(&mut cpu), (true, vec![]));
    cpu.mark_code(r(0x2000, 0x2001));
    run(&mut cpu, &mut bus, 4);
    let s = save(SECTION.name, &mut cpu).unwrap();
    load(SECTION.name, &mut cpu, &s).unwrap();
    assert_eq!(
        taken(&mut cpu),
        (true, vec![]),
        "the load's whole drop over the store before it"
    );
    assert!(!cpu.code_page(0x2000));
}

/// The pages only watch: a run with every page marked ends as with them off.
#[test]
fn a_run_is_the_same_with_the_pages_on() {
    let (mut a, mut ba) = fresh();
    let (mut b, mut bb) = fresh();
    b.set_code_pages(true);
    b.mark_code(r(0, 1 << 32));
    for s in 0..40 {
        a.trip_insn(&mut ba, s);
        let ra = a.step(&mut ba, s);
        b.trip_insn(&mut bb, s);
        let rb = b.step(&mut bb, s);
        assert_eq!(ra, rb, "step {s}");
        assert_eq!(a.core(), b.core(), "step {s}");
        assert_eq!(a.binding(), b.binding(), "step {s}");
    }
    assert!(ba.ram == bb.ram);
    assert!(b.code_stats().stores >= 8);
}
