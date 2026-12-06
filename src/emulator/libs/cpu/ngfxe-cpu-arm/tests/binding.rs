// SPDX-License-Identifier: MPL-2.0

//! The binding around the core: the BE-32 fetch, reset in Supervisor with I = F = 1, block transfers word by word
//! through the bus, CP15 faulting (no coprocessor registered), BKPT as an undefined instruction, the fetch sentinel,
//! and the aborts (the base-updated data abort model, the prefetch abort in place of the instruction).

mod support;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, BRANCH_SELF, CYCLE_REBASE_AT};
use ngfxe_cpu_arm::{Arm7tdmiBe32, Arm7tdmiLe, LR, PC, StepResult, mode, psr};
use support::FlatBus;

const ENTRY: u32 = 0x1000;
const UNMAPPED: u32 = 0x0010_0000;
const SRC: &str = "test: nothing decodes it";

type Cpu = Arm7tdmi<Arm7tdmiBe32, FlatBus>;

fn build() -> (Cpu, FlatBus) {
    (Arm7tdmi::new(), FlatBus::new(0x1_0000))
}

/// The abort tests' chipset: everything outside the 64 KiB of RAM is refused.
fn build_aborting() -> (Cpu, FlatBus) {
    let (cpu, mut bus) = build();
    bus.refuse_undecoded = true;
    bus.source = SRC;
    (cpu, bus)
}

/// Lays `prog` at `ENTRY`, resets and takes `n` steps numbered from 0; returns the last result.
fn run_steps(cpu: &mut Cpu, bus: &mut FlatBus, prog: &[u32], n: u64) -> StepResult {
    bus.lay_arm(ENTRY, prog);
    cpu.reset(bus, ENTRY);
    let mut r = StepResult::Ran;
    for s in 0..n {
        r = cpu.step(bus, s);
    }
    r
}

/// The entry both aborts share, taken from System mode with I = F = 0.
fn check_abort_entry(cpu: &Cpu, vector: u32, lr: u32, was_thumb: bool) {
    assert_eq!(cpu.cpsr() & psr::MODE, mode::ABORT);
    assert!(!cpu.is_thumb());
    assert_ne!(cpu.cpsr() & psr::I, 0, "I set");
    assert_eq!(cpu.cpsr() & psr::F, 0, "F kept");
    assert_eq!(cpu.gpr(LR), lr);
    assert_eq!(cpu.spsr() & 0x1F, 0x1F, "the SPSR holds System's CPSR");
    assert_eq!(cpu.spsr() & psr::T != 0, was_thumb);
    assert_eq!(cpu.exec_pc(), vector);
}

#[test]
fn reset_state() {
    let (mut cpu, mut bus) = build();
    run_steps(&mut cpu, &mut bus, &[0xE1A0_0000], 0);
    assert_eq!(
        cpu.cpsr() & psr::MODE,
        mode::SUPERVISOR,
        "reset must enter Supervisor, not System"
    );
    assert_ne!(cpu.cpsr() & psr::I, 0, "reset must mask IRQ");
    assert_ne!(cpu.cpsr() & psr::F, 0, "reset must mask FIQ");
    assert!(!cpu.is_thumb());
}

#[test]
fn big_endian_fetch() {
    let (mut cpu, mut bus) = build();
    run_steps(&mut cpu, &mut bus, &[0xE3A0_002A, 0xE3A0_10FF, 0xE080_2001], 3);
    assert_eq!((cpu.gpr(0), cpu.gpr(1)), (0x2A, 0xFF));
    assert_eq!(cpu.gpr(2), 0x129, "ARM decode+execute over a BIG-ENDIAN fetch");
}

#[test]
fn loads_and_stores() {
    let (mut cpu, mut bus) = build();
    // mov r0,#0x1100; orr r0,#0x22; mov r1,#0x2000; str r0,[r1]; ldr r2,[r1]; ldrb r3,[r1]; ldrh r4,[r1]
    let prog = [
        0xE3A0_0C11,
        0xE380_0022,
        0xE3A0_1A02,
        0xE581_0000,
        0xE591_2000,
        0xE5D1_3000,
        0xE1D1_40B0,
    ];
    run_steps(&mut cpu, &mut bus, &prog, 7);
    assert_eq!(cpu.gpr(2), 0x1122);
    assert_eq!(&bus.ram[0x2000..0x2004], &[0x00, 0x00, 0x11, 0x22]);
    assert_eq!((cpu.gpr(3), cpu.gpr(4)), (0, 0));
}

