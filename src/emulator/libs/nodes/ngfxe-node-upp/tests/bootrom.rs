// SPDX-License-Identifier: MPL-2.0

//! Boot ROM calls on the node's CPU, from a program in PDRAM, made as the firmware makes them: `r0..r2` loaded, `bx`
//! with the Thumb bit set, `lr` back into ARM code. The ROM's unit tests are in `src/bootrom.rs`.

mod support;

use ngfxe_emu_core::StepNode as _;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::board::BoardFacts;
use ngfxe_node_upp::bootrom::{BASE, BODY_BASE, covers};
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use support::{carry, facts, halves, lay, node, node_from, ram, reset_cpu, step, words};

/// Where the programs are laid.
const ENTRY: u32 = 0x0000_1000;

/// A node with `prog` at [`ENTRY`], the CPU reset there.
fn node_with(prog: &[u32]) -> UppNode {
    let mut n = node("rh20-0901", 0x0100_0100);
    lay(&mut n, ENTRY, &words(prog));
    reset_cpu(&mut n, ENTRY);
    n
}

fn gpr(n: &UppNode, i: usize) -> u32 {
    n.cpu().gpr(i)
}

/// Calls `entry` with `r0..r2` and a stack, stepping until the `mov r7, #0x55` after the call runs.
fn call_rom(n: &mut UppNode, entry: u32, r0: u32, r1: u32, r2: u32) {
    let prog = [
        0xE59F_3010, // ldr r3, [pc, #16] -> the entry
        0xE1A0_E00F, // mov lr, pc         (lr = the mov below)
        0xE12F_FF13, // bx  r3
        0xE3A0_7055, // mov r7, #0x55      <- the return lands here
        0xEAFF_FFFE, // b   .
        0x0000_0000, // (pad)
        entry,       // literal
    ];
    lay(n, ENTRY, &words(&prog));
    reset_cpu(n, ENTRY);
    let (cpu, _) = n.cpu_and_fab();
    cpu.set_gpr(13, 0x8000);
    cpu.set_gpr(0, r0);
    cpu.set_gpr(1, r1);
    cpu.set_gpr(2, r2);
    cpu.set_gpr(7, 0);
    for _ in 0..4000 {
        if gpr(n, 7) == 0x55 {
            break;
        }
        step(n);
    }
}

/// A board that knows the ROM's time: the firmware's first instruction comes that long after the start and after a
/// software reset, with the registers a reset leaves, and a copy made in between goes on where the node was.
#[test]
fn the_firmware_starts_after_the_roms_own_time() {
    let bf = BoardFacts {
        start_ms: 2,
        ..facts("rh20-0901")
    };
    let time = bf.machine_hz * 2 / 1000;
    let mut n = node_from(&bf, &UppOptions::default(), ENTRY);
    lay(&mut n, ENTRY, &words(&[0xEAFF_FFFE])); // b .
    let runs = |n: &mut UppNode, from: u64| {
        let mut steps = from;
        while n.cpu().exec_pc() != ENTRY {
            assert!(covers(n.cpu().exec_pc()) && steps < time, "{steps} steps");
            step(n);
            steps += 1;
        }
        steps
    };
    for _ in 0..100 {
        step(&mut n);
    }
    let mut twin = node_from(&bf, &UppOptions::default(), ENTRY);
    lay(&mut twin, ENTRY, &words(&[0xEAFF_FFFE]));
    carry(&mut n, &mut twin);
    assert_eq!((runs(&mut n, 100), runs(&mut twin, 100)), (time, time));
    assert!((0..13).all(|i| gpr(&n, i) == 0));
    n.fab_mut().write(By::Cpu(ENTRY), 2, ngfxe_ip_upp::ctsi::BASE, 4);
    assert!(n.sw_reset().is_some());
    assert_eq!(runs(&mut n, 0), time);
    assert_eq!(n.fab().rom().traps(), 0, "the ROM's own code is no undeclared entry");
}

/// A state from before the board knew the ROM's time: it goes on where it was, and the next reset takes the time.
#[test]
fn a_state_from_before_the_roms_time_loads() {
    let bf = facts("rh20-0901");
    let mut old = node_from(&bf, &UppOptions::default(), ENTRY);
    lay(&mut old, ENTRY, &words(&[0xE280_0001, 0xEAFF_FFFD])); // add r0, r0, #1; b .-4
    reset_cpu(&mut old, ENTRY);
    for _ in 0..100 {
        step(&mut old);
    }
    let timed = BoardFacts { start_ms: 2, ..bf };
    let mut n = node_from(&timed, &UppOptions::default(), ENTRY);
    lay(&mut n, ENTRY, &words(&[0xE280_0001, 0xEAFF_FFFD]));
    assert!(covers(n.cpu().exec_pc()));
    carry(&mut old, &mut n);
    assert_eq!((n.cpu().exec_pc(), gpr(&n, 0)), (old.cpu().exec_pc(), gpr(&old, 0)));
    step(&mut n);
    assert_eq!(gpr(&n, 0), 51);
    n.fab_mut().write(By::Cpu(ENTRY), 2, ngfxe_ip_upp::ctsi::BASE, 4);
    assert!(n.sw_reset().is_some());
    assert_eq!(Some(n.cpu().exec_pc()), n.fab().rom().start());
}

