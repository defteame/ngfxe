// SPDX-License-Identifier: MPL-2.0

//! The BE-32 lane table: real instructions on the BE-32 core over guest-order RAM read big-endian (as the address
//! space reads it), asserting which byte `LDRB` returns, where `STRB` puts it, which half `LDRH` reads, and what a
//! halfword-only device is handed. Five cases run verbatim instruction words of the 04.08 image (named by address);
//! every fixture is synthesised.
//!
//! The unaligned `LDR` takes the architectural rotate, in the core. An odd `LDRH` truncates to the aligned halfword
//! (the address space's behaviour, measured, not the ARM7TDMI rotate).

mod support;

use ngfxe_cpu_arm::mgba::Arm7tdmi;
use ngfxe_cpu_arm::{Arm7tdmiBe32, PC};
use support::{Dev, FlatBus};

const ENTRY: u32 = 0x1000;
const MMIO_BASE: u32 = 0x0004_0000;
const PAT: u32 = 0x1122_3344;
const PAT_ADDR: u32 = 0x2000;

type Cpu = Arm7tdmi<Arm7tdmiBe32, FlatBus>;

/// (offset, what LDRB returns, what a little-endian lane map would have returned)
const BYTE_LANE: [(u32, u32, u32); 4] = [(0, 0x11, 0x44), (1, 0x22, 0x33), (2, 0x33, 0x22), (3, 0x44, 0x11)];
const HALF_LANE: [(u32, u32, u32); 2] = [(0, 0x1122, 0x3344), (2, 0x3344, 0x1122)];
const STORE_BYTE: [u32; 4] = [0xAA, 0xBB, 0xCC, 0xDD];

const fn mov_imm8(rd: u32, imm: u32) -> u32 {
    0xE3A0_0000 | (rd << 12) | imm
}
const fn add_imm8(rd: u32, rn: u32, imm: u32) -> u32 {
    0xE280_0000 | (rn << 16) | (rd << 12) | imm
}
const fn ldrb_r1(rd: u32, off: u32) -> u32 {
    0xE5D1_0000 | (rd << 12) | off
}
const fn strb_r2(rd: u32, off: u32) -> u32 {
    0xE5C2_0000 | (rd << 12) | off
}
const fn ldrh_r1(rd: u32, off: u32) -> u32 {
    0xE1D1_00B0 | (rd << 12) | off
}
const fn strh_r2(rd: u32, off: u32) -> u32 {
    0xE1C2_00B0 | (rd << 12) | off
}
const fn ldrsb_r1(rd: u32, off: u32) -> u32 {
    0xE1D1_00D0 | (rd << 12) | off
}
const fn ldrsh_r1(rd: u32, off: u32) -> u32 {
    0xE1D1_00F0 | (rd << 12) | off
}
const fn ldr_r1(rd: u32) -> u32 {
    0xE591_0000 | (rd << 12)
}
const fn ldr_r2(rd: u32) -> u32 {
    0xE592_0000 | (rd << 12)
}
const MOV_R1_0X2000: u32 = 0xE3A0_1A02;
const MOV_R2_0X2000: u32 = 0xE3A0_2A02;
const ADD_PC_1_R2: u32 = 0xE28F_2001;
const BX_R2: u32 = 0xE12F_FF12;

fn build() -> (Cpu, FlatBus) {
    let mut bus = FlatBus::new(0x1_0000);
    let lane = Dev::Lane {
        reg: [0; 32],
        last_read: (0, 0),
        last_write: (0, 0, 0),
        n_read: 0,
        n_write: 0,
    };
    bus.mmio = Some((MMIO_BASE, 0x1_0000, lane, true));
    (Arm7tdmi::new(), bus)
}

fn run_arm(prog: &[u32], steps: u64, seed: &[(u32, u32)]) -> (Cpu, FlatBus) {
    let (mut cpu, mut bus) = build();
    for &(a, w) in seed {
        bus.be32(a, w);
    }
    bus.lay_arm(ENTRY, prog);
    cpu.reset(&mut bus, ENTRY);
    for s in 0..steps {
        cpu.step(&mut bus, s);
    }
    (cpu, bus)
}

/// The `arm` words, then the `thumb` halfwords after them (the ARM words end `add r2,pc,#1 ; bx r2`), run `steps`.
fn run_thumb(arm: &[u32], thumb: &[u16], steps: u64, seed: &[(u32, u32)]) -> (Cpu, FlatBus) {
    let (mut cpu, mut bus) = build();
    for &(a, w) in seed {
        bus.be32(a, w);
    }
    bus.lay_arm(ENTRY, arm);
    bus.lay_thumb(ENTRY + 4 * arm.len() as u32, thumb);
    cpu.reset(&mut bus, ENTRY);
    for s in 0..steps {
        cpu.step(&mut bus, s);
    }
    (cpu, bus)
}

