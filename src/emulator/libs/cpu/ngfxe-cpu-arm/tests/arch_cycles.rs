// SPDX-License-Identifier: MPL-2.0

//! The architecture core's time: each instruction class's cycles by the ARM9TDMI's table (`ngfxe_isa_arm::arm9`), the
//! load interlocks with the instructions after a load, a multiply's early termination, the memory's fold by the fetch
//! region, and the exceptions' entries. Every figure is in eighths of a cycle, the core's count.

use ngfxe_cpu_arm::{Ack, Arm, ArmBus, Data, FetchRegion, IRQ_LINE, SourceBuf, Ti925tLe, WaitStates, mode, psr};
use ngfxe_emu_core::{Origin, Processor, StepCrossing};

/// 1 MiB of little-endian RAM at 0; its upper half is "external": each instruction fetched there costs [`FOLD`]
/// eighths more. Anything past it is refused.
struct Ram {
    ram: Vec<u8>,
}

const RAM: u32 = 0x10_0000;
const EXTERNAL: u32 = 0x8_0000;
const FOLD: u8 = 4;

impl Ram {
    fn new() -> Ram {
        Ram {
            ram: vec![0; RAM as usize],
        }
    }
    fn arm(&mut self, at: u32, words: &[u32]) {
        for (i, w) in words.iter().enumerate() {
            let a = (at + 4 * i as u32) as usize;
            self.ram[a..a + 4].copy_from_slice(&w.to_le_bytes());
        }
    }
    fn thumb(&mut self, at: u32, halves: &[u16]) {
        for (i, h) in halves.iter().enumerate() {
            let a = (at + 2 * i as u32) as usize;
            self.ram[a..a + 2].copy_from_slice(&h.to_le_bytes());
        }
    }
    fn get(&self, pa: u32, n: u32) -> Option<u32> {
        (pa.checked_add(n)? <= RAM).then(|| {
            let a = pa as usize;
            (0..n as usize).fold(0u32, |v, k| v | (u32::from(self.ram[a + k]) << (8 * k)))
        })
    }
    fn put(&mut self, pa: u32, n: u32, v: u32) -> bool {
        if pa.checked_add(n).is_none_or(|e| e > RAM) {
            return false;
        }
        for k in 0..n {
            self.ram[(pa + k) as usize] = (v >> (8 * k)) as u8;
        }
        true
    }
}

impl StepCrossing for Ram {}

impl ArmBus for Ram {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        let external = pa >= EXTERNAL;
        (pa < RAM).then_some(FetchRegion {
            base: if external { EXTERNAL } else { 0 },
            mask: EXTERNAL - 1,
            id: u32::from(external),
            waits: WaitStates {
                seq16: if external { FOLD } else { 0 },
                ..WaitStates::ZERO
            },
        })
    }
    fn fetch32(&mut self, id: u32, off: u32) -> [u8; 4] {
        let a = (off + id * EXTERNAL) as usize;
        [self.ram[a], self.ram[a + 1], self.ram[a + 2], self.ram[a + 3]]
    }
    fn fetch16(&mut self, id: u32, off: u32) -> [u8; 2] {
        let a = (off + id * EXTERNAL) as usize;
        [self.ram[a], self.ram[a + 1]]
    }
    fn read32(&mut self, pa: u32, _: &Origin) -> Data {
        self.get(pa & !3, 4).map_or(Data::aborted(0), Data::ok)
    }
    fn read16(&mut self, pa: u32, _: &Origin) -> Data {
        self.get(pa & !1, 2).map_or(Data::aborted(0), Data::ok)
    }
    fn read8(&mut self, pa: u32, _: &Origin) -> Data {
        self.get(pa, 1).map_or(Data::aborted(0), Data::ok)
    }
    fn write32(&mut self, pa: u32, v: u32, _: &Origin) -> Ack {
        if self.put(pa & !3, 4, v) { Ack::OK } else { Ack::ABORT }
    }
    fn write16(&mut self, pa: u32, v: u16, _: &Origin) -> Ack {
        if self.put(pa & !1, 2, u32::from(v)) {
            Ack::OK
        } else {
            Ack::ABORT
        }
    }
    fn write8(&mut self, pa: u32, v: u8, _: &Origin) -> Ack {
        if self.put(pa, 1, u32::from(v)) {
            Ack::OK
        } else {
            Ack::ABORT
        }
    }
    fn abort_source(&mut self, out: &mut SourceBuf) {
        out.set("past the RAM");
    }
}