#[test]
fn stm_ldm_through_the_bus() {
    let (mut cpu, mut bus) = build();
    // mov r0..r2,#1..3; mov r3,#0x3000; stm r3,{r0-r2}; mov r4,#0; ldm r3,{r4-r6}
    let prog = [
        0xE3A0_0001,
        0xE3A0_1002,
        0xE3A0_2003,
        0xE3A0_3A03,
        0xE883_0007,
        0xE3A0_4000,
        0xE893_0070,
    ];
    run_steps(&mut cpu, &mut bus, &prog, 7);
    assert_eq!((bus.ram[0x3003], bus.ram[0x3007], bus.ram[0x300B]), (1, 2, 3));
    assert_eq!((cpu.gpr(4), cpu.gpr(5), cpu.gpr(6)), (1, 2, 3));
    assert_eq!(bus.n_writes, 3, "every word of an STM reaches the bus");
}

#[test]
fn thumb() {
    let (mut cpu, mut bus) = build();
    bus.lay_arm(ENTRY, &[0xE28F_0001, 0xE12F_FF10]);
    bus.lay_thumb(ENTRY + 8, &[0x2037, 0x2109]);
    cpu.reset(&mut bus, ENTRY);
    for s in 0..4 {
        cpu.step(&mut bus, s);
    }
    assert!(cpu.is_thumb());
    assert_eq!((cpu.gpr(0), cpu.gpr(1)), (0x37, 0x09));
}

#[test]
fn cp15_faults() {
    let (mut f, mut fb) = build();
    run_steps(&mut f, &mut fb, &[0xEE07_0F1A], 1); // mcr p15, 0, r0, c7, c10, 0
    assert_eq!(f.binding().n_undef, 1, "CP15 must raise Undefined by default");
    assert_eq!(f.gpr(PC), 0x04 + 4, "mGBA's convention: vector + 4 after ARMWritePC");
    assert_eq!(f.cpsr() & psr::MODE, mode::UNDEFINED);

    let (mut g, mut gb) = build();
    g.binding_mut().cp15_noop = true;
    run_steps(&mut g, &mut gb, &[0xEE07_0F1A], 1);
    assert_eq!(g.binding().n_cp15_hits, 1);
    assert_eq!(g.binding().n_undef, 0);
}

