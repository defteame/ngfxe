// SPDX-License-Identifier: MPL-2.0

//! The four hand-written ARM7TDMI quirks and the defined half of the fifth, on the BE-32 core over a RAM-and-MMIO
//! fixture.
//!
//! 1. `STR R15` and `STM {..., PC}` store the instruction address + 12.
//! 2. An unaligned `LDR` rotates the bus word right by 8 × (addr & 3) in the core, not in the bus as mGBA does: the
//!    device is handed the unaligned architectural offset and answers unrotated.
//! 3. Thumb `BL` is two instructions; an IRQ between them banks the partial LR and the split call completes.
//! 4. `SWP` on MMIO is exactly one read then one write (and `SWPB` through the byte path).
//! 5. `LDM ^` transfers the user bank and leaves the current mode's banked registers alone; the UNPREDICTABLE
//!    read-after is recorded as a stability check only.

mod support;

use ngfxe_cpu_arm::mgba::Arm7tdmi;
use ngfxe_cpu_arm::{Arm7tdmiBe32, LR, PC, mode, psr};
use support::{Dev, FlatBus};

const ENTRY: u32 = 0x1000;
const DATA: u32 = 0x2000;
const MMIO_BASE: u32 = 0x0610_0000;

type Cpu = Arm7tdmi<Arm7tdmiBe32, FlatBus>;

/// The fixture: 64 KiB of RAM at 0 and the counting device at BRAIN (genuine 32-bit registers).
fn build() -> (Cpu, FlatBus) {
    let mut bus = FlatBus::new(0x1_0000);
    bus.mmio = Some((
        MMIO_BASE,
        0x1_0000,
        Dev::Counter {
            answer: 0xDEAD_BEEF,
            log: vec![],
        },
        false,
    ));
    (Arm7tdmi::new(), bus)
}

fn run_arm(cpu: &mut Cpu, bus: &mut FlatBus, prog: &[u32], steps: u64) {
    bus.lay_arm(ENTRY, prog);
    cpu.reset(bus, ENTRY);
    for s in 0..steps {
        cpu.step(bus, s);
    }
}

fn log(bus: &FlatBus) -> &[(char, u8, u32, u32)] {
    match bus.dev() {
        Dev::Counter { log, .. } => log,
        Dev::Lane { .. } => &[],
    }
}

#[test]
fn quirk1_str_pc_is_plus_twelve() {
    let (mut cpu, mut bus) = build();
    // mov r0,#0x99; mov r1,#0x2000; str pc,[r1]; add r2,r1,#8; stmia r2,{r0,pc}
    run_arm(
        &mut cpu,
        &mut bus,
        &[0xE3A0_0099, 0xE3A0_1A02, 0xE581_F000, 0xE281_2008, 0xE882_8001],
        5,
    );
    let (str_at, stm_at) = (ENTRY + 0x08, ENTRY + 0x10);
    let stored = bus.word(DATA);
    assert_ne!(
        stored,
        str_at + 8,
        "STR R15 stored PC+8 -- that is the ARM9 rule, not ARM7TDMI"
    );
    assert_eq!(stored, str_at + 12);
    assert_eq!(bus.word(DATA + 8), 0x99);
    assert_eq!(
        bus.word(DATA + 0xC),
        stm_at + 12,
        "STM with R15 in the list must store the address + 12 too"
    );
}

#[test]
fn quirk2_unaligned_ldr_rotates_in_the_core() {
    let (mut cpu, mut bus) = build();
    let word = 0x1122_3344u32;
    bus.be32(DATA, word);
    // mov r1,#0x2000; ldr r2,[r1]; ldr r3,[r1,#1]; ldr r4,[r1,#2]; ldr r5,[r1,#3]
    run_arm(
        &mut cpu,
        &mut bus,
        &[0xE3A0_1A02, 0xE591_2000, 0xE591_3001, 0xE591_4002, 0xE591_5003],
        5,
    );
    assert_eq!(cpu.gpr(2), word);
    assert_ne!(
        word.rotate_right(8),
        word,
        "the fixture word must change under rotation"
    );
    for k in 1..=3u32 {
        assert_eq!(
            cpu.gpr(2 + k as usize),
            word.rotate_right(8 * k),
            "LDR at +{k} must rotate by 8*(addr&3)"
        );
    }

    // the same load against the device
    let (mut cpu, mut bus) = build();
    run_arm(&mut cpu, &mut bus, &[0xE3A0_7661, 0xE597_6001], 2); // mov r7,#0x06100000; ldr r6,[r7,#1]
    let l = log(&bus);
    assert_eq!(l.len(), 1);
    assert_eq!(
        l[0],
        ('R', 4, 1, 0xDEAD_BEEF),
        "the device must see the UNALIGNED architectural offset"
    );
    assert_eq!(cpu.gpr(6), 0xDEAD_BEEFu32.rotate_right(8));
}