/// Where the code goes (on-chip: no fold).
const AT: u32 = 0x1000;
/// The data the loads read.
const DATA: u32 = 0x4_0000;

/// The eighths the first instruction of ARM `code` takes, the registers set as `regs` and the flags as `cpsr`'s.
fn arm(code: &[u32], regs: &[(usize, u32)], cpsr: u32) -> u32 {
    first(AT, regs, cpsr, |b| b.arm(AT, code))
}

/// ... of Thumb `code`.
fn thumb(code: &[u16], regs: &[(usize, u32)], cpsr: u32) -> u32 {
    first(AT, regs, cpsr | psr::T, |b| b.thumb(AT, code))
}

/// The eighths the instruction at `at` takes.
fn first(at: u32, regs: &[(usize, u32)], cpsr: u32, lay: impl FnOnce(&mut Ram)) -> u32 {
    let mut bus = Ram::new();
    lay(&mut bus);
    let mut cpu = Arm::<Ti925tLe, Ram>::new();
    cpu.reset(at);
    cpu.set_cpsr(cpsr);
    cpu.set_gpr(1, DATA);
    for &(r, v) in regs {
        cpu.set_gpr(r, v);
    }
    let before = cpu.count();
    cpu.run_step(&mut bus);
    let took = cpu.count() - before;
    assert_eq!(
        took,
        u64::from(cpu.took()),
        "the count moves by what the instruction took"
    );
    took as u32
}

const SYS: u32 = mode::SYSTEM | psr::I | psr::F;
/// The flags with Z set.
const Z: u32 = SYS | psr::Z;

// ARM encodings used below
const ADD_R2_R0_1: u32 = 0xE280_2001; // ADD r2, r0, #1: reads r0
const MOV_R2_1: u32 = 0xE3A0_2001; // MOV r2, #1: a one-cycle data operation, writes r2
const MOV_R0_1: u32 = 0xE3A0_0001; // MOV r0, #1: writes r0
const ADD_R3_R0_1: u32 = 0xE280_3001; // ADD r3, r0, #1
const LDR_R0_R1: u32 = 0xE591_0000; // LDR r0, [r1]
const LDRB_R0_R1: u32 = 0xE5D1_0000; // LDRB r0, [r1]
const LDRH_R0_R1: u32 = 0xE1D1_00B0; // LDRH r0, [r1]
const MOV_R9_0: u32 = 0xE3A0_9000; // MOV r9, #0: reads nothing

/// The data processing rows: one cycle, a register-specified shift two, a write of the PC three (four with the shift);
/// an instruction whose condition fails one; a test of the PC's field writes no PC.
#[test]
fn data_processing() {
    assert_eq!(arm(&[0xE081_0002], &[], SYS), 8, "ADD r0, r1, r2");
    assert_eq!(arm(&[0xE081_0312], &[], SYS), 16, "ADD r0, r1, r2, LSL r3");
    assert_eq!(arm(&[0xE1A0_F002], &[(2, AT + 0x100)], SYS), 24, "MOV pc, r2");
    assert_eq!(
        arm(&[0xE081_F312], &[(2, AT + 0x100)], SYS),
        32,
        "ADD pc, r1, r2, LSL r3"
    );
    assert_eq!(arm(&[0x1081_0002], &[], Z), 8, "ADDNE with Z set");
    assert_eq!(
        arm(&[0x11A0_F002], &[(2, 0)], Z),
        8,
        "MOVNE pc, r2 with Z set: no branch, a cycle"
    );
    assert_eq!(arm(&[0xE15F_F00E], &[], SYS), 8, "CMP pc, lr with the PC's field");
    assert_eq!(arm(&[0xE10F_0000], &[], SYS), 8, "MRS");
    assert_eq!(arm(&[0xE128_F000], &[(0, 0)], SYS), 8, "MSR CPSR_f");
    assert_eq!(arm(&[0xE121_F000], &[(0, SYS)], SYS), 24, "MSR CPSR_c");
}