#[test]
fn swi_is_taken() {
    // ARM: the handler at 0x08 is `mvn r0,#0 ; movs pc,lr`; the caller runs in System with I = F = 0
    {
        let (mut cpu, mut bus) = build();
        bus.lay_arm(0x08, &[0xE3E0_0000, 0xE1B0_F00E]);
        run_steps(
            &mut cpu,
            &mut bus,
            &[0xE321_F01F, 0xE3A0_0018, 0xEF12_3456, 0xE1A0_1000],
            3,
        );
        let b = cpu.binding();
        assert_eq!(b.n_swi, 1);
        assert_eq!(cpu.cpsr() & psr::MODE, mode::SUPERVISOR);
        assert!(!cpu.is_thumb());
        assert_ne!(cpu.cpsr() & psr::I, 0, "IRQ masked");
        assert_eq!(cpu.cpsr() & psr::F, 0, "FIQ is not");
        assert_eq!(cpu.gpr(LR), ENTRY + 12);
        assert_eq!(cpu.spsr() & 0xFF, 0x1F, "the caller's CPSR");
        assert_eq!(cpu.exec_pc(), 0x08, "the vector");
        assert_eq!(
            (b.last_swi.pc, b.last_swi.imm, b.last_swi.r0),
            (ENTRY + 8, 0x0012_3456, 0x18)
        );
        assert!(!b.last_swi.thumb);
        for s in 3..6 {
            cpu.step(&mut bus, s);
        }
        assert_eq!(cpu.cpsr() & psr::MODE, mode::SYSTEM, "SPSR restored");
        assert_eq!(cpu.gpr(1), 0xFFFF_FFFF, "the handler's value");
    }
    // Thumb: SWI 0xAB; the return address is the next halfword and the handler returns to Thumb
    {
        let (mut cpu, mut bus) = build();
        bus.lay_arm(0x08, &[0xE3E0_0000, 0xE1B0_F00E]);
        bus.lay_arm(ENTRY, &[0xE321_F01F, 0xE28F_0001, 0xE12F_FF10]);
        bus.lay_thumb(ENTRY + 12, &[0x2001, 0xDFAB, 0x1C01]);
        cpu.reset(&mut bus, ENTRY);
        for s in 0..5 {
            cpu.step(&mut bus, s);
        }
        let b = cpu.binding();
        assert_eq!(cpu.cpsr() & psr::MODE, mode::SUPERVISOR);
        assert!(!cpu.is_thumb(), "T cleared");
        assert_eq!(cpu.gpr(LR), ENTRY + 16);
        assert_eq!(cpu.spsr() & 0x20, 0x20, "the caller was Thumb");
        assert_eq!((b.last_swi.pc, b.last_swi.imm), (ENTRY + 14, 0xAB));
        assert!(b.last_swi.thumb);
        assert_eq!((b.swi_imm[0], b.swi_imm_n[0]), (0xAB, 1));
        for s in 5..8 {
            cpu.step(&mut bus, s);
        }
        assert!(cpu.is_thumb());
        assert_eq!(cpu.gpr(1), 0xFFFF_FFFF);
    }
    // [debug] --swi-nop: nothing entered, r0 back as it went in
    {
        let (mut cpu, mut bus) = build();
        cpu.binding_mut().swi_nop = true;
        run_steps(&mut cpu, &mut bus, &[0xE3A0_0018, 0xEF12_3456, 0xE1A0_1000], 3);
        assert_eq!(cpu.binding().n_swi, 1);
        assert_eq!(cpu.cpsr() & psr::MODE, mode::SUPERVISOR, "the reset mode");
        assert_eq!(cpu.gpr(1), 0x18);
    }
}

#[test]
fn bkpt_is_an_undefined_instruction() {
    {
        let (mut cpu, mut bus) = build();
        run_steps(&mut cpu, &mut bus, &[0xE120_0070], 1); // bkpt #0 (ARM)
        assert_eq!(cpu.binding().n_undef, 1);
        assert_eq!(cpu.cpsr() & psr::MODE, mode::UNDEFINED);
        assert_eq!(cpu.gpr(PC), 0x04 + 4);
    }
    {
        let (mut cpu, mut bus) = build();
        bus.lay_arm(ENTRY, &[0xE28F_0001, 0xE12F_FF10]);
        bus.lay_thumb(ENTRY + 8, &[0xBE00]); // bkpt #0 (Thumb)
        cpu.reset(&mut bus, ENTRY);
        for s in 0..3 {
            cpu.step(&mut bus, s);
        }
        assert_eq!(cpu.binding().n_undef, 1);
        assert_eq!(cpu.cpsr() & psr::MODE, mode::UNDEFINED);
        assert!(!cpu.is_thumb());
        assert_eq!(cpu.gpr(LR), ENTRY + 10, "after it");
    }
}

/// The binding's next step takes the latched abort, where two bare `ARMRun`s would run the sentinel's `B .` and latch
/// again.
#[test]
fn bad_fetch_parks() {
    let (mut cpu, mut bus) = build();
    run_steps(&mut cpu, &mut bus, &[0xEA3F_FFFE], 1); // b +0x1000000, far outside RAM
    assert!(
        cpu.binding().pending_pabt,
        "a fetch outside every region must latch PABT"
    );
    assert!(cpu.binding().n_fetch_sentinel >= 1);
    assert_eq!(
        cpu.core().prefetch,
        [0xEAFF_FFFE, 0xEAFF_FFFE],
        "parked on the sentinel's `b .`"
    );
    assert_eq!(cpu.step(&mut bus, 1), StepResult::PrefetchAbort);
}