#[test]
fn ldrb_four_lanes() {
    let mut prog = vec![MOV_R1_0X2000];
    prog.extend(BYTE_LANE.iter().enumerate().map(|(i, l)| ldrb_r1(4 + i as u32, l.0)));
    prog.push(ldr_r1(8));
    let (cpu, _) = run_arm(&prog, prog.len() as u64, &[(PAT_ADDR, PAT)]);
    for (i, &(_, want, wrong_le)) in BYTE_LANE.iter().enumerate() {
        assert_eq!(cpu.gpr(4 + i), want);
        assert_ne!(
            cpu.gpr(4 + i),
            wrong_le,
            "a little-endian lane map gives a different, plausible byte"
        );
        assert_eq!(cpu.gpr(4 + i) & 0xFFFF_FF00, 0);
    }
    assert_eq!(cpu.gpr(8), PAT);
    assert_eq!(
        (cpu.gpr(4) << 24) | (cpu.gpr(5) << 16) | (cpu.gpr(6) << 8) | cpu.gpr(7),
        PAT
    );
}

#[test]
fn strb_four_lanes() {
    let dst = 0x2010u32;
    let mut prog = vec![MOV_R2_0X2000, add_imm8(2, 2, 0x10)];
    prog.extend(STORE_BYTE.iter().enumerate().map(|(i, &b)| mov_imm8(4 + i as u32, b)));
    prog.extend(BYTE_LANE.iter().enumerate().map(|(i, l)| strb_r2(4 + i as u32, l.0)));
    prog.push(ldr_r2(9));
    let (cpu, bus) = run_arm(&prog, prog.len() as u64, &[(dst, 0)]);
    for (i, l) in BYTE_LANE.iter().enumerate() {
        assert_eq!(u32::from(bus.ram[(dst + l.0) as usize]), STORE_BYTE[i]);
    }
    assert_eq!(cpu.gpr(9), 0xAABB_CCDD);
    assert_eq!(bus.ram[(dst + 4) as usize], 0, "STRB touches ONE byte");
}

#[test]
fn ldrh_and_strh_two_lanes() {
    let prog = [MOV_R1_0X2000, ldrh_r1(4, 0), ldrh_r1(5, 2)];
    let (cpu, _) = run_arm(&prog, 3, &[(PAT_ADDR, PAT)]);
    for (i, &(_, want, wrong_le)) in HALF_LANE.iter().enumerate() {
        assert_eq!(cpu.gpr(4 + i), want);
        assert_ne!(cpu.gpr(4 + i), wrong_le);
        assert_eq!(cpu.gpr(4 + i) & 0xFFFF_0000, 0);
    }
    assert_eq!((cpu.gpr(4) << 16) | cpu.gpr(5), PAT);

    let dst = 0x2020u32;
    // mov r6,#0x1200; orr r6,r6,#0x34; mov r7,#0x5600; orr r7,r7,#0x78; strh r6,[r2]; strh r7,[r2,#2]; ldr r8,[r2]
    let prog = [
        MOV_R2_0X2000,
        add_imm8(2, 2, 0x20),
        0xE3A0_6C12,
        0xE386_6034,
        0xE3A0_7C56,
        0xE387_7078,
        strh_r2(6, 0),
        strh_r2(7, 2),
        ldr_r2(8),
    ];
    let (cpu, bus) = run_arm(&prog, prog.len() as u64, &[(dst, 0)]);
    assert_eq!(
        &bus.ram[dst as usize..dst as usize + 5],
        &[0x12, 0x34, 0x56, 0x78, 0x00]
    );
    assert_eq!(cpu.gpr(8), 0x1234_5678);
}

#[test]
fn signed_loads_same_lanes() {
    let src = 0x2050u32;
    let prog = [
        MOV_R1_0X2000,
        add_imm8(1, 1, 0x50),
        ldrsb_r1(4, 3),
        ldrsb_r1(5, 2),
        ldrsh_r1(6, 2),
        ldrsh_r1(7, 0),
    ];
    let (cpu, _) = run_arm(&prog, prog.len() as u64, &[(src, 0x0102_FF80)]);
    assert_eq!(cpu.gpr(4), 0xFFFF_FF80);
    assert_eq!(cpu.gpr(5), 0xFFFF_FFFF);
    assert_eq!(cpu.gpr(6), 0xFFFF_FF80);
    assert_eq!(cpu.gpr(7), 0x0000_0102);
}