/// The single loads and stores, with the interlocks the next instructions make: a word load used next one cycle more,
/// a byte or halfword two, one when only the instruction after a one-cycle data operation uses it; a store's data is no
/// use; a load into the PC five cycles, no interlock; one whose condition fails none.
#[test]
fn single_transfers_and_their_interlocks() {
    assert_eq!(arm(&[LDR_R0_R1, MOV_R2_1], &[], SYS), 8, "unused");
    assert_eq!(arm(&[LDR_R0_R1, ADD_R2_R0_1], &[], SYS), 16, "used next");
    assert_eq!(arm(&[LDRB_R0_R1, ADD_R2_R0_1], &[], SYS), 24, "a byte used next");
    assert_eq!(arm(&[LDRH_R0_R1, ADD_R2_R0_1], &[], SYS), 24, "a halfword used next");
    assert_eq!(
        arm(&[LDRB_R0_R1, MOV_R2_1, ADD_R3_R0_1], &[], SYS),
        16,
        "a byte used second next"
    );
    assert_eq!(
        arm(&[LDRB_R0_R1, MOV_R0_1, ADD_R3_R0_1], &[], SYS),
        8,
        "the next writes it"
    );
    assert_eq!(
        arm(&[LDRB_R0_R1, LDR_R0_R1 | 0x2000, ADD_R3_R0_1], &[], SYS),
        8,
        "the next is no one-cycle data operation"
    );
    assert_eq!(
        arm(&[LDR_R0_R1, 0xE582_0000], &[(2, DATA + 16)], SYS),
        8,
        "STR r0, [r2]: data"
    );
    assert_eq!(arm(&[LDR_R0_R1, 0xE580_2000], &[], SYS), 16, "STR r2, [r0]: the base");
    assert_eq!(arm(&[0x0591_0000, ADD_R2_R0_1], &[], SYS), 8, "LDREQ not run");
    assert_eq!(arm(&[0xE581_0004], &[], SYS), 8, "STR");
    assert_eq!(arm(&[0xE1C1_00B4], &[], SYS), 8, "STRH");
    // LDR pc, [r1]: the word at DATA is the target
    let at = |code: &[u32]| {
        first(AT, &[], SYS, |b| {
            b.arm(AT, code);
            b.arm(DATA, &[AT + 0x100]);
        })
    };
    assert_eq!(at(&[0xE591_F000, ADD_R2_R0_1]), 40, "LDR pc");
}

/// A load's interlock reads the instructions after it in its own 1 KiB block only.
#[test]
fn an_interlock_stays_inside_its_1_kib_block() {
    let last = AT + 0x3FC;
    assert_eq!(
        first(last, &[], SYS, |b| b.arm(last, &[LDR_R0_R1, ADD_R2_R0_1])),
        8,
        "the next word is in the next block"
    );
    let before = AT + 0x3F8;
    assert_eq!(
        first(before, &[], SYS, |b| b.arm(before, &[LDR_R0_R1, ADD_R2_R0_1])),
        16
    );
}

/// The block transfers by count, the PC's four more, an empty list's PC; a load multiple's last register used next.
#[test]
fn block_transfers() {
    assert_eq!(arm(&[0xE891_0001, MOV_R9_0], &[], SYS), 16, "LDMIA r1, {{r0}}");
    assert_eq!(arm(&[0xE891_0005, MOV_R9_0], &[], SYS), 16, "LDMIA r1, {{r0, r2}}");
    assert_eq!(arm(&[0xE891_00FF, MOV_R9_0], &[], SYS), 64, "LDMIA r1, {{r0-r7}}");
    assert_eq!(arm(&[0xE881_0001], &[], SYS), 16, "STMIA r1, {{r0}}");
    assert_eq!(arm(&[0xE881_00FF], &[], SYS), 64, "STMIA r1, {{r0-r7}}");
    // LDMIA r1, {r2-r4}: r4 used next, the last; r2 used next, not
    assert_eq!(arm(&[0xE891_001C, 0xE284_5001], &[], SYS), 32);
    assert_eq!(arm(&[0xE891_001C, 0xE282_5001], &[], SYS), 24);
    // LDMIA r1, {r0, pc}: the words at DATA
    let ldm_pc = first(AT, &[], SYS, |b| {
        b.arm(AT, &[0xE891_8001]);
        b.arm(DATA, &[0, AT + 0x100]);
    });
    assert_eq!(ldm_pc, 48, "two registers with the PC: 2 + 4");
}