/// The little-endian variant parks on `B .` too: the sentinel's bytes are laid in the variant's order.
#[test]
fn bad_fetch_parks_on_b_dot_little_endian() {
    let mut cpu: Arm7tdmi<Arm7tdmiLe, FlatBus> = Arm7tdmi::new();
    let mut bus = FlatBus::new(0x1_0000);
    let at = ENTRY as usize;
    bus.ram[at..at + 4].copy_from_slice(&0xEA3F_FFFEu32.to_le_bytes()); // b +0x1000000, far outside RAM
    cpu.reset(&mut bus, ENTRY);
    assert_eq!(cpu.step(&mut bus, 0), StepResult::Ran);
    assert!(cpu.binding().pending_pabt);
    assert_eq!(
        cpu.core().prefetch,
        [BRANCH_SELF, BRANCH_SELF],
        "parked on `b .`, read little-endian"
    );
    assert_eq!(cpu.step(&mut bus, 1), StepResult::PrefetchAbort);
}

/// The event hook pulls `cycles` back before `cycles + 1` can wrap (near `i32::MAX`, after a wrap, at the threshold),
/// and every step still runs.
#[test]
fn cycles_near_int32_max() {
    let (mut cpu, mut bus) = build();
    run_steps(&mut cpu, &mut bus, &[0xE280_0001, 0xEAFF_FFFD], 0); // add r0, r0, #1; b -> the add
    cpu.set_gpr(0, 0);
    cpu.core_mut().cycles = i32::MAX - 16;
    cpu.core_mut().next_event = i32::MAX - 15;
    for n in 0..200 {
        cpu.step(&mut bus, n);
    }
    let k = cpu.core();
    assert!(
        (0..CYCLE_REBASE_AT).contains(&k.cycles),
        "cycles was not pulled back below the rebase threshold: {}",
        k.cycles
    );
    assert!(k.next_event > k.cycles);
    assert_eq!(cpu.gpr(0), 100, "200 steps = 100 adds");

    // the post-wrap state itself: the first hook recovers
    cpu.core_mut().cycles = i32::MAX;
    cpu.core_mut().next_event = i32::MIN;
    cpu.step(&mut bus, 200);
    let k = cpu.core();
    assert!((0..CYCLE_REBASE_AT).contains(&k.cycles));
    assert_eq!(k.next_event, k.cycles + 1);
    assert_eq!(cpu.gpr(0), 101, "the step still ran");

    // and at the threshold exactly
    cpu.core_mut().cycles = CYCLE_REBASE_AT;
    cpu.core_mut().next_event = CYCLE_REBASE_AT;
    cpu.step(&mut bus, 201);
    assert!(cpu.core().cycles < 64);
}

#[test]
fn two_cpus_one_process() {
    let (mut a, mut ab) = build();
    let (mut b, mut bb) = build();
    run_steps(&mut a, &mut ab, &[0xE3A0_0011], 1);
    run_steps(&mut b, &mut bb, &[0xE3A0_0022], 1);
    assert_eq!((a.gpr(0), b.gpr(0)), (0x11, 0x22));
}