const TH_BL1: u32 = 0x1008;
const TH_BL2: u32 = 0x100A;
const TH_TGT: u32 = 0x1100;

fn lay_bl_program(bus: &mut FlatBus) {
    bus.lay_arm(ENTRY, &[0xE28F_0001, 0xE12F_FF10]); // add r0,pc,#1 ; bx r0
    bus.lay_thumb(TH_BL1, &[0xF000, 0xF87A]); // BL1 ; BL2 -> 0x1100
    bus.lay_thumb(TH_TGT, &[0x235A, 0x2401]); // movs r3,#0x5A ; movs r4,#1
    bus.lay_arm(0x18, &[0xEA00_0038]); // IRQ vector: b 0x100
    // the handler clobbers LR (the negative control), restores it, returns with subs pc,lr,#4
    bus.lay_arm(
        0x100,
        &[0xE3A0_A0AB, 0xE1A0_B00E, 0xE3A0_E0FF, 0xE1A0_E00B, 0xE25E_F004],
    );
}

#[test]
fn quirk3_thumb_bl_is_interruptible() {
    // baseline: the same BL with no interrupt
    let (mut f, mut fb) = build();
    lay_bl_program(&mut fb);
    f.reset(&mut fb, ENTRY);
    for s in 0..4 {
        f.step(&mut fb, s);
    }
    assert!(f.is_thumb());
    let (base_pc, base_lr) = (f.gpr(PC), f.gpr(LR));
    assert_eq!(base_pc, TH_TGT + 2, "the uninterrupted BL must land on its target");
    assert_eq!(
        base_lr,
        (TH_BL2 + 2) | 1,
        "BL must leave the Thumb return address with bit 0 set"
    );
    f.step(&mut fb, 4);
    assert_eq!(f.gpr(3), 0x5A);

    // the same program, interrupted between the halves
    let (mut g, mut gb) = build();
    lay_bl_program(&mut gb);
    g.reset(&mut gb, ENTRY);
    for s in 0..3 {
        g.step(&mut gb, s);
    }
    assert!(g.is_thumb());
    assert_eq!(g.gpr(PC), TH_BL2 + 2, "after BL1 the pipeline must sit on BL2");
    let partial = g.gpr(LR);
    assert_eq!(partial, TH_BL1 + 4, "BL1 must leave PC + (hi << 12) in LR");

    g.core_mut().cpsr &= !psr::I; // reset leaves Supervisor with I = F = 1; unmask IRQ
    g.raise_irq(&mut gb);
    assert_eq!(g.cpsr() & psr::MODE, mode::IRQ);
    assert!(!g.is_thumb());
    assert_eq!(
        g.gpr(LR),
        TH_BL2 + 4,
        "LR_irq from the THUMB width: SUBS PC, LR, #4 returns to BL2"
    );
    assert_eq!(g.gpr(PC), 0x18 + 4, "the IRQ vector is 0x18");
    assert_ne!(g.gpr(LR), partial, "entering IRQ banks the interrupted mode's LR away");

    for s in 3..7 {
        g.step(&mut gb, s); // b, mov r10, mov r11 lr, mov lr #0xFF
    }
    assert_eq!(g.gpr(LR), 0xFF, "the handler must really have clobbered the visible LR");
    g.set_privilege_mode(mode::SUPERVISOR);
    assert_eq!(
        g.gpr(LR),
        partial,
        "BL1's partial result survives in the SUPERVISOR bank"
    );
    g.set_privilege_mode(mode::IRQ);

    for s in 7..9 {
        g.step(&mut gb, s); // mov lr, r11 ; subs pc, lr, #4
    }
    assert_eq!(g.gpr(10), 0xAB, "the handler must actually have run");
    assert!(g.is_thumb());
    assert_eq!(g.cpsr() & psr::MODE, mode::SUPERVISOR);
    assert_eq!(g.gpr(PC), TH_BL2 + 2, "the return lands ON BL2, resuming the split BL");
    assert_eq!(g.gpr(LR), partial, "THE PROPERTY: BL1's partial LR is banked");

    g.step(&mut gb, 9); // BL2, at last
    assert_eq!(g.gpr(PC), base_pc, "an interrupted BL reaches the SAME target");
    assert_eq!(g.gpr(LR), base_lr, "an interrupted BL leaves the SAME return address");
    g.step(&mut gb, 10);
    assert_eq!(g.gpr(3), 0x5A);
}