/// The branches three cycles; a multiply by its operand; the long multiplies; SWP and SWPB; the coprocessor; SWI and an
/// undefined instruction three, their entry included.
#[test]
fn branches_multiplies_and_the_rest() {
    assert_eq!(arm(&[0xEA00_0000], &[], SYS), 24, "B");
    assert_eq!(arm(&[0xEB00_0000], &[], SYS), 24, "BL");
    assert_eq!(arm(&[0xE12F_FF12], &[(2, AT + 0x100)], SYS), 24, "BX r2");
    assert_eq!(arm(&[0x0A00_0000], &[], SYS), 8, "BEQ not taken");
    assert_eq!(arm(&[0x0A00_0000], &[], Z), 24, "BEQ taken");
    // MUL r0, r3, r2: m by r2
    for (rs, m) in [
        (0x12u32, 1u32),
        (0x1234, 2),
        (0x12_3456, 3),
        (0x1234_5678, 4),
        (0xFFFF_FF00, 1),
    ] {
        assert_eq!(arm(&[0xE000_0293], &[(2, rs)], SYS), (2 + m) * 8, "MUL by {rs:#X}");
    }
    // UMULL r0, r4, r3, r2 and SMULL: r2 all ones is m 4 unsigned, 1 signed
    assert_eq!(arm(&[0xE084_0293], &[(2, u32::MAX)], SYS), (3 + 4) * 8, "UMULL");
    assert_eq!(arm(&[0xE0C4_0293], &[(2, u32::MAX)], SYS), (3 + 1) * 8, "SMULL");
    assert_eq!(arm(&[0xE101_0092, ADD_R3_R0_1], &[], SYS), 16, "SWP: no interlock");
    assert_eq!(arm(&[0xE141_0092, ADD_R3_R0_1], &[], SYS), 24, "SWPB used next");
    assert_eq!(arm(&[0xEE07_0F15], &[], SYS), 8, "MCR p15, c7 (an invalidation)");
    assert_eq!(arm(&[0xEE10_0F10, ADD_R3_R0_1], &[], SYS), 16, "MRC p15, c0 used next");
    assert_eq!(arm(&[0xEF00_0000], &[], SYS), 24, "SWI");
    assert_eq!(arm(&[0xE7F0_00F0], &[], SYS), 24, "an undefined instruction");
    assert_eq!(arm(&[0xE120_0070], &[], SYS), 24, "BKPT: undefined on ARMv4T");
}

/// The Thumb instructions cost their ARM ones'.
#[test]
fn thumb_instructions() {
    let t = thumb;
    assert_eq!(t(&[0x1888], &[], SYS), 8, "ADDS r0, r1, r2");
    assert_eq!(t(&[0x4088], &[], SYS), 16, "LSLS r0, r1");
    assert_eq!(t(&[0x4348], &[(0, 0x12)], SYS), 24, "MULS r0, r1: m by r0");
    assert_eq!(t(&[0x4348], &[(0, 0x1234_5678)], SYS), 48, "MULS r0, r1: m 4");
    assert_eq!(t(&[0x4687], &[(0, AT + 0x100)], SYS), 24, "MOV pc, r0");
    assert_eq!(t(&[0x4770], &[(14, AT + 0x101)], SYS), 24, "BX lr");
    assert_eq!(t(&[0x6808, 0x2800], &[], SYS), 16, "LDR r0, [r1]; CMP r0, #0");
    assert_eq!(t(&[0x7808, 0x2800], &[], SYS), 24, "LDRB r0, [r1]; CMP r0, #0");
    assert_eq!(
        t(&[0x7808, 0x2201, 0x2800], &[], SYS),
        16,
        "LDRB; MOVS r2, #1; CMP r0, #0"
    );
    assert_eq!(t(&[0x6808, 0x6010], &[(2, DATA + 16)], SYS), 8, "LDR; STR r0, [r2]");
    assert_eq!(t(&[0xB510], &[(13, DATA + 0x100)], SYS), 16, "PUSH {{r4, lr}}");
    assert_eq!(
        t(&[0xBC18, 0x4718], &[(13, DATA)], SYS),
        16,
        "POP {{r3, r4}}; BX r3: not the last"
    );
    assert_eq!(
        t(&[0xBC08, 0x4718], &[(13, DATA)], SYS),
        24,
        "POP {{r3}}; BX r3: the last"
    );
    let pop_pc = first(AT, &[(13, DATA)], SYS | psr::T, |b| {
        b.thumb(AT, &[0xBD10]);
        b.arm(DATA, &[0, AT + 0x101]);
    });
    assert_eq!(pop_pc, 48, "POP {{r4, pc}}");
    assert_eq!(t(&[0xD0FE], &[], SYS), 8, "BEQ not taken");
    assert_eq!(t(&[0xD0FE], &[], Z), 24, "BEQ taken");
    assert_eq!(t(&[0xE7FE], &[], SYS), 24, "B");
    assert_eq!(t(&[0xF000, 0xF800], &[], SYS), 8, "BL's first half");
    assert_eq!(t(&[0xDF00], &[], SYS), 24, "SWI");
}