#[test]
fn data_abort_single_loads() {
    // ARM LDR, pre-indexed with writeback: the destination is not written, the base is
    {
        let (mut cpu, mut bus) = build_aborting();
        // msr cpsr_c,#0x1F; mov r0,#0x11; mov r1,#0x100000; ldr r0,[r1,#4]!
        let prog = [0xE321_F01F, 0xE3A0_0011, 0xE3A0_1601, 0xE5B1_0004];
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 3), StepResult::Ran);
        assert_eq!(cpu.step(&mut bus, 3), StepResult::DataAbort);
        check_abort_entry(&cpu, 0x10, ENTRY + 12 + 8, false);
        assert_eq!(cpu.gpr(0), 0x11, "not written");
        assert_eq!(cpu.gpr(1), UNMAPPED + 4, "written back");
        let b = cpu.binding();
        assert_eq!((b.n_dabt, b.n_pabt), (1, 0));
        let a = &b.first_abort;
        assert_eq!((a.step, a.pc, a.addr, a.size), (3, ENTRY + 12, UNMAPPED + 4, 4));
        assert!(!a.is_write && !a.prefetch && !a.thumb);
        assert_eq!(a.mode, 0x1F);
        assert_eq!(a.source.as_str(), SRC);
    }
    // post-indexed into its own base: the written-back base stands
    {
        let (mut cpu, mut bus) = build_aborting();
        let prog = [0xE321_F01F, 0xE3A0_1601, 0xE491_1004]; // ldr r1,[r1],#4
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 3), StepResult::DataAbort);
        assert_eq!(cpu.gpr(1), UNMAPPED + 4);
    }
    // LDRB and LDRH: the refused width is the report's
    for (op, size) in [(0xE5D1_0000u32, 1u8), (0xE1D1_00B0, 2)] {
        let (mut cpu, mut bus) = build_aborting();
        let prog = [0xE321_F01F, 0xE3A0_0011, 0xE3A0_1601, op];
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 4), StepResult::DataAbort);
        assert_eq!(cpu.gpr(0), 0x11);
        assert_eq!(cpu.binding().first_abort.size, size);
    }
    // Thumb LDR: LR is still the instruction + 8, and the SPSR says Thumb
    {
        let (mut cpu, mut bus) = build_aborting();
        bus.lay_arm(
            ENTRY,
            &[0xE321_F01F, 0xE3A0_0011, 0xE3A0_1601, 0xE28F_2001, 0xE12F_FF12],
        );
        bus.lay_thumb(ENTRY + 20, &[0x6808]); // ldr r0,[r1,#0]
        cpu.reset(&mut bus, ENTRY);
        for s in 0..5 {
            assert_eq!(cpu.step(&mut bus, s), StepResult::Ran);
        }
        assert!(cpu.is_thumb());
        assert_eq!(cpu.step(&mut bus, 5), StepResult::DataAbort);
        check_abort_entry(&cpu, 0x10, ENTRY + 20 + 8, true);
        assert_eq!(cpu.gpr(0), 0x11);
        assert!(cpu.binding().first_abort.thumb);
    }
}

#[test]
fn data_abort_store() {
    let (mut cpu, mut bus) = build_aborting();
    let prog = [0xE321_F01F, 0xE3A0_1601, 0xE521_0004]; // str r0,[r1,#-4]!
    assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 3), StepResult::DataAbort);
    check_abort_entry(&cpu, 0x10, ENTRY + 8 + 8, false);
    assert_eq!(cpu.gpr(1), UNMAPPED - 4);
    let a = &cpu.binding().first_abort;
    assert!(a.is_write);
    assert_eq!(a.addr, UNMAPPED - 4);
}

#[test]
fn data_abort_ldm() {
    // nothing from the refused word on is loaded; the base is written back with W, kept without
    for (op, want_base) in [(0xE8B1_000Fu32, 0xFFF8u32 + 16), (0xE891_000F, 0xFFF8)] {
        let (mut cpu, mut bus) = build_aborting();
        bus.be32(0xFFF8, 0xAAAA_0000);
        bus.be32(0xFFFC, 0xBBBB_0000);
        // msr; mov r1,#0xFF00; orr r1,#0xF8; mov r2,#0x22; mov r3,#0x33; ldmia r1(!),{r0-r3}
        let prog = [0xE321_F01F, 0xE3A0_1CFF, 0xE381_10F8, 0xE3A0_2022, 0xE3A0_3033, op];
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 6), StepResult::DataAbort);
        check_abort_entry(&cpu, 0x10, ENTRY + 20 + 8, false);
        assert_eq!(cpu.gpr(0), 0xAAAA_0000, "before it");
        assert_eq!(cpu.gpr(1), want_base);
        assert_eq!((cpu.gpr(2), cpu.gpr(3)), (0x22, 0x33), "from it on");
        assert_eq!(cpu.binding().first_abort.addr, 0x1_0000, "the first refused");
    }
    // R15 in the list, its word refused: the PC is not loaded
    {
        let (mut cpu, mut bus) = build_aborting();
        bus.be32(0xFFFC, 0xCCCC_0000);
        let prog = [0xE321_F01F, 0xE3A0_1CFF, 0xE381_10FC, 0xE891_8001]; // ldmia r1,{r0,pc}
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 4), StepResult::DataAbort);
        check_abort_entry(&cpu, 0x10, ENTRY + 12 + 8, false);
        assert_eq!(cpu.gpr(0), 0xCCCC_0000);
    }
    // Thumb POP: SP-based, and a Thumb LDM always writes back
    {
        let (mut cpu, mut bus) = build_aborting();
        bus.be32(0xFFF8, 0xAAAA_0000);
        bus.be32(0xFFFC, 0xBBBB_0000);
        bus.lay_arm(
            ENTRY,
            &[
                0xE321_F01F,
                0xE3A0_DCFF,
                0xE38D_D0F8,
                0xE3A0_2022,
                0xE28F_0001,
                0xE12F_FF10,
            ],
        );
        bus.lay_thumb(ENTRY + 24, &[0xBC0F]); // pop {r0-r3}
        cpu.reset(&mut bus, ENTRY);
        for s in 0..6 {
            cpu.step(&mut bus, s);
        }
        assert_eq!(cpu.step(&mut bus, 6), StepResult::DataAbort);
        check_abort_entry(&cpu, 0x10, ENTRY + 24 + 8, true);
        assert_eq!((cpu.gpr(0), cpu.gpr(1), cpu.gpr(2)), (0xAAAA_0000, 0xBBBB_0000, 0x22));
        assert_eq!(
            cpu.core().banked_registers[0][0],
            0xFFF8 + 16,
            "System's SP is the one written back"
        );
    }
}