#[test]
fn zero_extension_needs_a_high_bit() {
    let prog = [
        MOV_R1_0X2000,
        add_imm8(1, 1, 0x80),
        ldrb_r1(4, 0),
        ldrb_r1(5, 3),
        ldrh_r1(6, 0),
        ldrh_r1(7, 2),
    ];
    let (cpu, _) = run_arm(&prog, prog.len() as u64, &[(0x2080, 0x8899_AABB)]);
    assert_eq!(cpu.gpr(4), 0x88, "LDRB +0 zero-extends");
    assert_eq!(cpu.gpr(5), 0xBB, "LDRB +3 zero-extends");
    assert_eq!(cpu.gpr(6), 0x8899, "LDRH +0 zero-extends");
    assert_eq!(cpu.gpr(7), 0xAABB, "LDRH +2 zero-extends");
}

/// The firmware's byte spin-lock (04.08 0x013F7034): mov r1,#1; swpb r2,r1,[r0]; cmp r2,#0; bne; bx lr.
const SPINLOCK: [u32; 5] = [0xE3A0_1001, 0xE140_2091, 0xE352_0000, 0x1AFF_FFFB, 0xE12F_FF1E];

#[test]
fn swpb_firmware_spinlock() {
    let word = 0x2030u32;
    let mut prog = vec![0xE3A0_0A02, add_imm8(0, 0, 0x33)]; // mov r0,#0x2000; add r0,r0,#0x33
    prog.extend(SPINLOCK);

    // free lock: the byte at +3 (the LSB under BE-32) is 0
    let (cpu, bus) = run_arm(&prog, 6, &[(word, 0x5A5A_5A00)]);
    assert_eq!(cpu.gpr(2), 0, "SWPB must return the byte at word+3, the LSB");
    assert_eq!(&bus.ram[word as usize..word as usize + 4], &[0x5A, 0x5A, 0x5A, 0x01]);
    assert_eq!((bus.n_reads, bus.n_writes), (1, 1), "acquired on the first try");
    assert_eq!(
        cpu.gpr(PC),
        ENTRY + 6 * 4 + 4,
        "it fell out: the pending instruction is the bx lr"
    );

    // held lock: the byte at +3 is 0x5A; the loop keeps spinning
    let (cpu, bus) = run_arm(&prog, 14, &[(word, 0x0000_005A)]);
    assert_ne!(cpu.gpr(2), 0, "a held lock must never appear free");
    assert_eq!(cpu.gpr(2), 1, "second and later rounds see 0x01");
    assert_eq!(bus.ram[word as usize + 3], 1);
    assert_eq!(bus.ram[word as usize], 0);
    assert_eq!((bus.n_reads, bus.n_writes), (3, 3));
    assert_eq!(cpu.gpr(PC), ENTRY + 2 * 4 + 4, "still inside the loop");
}

#[test]
fn swp_word() {
    let word = 0x2040u32;
    // mov r0,#0x2000; add r0,r0,#0x40; mov r1,#0x01000000; orr r1,#0x20000; orr r1,#0x300; orr r1,#4; swp r2,r1,[r0]
    let prog = [
        0xE3A0_0A02,
        add_imm8(0, 0, 0x40),
        0xE3A0_1401,
        0xE381_1802,
        0xE381_1C03,
        0xE381_1004,
        0xE100_2091,
    ];
    let (cpu, bus) = run_arm(&prog, prog.len() as u64, &[(word, 0xDEAD_BEEF)]);
    assert_eq!(cpu.gpr(2), 0xDEAD_BEEF);
    assert_eq!(&bus.ram[word as usize..word as usize + 4], &[1, 2, 3, 4]);
}

#[test]
fn unaligned_ldr_rotates() {
    // ldr r4..r6 at 0x2001, 0x2002, 0x2003
    let prog = [
        MOV_R1_0X2000,
        add_imm8(1, 1, 1),
        ldr_r1(4),
        add_imm8(1, 1, 1),
        ldr_r1(5),
        add_imm8(1, 1, 1),
        ldr_r1(6),
    ];
    let (cpu, bus) = run_arm(&prog, prog.len() as u64, &[(PAT_ADDR, PAT)]);
    for k in 1..=3u32 {
        assert_ne!(PAT.rotate_right(8 * k), PAT, "the rotate must be observable");
        assert_eq!(
            cpu.gpr(3 + k as usize),
            PAT.rotate_right(8 * k),
            "unaligned LDR rotates by 8*(addr&3)"
        );
    }
    assert_eq!(
        (bus.ram[PAT_ADDR as usize], bus.ram[PAT_ADDR as usize + 3]),
        (0x11, 0x44)
    );
}