/// The memory's fold: each instruction fetched from the external region costs its eighths more, a failed one too, a
/// prefetch abort none.
#[test]
fn the_fold_is_the_fetch_regions() {
    let x = EXTERNAL + 0x1000;
    assert_eq!(first(x, &[], SYS, |b| b.arm(x, &[0xE081_0002])), 8 + u32::from(FOLD));
    assert_eq!(first(x, &[], SYS, |b| b.arm(x, &[0xEA00_0000])), 24 + u32::from(FOLD));
    assert_eq!(first(x, &[], Z, |b| b.arm(x, &[0x1081_0002])), 8 + u32::from(FOLD));
    // a run across both: the census holds the fold apart
    let mut bus = Ram::new();
    bus.arm(AT, &[0xE081_0002, 0xEA00_0000 | ((x - AT - 12) >> 2)]);
    bus.arm(x, &[0xE081_0002, 0xE081_0002]);
    let mut cpu = Arm::<Ti925tLe, Ram>::new();
    cpu.reset(AT);
    cpu.set_cpsr(SYS);
    for _ in 0..4 {
        cpu.run_step(&mut bus);
    }
    let c = cpu.census();
    assert_eq!((c.insns, c.units, c.fold), (4, 8 + 24 + 2 * (8 + 4), 2 * 4));
    assert_eq!(cpu.count(), c.units);
}

/// The exceptions' entries: a data abort after its instruction, a prefetch abort in an instruction's place, an
/// interrupt after one, each three cycles.
#[test]
fn the_exceptions_entries() {
    // LDR r0, [r1] past the RAM: its cycle, then the abort's entry
    assert_eq!(arm(&[LDR_R0_R1], &[(1, RAM + 4)], SYS), 8 + 24);
    // MOV pc, r2 past the RAM: three cycles, then the prefetch abort's three in the next instruction's place
    let mut bus = Ram::new();
    bus.arm(AT, &[0xE1A0_F002]);
    let mut cpu = Arm::<Ti925tLe, Ram>::new();
    cpu.reset(AT);
    cpu.set_cpsr(SYS);
    cpu.set_gpr(2, RAM + 0x100);
    cpu.run_step(&mut bus);
    cpu.run_step(&mut bus);
    assert_eq!((cpu.counts().pabt, cpu.count()), (1, 24 + 24));
    // an IRQ taken after an instruction
    let mut bus = Ram::new();
    bus.arm(AT, &[0xE081_0002]);
    let mut cpu = Arm::<Ti925tLe, Ram>::new();
    cpu.reset(AT);
    cpu.set_cpsr(mode::SYSTEM);
    Processor::set_irq_inputs(&mut cpu, IRQ_LINE);
    cpu.run_step(&mut bus);
    assert_eq!((cpu.counts().irq, cpu.count()), (1, 8 + 24));
    assert_eq!(cpu.census().units, 8 + 24, "the census holds the entry");
}
