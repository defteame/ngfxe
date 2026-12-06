// SPDX-License-Identifier: MPL-2.0

//! The `cpu` state section (version 4) through `ngfxe-emu-state`'s saver and loader: its layout (1,037 bytes; mGBA's
//! `cycles`, `nextEvent` and `shifterOperand` at their offsets), a round trip that resumes the run exactly, and the
//! refusals.

mod support;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, SECTION, STATE_VERSION};
use ngfxe_cpu_arm::{Arm7tdmiBe32, StepResult};
use ngfxe_emu_core::{ResultCode, RunOn, Time};
use ngfxe_emu_state::{load, save};
use support::FlatBus;

const ENTRY: u32 = 0x1000;

type Cpu = Arm7tdmi<Arm7tdmiBe32, FlatBus>;

/// A loop that loads, stores, multiplies and takes an SWI now and then.
fn program(bus: &mut FlatBus) {
    bus.lay_arm(0x08, &[0xE1B0_F00E]); // movs pc, lr: the SWI returns
    bus.lay_arm(
        ENTRY,
        &[
            0xE3A0_0A08, // mov r0, #0x8000
            0xE3A0_1000, // mov r1, #0
            0xE581_1000, // str r1, [r1]        (loop:)
            0xE590_2000, // ldr r2, [r0]
            0xE082_2001, // add r2, r2, r1
            0xE580_2000, // str r2, [r0]
            0xE011_3291, // muls r1, r1, r2    (C from shifterCarryOut)
            0xE281_1003, // add r1, r1, #3
            0xEF00_0042, // swi #0x42
            0xEAFF_FFF7, // b loop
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

fn le32(b: &[u8], at: usize) -> u32 {
    ngfxe_bytes::endian::le_u32(b, at).expect("a word inside the bytes")
}

#[test]
fn the_section_has_its_layout() {
    // the leaf is the instruction set; a node names the section (the UPP node's format names it `cpu`)
    assert_eq!((SECTION.name, SECTION.sub, SECTION.version), ("arm", "", 4));
    assert_eq!(SECTION.version, STATE_VERSION);
    let (mut cpu, _) = fresh();
    let s = save(SECTION.name, &mut cpu).unwrap();
    assert_eq!(s.len(), 1037, "the visit writes 1,037 bytes");
    // struct ARMCore: gprs, cpsr, spsr, then cycles and nextEvent (shifterOperand after the banks)
    assert_eq!(le32(&s, 60), ENTRY + 4, "r15 leads the entry by one width");
    assert_eq!(le32(&s, 64), 0xD3, "CPSR after reset: Supervisor, I and F");
    assert_eq!(
        (le32(&s, 72), le32(&s, 76), le32(&s, 276)),
        (2, 0, 0),
        "cycles (the entry's refill at no wait states), nextEvent and shifterOperand as a reset leaves them"
    );
    assert_eq!(le32(&s, 292), 0, "executionMode: ARM");
    assert_eq!(le32(&s, 296), 0x13, "privilegeMode: Supervisor");
    assert_eq!(s[300], 0, "no prefetch abort latched");
    assert_eq!(s[1036], 0, "pabt_injected, the last byte");
}

#[test]
fn a_loaded_core_resumes_exactly() {
    let (mut a, mut bus_a) = fresh();
    for n in 0..57 {
        a.step(&mut bus_a, n);
    }
    a.core_mut().cycles = 123_456;
    a.core_mut().next_event = -7;
    a.core_mut().shifter_operand = 0x1234;
    let s = save(SECTION.name, &mut a).unwrap();
    assert_eq!(
        (le32(&s, 72), le32(&s, 76), le32(&s, 276)),
        (123_456, -7i32 as u32, 0x1234),
        "cycles, nextEvent and shifterOperand at their offsets"
    );

    // a fresh core on its own copy of memory loads it, and saves it back byte for byte
    let mut bus_b = FlatBus::new(0x1_0000);
    bus_b.ram.copy_from_slice(&bus_a.ram);
    let mut b: Cpu = Arm7tdmi::new();
    load(SECTION.name, &mut b, &s).unwrap();
    assert_eq!(
        save(SECTION.name, &mut b).unwrap(),
        s,
        "load, then save: the same bytes"
    );
    assert_eq!(
        (b.core().cycles, b.core().next_event, b.core().shifter_operand),
        (123_456, -7, 0x1234),
        "mGBA's fields come back as loaded"
    );
    assert_eq!(b.binding().n_swi, a.binding().n_swi);
    assert_eq!(b.trip().n_arm, a.trip().n_arm);

    // the fetch window follows the loaded pc before the next instruction; both run on as one
    b.set_steps(57);
    assert_eq!(b.run(&mut bus_b, Time(57)), ngfxe_emu_core::RunExit::Limit);
    for n in 57..400 {
        let ra = a.step(&mut bus_a, n);
        let rb = b.step(&mut bus_b, n);
        assert_eq!(ra, rb);
        assert_eq!(ra, StepResult::Ran);
        assert_eq!(a.core(), b.core(), "step {n}");
    }
    assert_eq!(bus_a.ram, bus_b.ram);
    assert_eq!(save(SECTION.name, &mut a).unwrap(), save(SECTION.name, &mut b).unwrap());
}

#[test]
fn a_bad_section_is_refused_with_a_reason() {
    let (mut cpu, _) = fresh();
    let good = save(SECTION.name, &mut cpu).unwrap();

    let mut bad = good.clone();
    bad[292] = 2; // executionMode
    let mut b: Cpu = Arm7tdmi::new();
    let e = load(SECTION.name, &mut b, &bad).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrFormat);
    assert!(e.why.contains("executionMode reads 2"), "{}", e.why);

    let mut b: Cpu = Arm7tdmi::new();
    b.binding_mut().cp15_noop = true;
    let e = load(SECTION.name, &mut b, &good).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert!(e.why.contains("the CP15 no-op mode"), "{}", e.why);

    let mut b: Cpu = Arm7tdmi::new();
    let e = load(SECTION.name, &mut b, &good[..1000]).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrFormat, "a short section: {}", e.why);

    let mut long = good;
    long.push(0);
    let mut b: Cpu = Arm7tdmi::new();
    assert!(
        load(SECTION.name, &mut b, &long).is_err(),
        "a byte left over is refused"
    );
}