#[test]
fn data_abort_stm_and_swp() {
    // STM completes: every word crosses the bus, the refused one is lost, the base is written back
    {
        let (mut cpu, mut bus) = build_aborting();
        let prog = [
            0xE321_F01F,
            0xE3A0_0011,
            0xE3A0_2022,
            0xE3A0_1CFF,
            0xE381_10FC,
            0xE8A1_0005,
        ];
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 6), StepResult::DataAbort);
        check_abort_entry(&cpu, 0x10, ENTRY + 20 + 8, false);
        assert_eq!(bus.ram[0xFFFF], 0x11, "the first landed");
        assert_eq!(cpu.gpr(1), 0xFFFC + 8, "written back");
        let a = &cpu.binding().first_abort;
        assert_eq!(a.addr, 0x1_0000);
        assert!(a.is_write);
    }
    // SWP "is aborted as though it had not been executed": nothing loaded, nothing written
    {
        let (mut cpu, mut bus) = build_aborting();
        let prog = [0xE321_F01F, 0xE3A0_0011, 0xE3A0_2022, 0xE3A0_1601, 0xE101_0092];
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 5), StepResult::DataAbort);
        check_abort_entry(&cpu, 0x10, ENTRY + 16 + 8, false);
        assert_eq!(cpu.gpr(0), 0x11, "nothing loaded");
        assert_eq!(bus.n_unmapped, 1, "nor written");
        assert!(!cpu.binding().first_abort.is_write, "the read");
    }
}

#[test]
fn prefetch_abort() {
    {
        let (mut cpu, mut bus) = build_aborting();
        let prog = [0xE321_F01F, 0xE3A0_0601, 0xE12F_FF10]; // mov r0,#0x100000; bx r0
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 3), StepResult::Ran);
        assert!(cpu.pabt_due(3));
        assert_eq!(cpu.step(&mut bus, 3), StepResult::PrefetchAbort);
        check_abort_entry(&cpu, 0x0C, UNMAPPED + 4, false);
        let b = cpu.binding();
        assert_eq!((b.n_pabt, b.n_dabt), (1, 0));
        let a = &b.first_abort;
        assert!(a.prefetch);
        assert_eq!((a.pc, a.addr), (UNMAPPED, UNMAPPED));
        assert_eq!(a.source.as_str(), SRC, "the chipset's words");
        assert!(!b.pending_pabt);
        assert!(!cpu.pabt_due(4));
    }
    // Thumb: bx to an odd address nothing decodes
    {
        let (mut cpu, mut bus) = build_aborting();
        let prog = [0xE321_F01F, 0xE3A0_0601, 0xE380_0001, 0xE12F_FF10];
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 5), StepResult::PrefetchAbort);
        check_abort_entry(&cpu, 0x0C, UNMAPPED + 4, true);
        let a = &cpu.binding().first_abort;
        assert!(a.thumb);
        assert_eq!(a.size, 2);
    }
    // no chipset answer: a fetch the space cannot back still aborts, in the space's words
    {
        let (mut cpu, mut bus) = build();
        assert_eq!(
            run_steps(&mut cpu, &mut bus, &[0xE3A0_0601, 0xE12F_FF10], 3),
            StepResult::PrefetchAbort
        );
        assert_eq!(
            cpu.binding().first_abort.source.as_str(),
            "no executable region decodes it"
        );
    }
}