/// A real `bx` into a declared entry comes back, counted, no trap.
#[test]
fn a_real_call_returns() {
    let mut m = node_with(&[
        0xE59F_0008, // ldr r0, [pc, #8]   -> the entry, Thumb bit set
        0xE1A0_E00F, // mov lr, pc
        0xE12F_FF10, // bx  r0
        0xE3A0_100D, // mov r1, #13        <- must be reached
        0x0084_000F, // literal
    ]);
    for _ in 0..8 {
        step(&mut m);
    }
    assert_eq!(gpr(&m, 1), 13, "control must return from the boot-ROM stub");
    let rom = m.fab().rom();
    let e = rom.entries().iter().find(|e| e.addr == 0x0084_000F).expect("the entry");
    assert!(e.calls >= 1, "and the call must be counted");
    assert_eq!(rom.traps(), 0, "a declared entry must not trap");
}

#[test]
fn nhm7_rom_call_with_an_even_link_returns_to_thumb() {
    let mut m = node("nhm7-0801", 0x0100_0100);
    lay(&mut m, ENTRY, &words(&[0xE12F_FF12])); // ARM bx r2
    lay(
        &mut m,
        ENTRY + 4,
        &halves(&[
            0x46FE, // Thumb mov lr, pc (even address of the movs below)
            0x4718, // bx r3
            0x2755, // movs r7, #0x55 (must execute in Thumb state)
            0xE7FE, // b .
        ]),
    );
    reset_cpu(&mut m, ENTRY);
    let (cpu, _) = m.cpu_and_fab();
    cpu.set_gpr(2, ENTRY + 5);
    cpu.set_gpr(3, 0x0084_000F);
    for _ in 0..8 {
        step(&mut m);
    }
    assert_eq!(gpr(&m, 7), 0x55);
    assert_eq!(m.fab().rom().traps(), 0);
}

/// Each service is Thumb code run by the core and returns the recorded values.
#[test]
fn the_services_are_code() {
    let mut m = node_with(&[0xEAFF_FFFE]);
    // k = 0: memmove, forward (dst < src)
    let src: Vec<u8> = (0..64u8).map(|i| 0xA0u8.wrapping_add(i)).collect();
    lay(&mut m, 0x2000, &src);
    lay(&mut m, 0x3000, &[0; 64]);
    call_rom(&mut m, 0x0084_0001, 0x3000, 0x2000, 40);
    assert_eq!(gpr(&m, 7), 0x55);
    assert_eq!(gpr(&m, 0), 0x3000, "returns dst");
    assert_eq!(ram(&m, 0x3000, 40), ram(&m, 0x2000, 40));
    assert_eq!(ram(&m, 0x3000 + 40, 1), [0], "and no further");
    // memmove, overlapping with dst > src: copies backwards
    let ov: Vec<u8> = (1..=16u8).collect();
    lay(&mut m, 0x4000, &ov);
    call_rom(&mut m, 0x0084_0001, 0x4004, 0x4000, 12);
    assert_eq!(ram(&m, 0x4004, 12), (1..=12u8).collect::<Vec<u8>>());
    // zero length: a no-op that still returns dst
    call_rom(&mut m, 0x0084_0001, 0x5000, 0x2000, 0);
    assert_eq!(gpr(&m, 0), 0x5000);
    assert_eq!(ram(&m, 0x5000, 1), [0]);
    // k = 14: the status word Nokia's x86 builds return, not the caller's r0
    call_rom(&mut m, 0x0084_001D, 0x0084_001D, 0x0A, 0);
    assert_eq!(gpr(&m, 7), 0x55);
    assert_eq!(gpr(&m, 0), 0x0090);
    assert_eq!(ngfxe_node_upp::bootrom::STATUS_NOKIA_HLE & 0x0100, 0, "R&D clear");
    // k = 13: leaves the buffer, returns r0
    lay(&mut m, 0x6000, &[0xEE; 16]);
    call_rom(&mut m, 0x0084_001B, 0x6000, 0x638F8, 0);
    assert_eq!(gpr(&m, 7), 0x55);
    assert_eq!(gpr(&m, 0), 0x6000);
    assert_eq!(ram(&m, 0x6000, 16), [0xEE; 16]);
    // k = 7: decodes in place as Nokia's twins do, the data unchanged
    let data: Vec<u8> = (0..0x28u8).map(|i| 0x30 + i).collect();
    lay(&mut m, 0x7000, &data);
    call_rom(&mut m, 0x0084_000F, 0x7000, 0x28, 0x7028);
    assert_eq!(gpr(&m, 0), 0x7000);
    assert_eq!(ram(&m, 0x7000, 0x28), data);
    let rom = m.fab().rom();
    assert_eq!(
        rom.traps(),
        0,
        "executing a declared service body must not count as a trap"
    );
    assert!(rom.is_declared(BASE));
    assert!(rom.is_declared(BASE + BODY_BASE + 4));
}

/// A write to the boot ROM neither lands nor aborts: under fault policy zero a read-only fault gets no answer
/// (`upp8m_bus_fault`, \[U\]).
#[test]
fn a_write_to_the_rom_does_not_land() {
    let mut n = node("rh20-0901", 0x0100_0100);
    let before = n.fab().stores().bytes(n.fab().ids().rom)[0x0E];
    let f = n.fab_mut();
    f.write(By::Cpu(0x0109_0000), 1, 0x0084_000E, 0);
    assert_eq!(f.stores().bytes(f.ids().rom)[0x0E], before, "the write must not land");
    assert!(
        f.ctx().fx.pending_abort().is_none(),
        "the part answers nothing: no abort [U]"
    );
}