#[test]
fn unaligned_ldrh_truncates() {
    // mov r5,#0x2000; add r5,r5,#1; ldrh r6,[r5]
    let (cpu, _) = run_arm(&[0xE3A0_5A02, add_imm8(5, 5, 1), 0xE1D5_60B0], 3, &[(PAT_ADDR, PAT)]);
    assert_eq!(
        cpu.gpr(6),
        0x1122,
        "LDRH at an odd address truncates (the address space; ARM7TDMI rotates)"
    );
    assert_ne!(cpu.gpr(6), 0x0000_1122u32.rotate_right(8));
}

#[test]
fn firmware_thumb_byte_copy() {
    // 04.08 0x013E5B7A: ldrb r2,[r0]; ldrb r3,[r0,#1]; ldrb r4,[r0,#2]; ldrb r7,[r0,#3]; strb the same to [r1]
    let (src, dst) = (PAT_ADDR, 0x2100u32);
    let pre = [0xE3A0_0A02, 0xE3A0_1C21, ADD_PC_1_R2, BX_R2];
    let fw = [0x7802, 0x7843, 0x7884, 0x78C7, 0x700A, 0x704B, 0x708C, 0x70CF];
    let (cpu, bus) = run_thumb(&pre, &fw, 12, &[(src, PAT), (dst, 0)]);
    assert!(cpu.is_thumb());
    assert_eq!(
        [cpu.gpr(2), cpu.gpr(3), cpu.gpr(4), cpu.gpr(7)],
        [0x11, 0x22, 0x33, 0x44]
    );
    assert_eq!(
        bus.ram[dst as usize..dst as usize + 4],
        bus.ram[src as usize..src as usize + 4]
    );
}

#[test]
fn firmware_thumb_low_byte() {
    // 04.08 0x0134CF42: add r3,sp,#0 ; ldrb r0,[r3,#3] -- the LOW byte of a spilled word
    let sp_at = 0x2200u32;
    let (cpu, _) = run_thumb(
        &[0xE3A0_DC22, ADD_PC_1_R2, BX_R2],
        &[0xAB00, 0x78D8],
        5,
        &[(sp_at, PAT)],
    );
    assert_eq!(cpu.gpr(0), 0x44, "ldrb r0,[r3,#3] must give the LOW byte of [sp]");
    assert_eq!(cpu.gpr(3), sp_at);
}

#[test]
fn firmware_thumb_ldrh() {
    // 04.08 0x0134B380 ldrh r0,[r0] ; 0x0134B394 ldrh r0,[r5,#0x22]
    let (mut cpu, mut bus) = run_thumb(
        &[0xE3A0_0A02, 0xE3A0_5A02, ADD_PC_1_R2, BX_R2],
        &[0x8800, 0x8C68],
        5,
        &[(PAT_ADDR, PAT), (PAT_ADDR + 0x20, 0xAAAA_5555)],
    );
    assert_eq!(cpu.gpr(0), 0x1122, "ldrh r0,[r0] -> bits 31:16 of the word");
    cpu.step(&mut bus, 5);
    assert_eq!(
        cpu.gpr(0),
        0x5555,
        "ldrh r0,[r5,#0x22] -> bits 15:0 of the word at +0x20"
    );
}

#[test]
fn firmware_arm_mmio_halfword() {
    // 04.08 0x013F6FD0/0x013F6FD4/0x013F6FDC against a halfword-only device at 0x00040000
    let (mut cpu, mut bus) = build();
    if let Some((_, _, Dev::Lane { reg, .. }, _)) = &mut bus.mmio {
        reg[0x0E >> 1] = 0xC00E;
        reg[0x08 >> 1] = 0x1008;
    }
    bus.lay_arm(ENTRY, &[0xE3A0_1804, 0xE1D1_00BE, 0xE1C1_00BE, 0xE1D1_00B8]);
    cpu.reset(&mut bus, ENTRY);
    let lane = |bus: &FlatBus| match bus.dev() {
        Dev::Lane {
            last_read,
            last_write,
            n_read,
            n_write,
            ..
        } => (*last_read, *last_write, *n_read, *n_write),
        Dev::Counter { .. } => unreachable!(),
    };
    cpu.step(&mut bus, 0); // mov
    cpu.step(&mut bus, 1); // ldrh
    assert_eq!(
        lane(&bus).0,
        (0x0E, 2),
        "the device must see offset 0x0E, not 0x0C (addr^2)"
    );
    assert_eq!(cpu.gpr(0), 0xC00E);
    cpu.step(&mut bus, 2); // strh
    assert_eq!(lane(&bus).1, (0x0E, 2, 0xC00E));
    cpu.step(&mut bus, 3); // ldrh +8
    assert_eq!(lane(&bus).0, (0x08, 2));
    assert_eq!(cpu.gpr(0), 0x1008);
    assert_eq!((lane(&bus).2, lane(&bus).3), (2, 1));
    assert_eq!(
        bus.n_width_violations, 0,
        "the halfword-only window was neither split nor widened"
    );
}