#[test]
fn abort_priorities() {
    // FIQ and IRQ outrank a prefetch abort: an interrupt at the boundary moves the PC and drops the latch
    {
        let (mut cpu, mut bus) = build_aborting();
        bus.be32(0x18, 0xE1A0_0000); // IRQ: mov r0, r0
        assert_eq!(
            run_steps(&mut cpu, &mut bus, &[0xE321_F01F, 0xE3A0_0601, 0xE12F_FF10], 3),
            StepResult::Ran
        );
        assert!(cpu.binding().pending_pabt);
        cpu.raise_irq(&mut bus);
        assert_eq!(cpu.cpsr() & psr::MODE, mode::IRQ);
        assert_eq!(cpu.gpr(LR), UNMAPPED + 4);
        assert!(!cpu.pabt_due(3), "the latch is gone");
        assert_eq!(cpu.step(&mut bus, 3), StepResult::Ran, "the handler runs");
        assert_eq!(cpu.binding().n_pabt, 0);
    }
    // a data abort outranks both and leaves F as it was: an FIQ due then is taken inside the abort handler
    {
        let (mut cpu, mut bus) = build_aborting();
        let prog = [0xE321_F01F, 0xE3A0_1601, 0xE591_0000]; // ldr r0,[r1]
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 3), StepResult::DataAbort);
        assert_eq!(cpu.cpsr() & psr::F, 0);
        cpu.raise_fiq(&mut bus);
        assert_eq!(cpu.cpsr() & psr::MODE, mode::FIQ);
        assert_eq!(cpu.gpr(LR), 0x10 + 4, "in the handler");
        assert_eq!(cpu.spsr() & 0x1F, mode::ABORT);
    }
}

#[test]
fn abort_injection() {
    // the first data access at or after the step is refused as the bus would refuse it
    {
        let (mut cpu, mut bus) = build();
        cpu.binding_mut().inject_dabt_at = 1; // the mov at 1 makes none
        let prog = [0xE3A0_1A02, 0xE3A0_0011, 0xE591_0000]; // ldr r0,[r1] (RAM)
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 3), StepResult::DataAbort);
        assert_eq!(cpu.gpr(0), 0x11);
        let a = &cpu.binding().first_abort;
        assert_eq!((a.addr, a.step), (0x2000, 2));
        assert_eq!(a.source.as_str(), "injected by --abort-at [debug]");
        assert_eq!(cpu.binding().inject_dabt_at, 0, "once");
    }
    // the instruction fetched at or after the step
    {
        let (mut cpu, mut bus) = build();
        cpu.binding_mut().inject_pabt_at = 1;
        let prog = [0xE3A0_0011, 0xE3A0_0022, 0xE3A0_0033];
        assert_eq!(run_steps(&mut cpu, &mut bus, &prog, 1), StepResult::Ran);
        assert!(cpu.pabt_due(1));
        assert_eq!(cpu.step(&mut bus, 1), StepResult::PrefetchAbort);
        assert_eq!(cpu.gpr(0), 0x11, "the mov at 1 never ran");
        assert_eq!(cpu.gpr(LR), ENTRY + 4 + 4);
        assert_eq!(
            cpu.binding().first_abort.source.as_str(),
            "injected by --abort-at [debug]"
        );
    }
    // no chipset refusal: the machine's own stop on an unmapped access is not a CPU abort, so the step runs
    {
        let (mut cpu, mut bus) = build();
        assert_eq!(
            run_steps(&mut cpu, &mut bus, &[0xE3A0_1601, 0xE591_0000], 2),
            StepResult::Ran
        );
        assert_eq!(bus.n_unmapped, 1);
        assert_eq!(cpu.binding().n_dabt, 0);
    }
}