#[test]
fn quirk4_swp_on_mmio_is_one_read_one_write() {
    let (mut cpu, mut bus) = build();
    // mov r0,#0x5A; mov r1,#0x06100000; swp r2,r0,[r1]; mov r3,#0x77; add r4,r1,#4; swpb r5,r3,[r4]
    let prog = [
        0xE3A0_005A,
        0xE3A0_1661,
        0xE101_2090,
        0xE3A0_3077,
        0xE281_4004,
        0xE144_5093,
    ];
    run_arm(&mut cpu, &mut bus, &prog, 3);
    let l = log(&bus).to_vec();
    assert_eq!(l.len(), 2, "SWP must produce EXACTLY one read and one write");
    assert_eq!(l[0], ('R', 4, 0, 0xDEAD_BEEF), "SWP reads BEFORE it writes");
    assert_eq!(l[1], ('W', 4, 0, 0x5A));
    assert_eq!(cpu.gpr(2), 0xDEAD_BEEF, "SWP returns the value read");
    assert_eq!((bus.n_reads, bus.n_writes), (1, 1));

    for s in 3..6 {
        cpu.step(&mut bus, s);
    }
    let l = log(&bus);
    assert_eq!(l.len(), 4, "SWPB must add exactly one read and one write");
    assert_eq!(l[2], ('R', 1, 4, 0xEF));
    assert_eq!(l[3], ('W', 1, 4, 0x77));
    assert_eq!(cpu.gpr(5), 0xEF);
}

const USR_SP: u32 = 0x0D0D_0D0D;
const USR_LR: u32 = 0x0E0E_0E0E;
const IRQ_SP: u32 = 0x1D1D_1D1D;
const IRQ_LR: u32 = 0x1E1E_1E1E;
const LD_SP: u32 = 0xAAAA_1111;
const LD_LR: u32 = 0xBBBB_2222;

fn ldm_user_setup(prog: &[u32], steps: u64) -> (Cpu, FlatBus) {
    let (mut cpu, mut bus) = build();
    bus.lay_arm(ENTRY, prog);
    bus.be32(DATA, LD_SP);
    bus.be32(DATA + 4, LD_LR);
    cpu.reset(&mut bus, ENTRY);
    // seed the user bank through System, then the IRQ bank
    cpu.set_privilege_mode(mode::SYSTEM);
    cpu.core_mut().cpsr = (cpu.cpsr() & !psr::MODE) | mode::SYSTEM;
    cpu.set_gpr(13, USR_SP);
    cpu.set_gpr(14, USR_LR);
    cpu.set_privilege_mode(mode::IRQ);
    cpu.core_mut().cpsr = (cpu.cpsr() & !psr::MODE) | mode::IRQ;
    cpu.set_gpr(13, IRQ_SP);
    cpu.set_gpr(14, IRQ_LR);
    for s in 0..steps {
        cpu.step(&mut bus, s);
    }
    (cpu, bus)
}

#[test]
fn ldm_user_bank() {
    // mov r0,#0x2000; ldmia r0,{r13,r14}^
    let (mut cpu, _bus) = ldm_user_setup(&[0xE3A0_0A02, 0xE8D0_6000], 2);
    assert_eq!(
        cpu.core().privilege_mode,
        mode::IRQ,
        "the mode is restored around the transfer"
    );
    assert_eq!(cpu.gpr(13), IRQ_SP, "LDM ^ must NOT write the current mode's banked SP");
    assert_eq!(cpu.gpr(14), IRQ_LR, "LDM ^ must NOT write the current mode's banked LR");
    cpu.set_privilege_mode(mode::SYSTEM);
    assert_eq!(
        (cpu.gpr(13), cpu.gpr(14)),
        (LD_SP, LD_LR),
        "LDM ^ transfers into the USER bank"
    );
    assert_ne!(cpu.gpr(13), USR_SP, "the user-bank seed must have been overwritten");
}

#[test]
fn ldm_user_read_after_is_stable() {
    // mov r0,#0x2000; ldmia r0,{r13,r14}^; mov r5,r13; mov r6,r14  (the read-after is UNPREDICTABLE)
    let prog = [0xE3A0_0A02, 0xE8D0_6000, 0xE1A0_500D, 0xE1A0_600E];
    let (a, _) = ldm_user_setup(&prog, 4);
    let (b, _) = ldm_user_setup(&prog, 4);
    assert_eq!(
        (a.gpr(5), a.gpr(6)),
        (b.gpr(5), b.gpr(6)),
        "the read-after-LDM^ choice must be STABLE"
    );
    // a change detector, not a correctness claim: the recorded choice is the current mode's banked value
    assert_eq!(
        (a.gpr(5), a.gpr(6)),
        (IRQ_SP, IRQ_LR),
        "the recorded read-after-LDM^ choice CHANGED"
    );
}
