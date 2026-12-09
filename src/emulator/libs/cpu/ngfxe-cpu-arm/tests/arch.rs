// SPDX-License-Identifier: MPL-2.0

//! The architecture core on a little-endian RAM, its aborts in the base-restored model.

use ngfxe_cpu_arm::arch::{SECTION, STATE_VERSION};
use ngfxe_cpu_arm::{
    Ack, Arm, Arm7tdmiLe, ArmBus, Data, FIQ_LINE, FetchRegion, IRQ_LINE, LR, PC, SourceBuf, StepResult, Ti925tLe,
    WaitStates, mode, psr,
};
use ngfxe_emu_core::{ClockDomain, IrqInputs, Origin, Processor, RunExit, RunOn, Time};
use ngfxe_emu_state::{load, save};

/// 1 MiB of little-endian RAM at 0; anything past it is refused and not executable.
struct Ram {
    ram: Vec<u8>,
}

const RAM: u32 = 0x10_0000;

impl Ram {
    fn new() -> Self {
        Self {
            ram: vec![0; RAM as usize],
        }
    }
    fn w32(&mut self, a: u32, v: u32) {
        self.ram[a as usize..a as usize + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn r32(&self, a: u32) -> u32 {
        let b = &self.ram[a as usize..a as usize + 4];
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    }
    fn arm(&mut self, at: u32, words: &[u32]) {
        for (i, w) in words.iter().enumerate() {
            self.w32(at + 4 * i as u32, *w);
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

impl ArmBus for Ram {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        (pa < RAM).then_some(FetchRegion {
            base: 0,
            mask: RAM - 1,
            id: 0,
            waits: WaitStates::ZERO,
        })
    }
    fn fetch32(&mut self, _id: u32, off: u32) -> [u8; 4] {
        let a = off as usize;
        [self.ram[a], self.ram[a + 1], self.ram[a + 2], self.ram[a + 3]]
    }
    fn fetch16(&mut self, _id: u32, off: u32) -> [u8; 2] {
        let a = off as usize;
        [self.ram[a], self.ram[a + 1]]
    }
    fn read32(&mut self, pa: u32, _ctx: &Origin) -> Data {
        self.get(pa & !3, 4).map_or(Data::aborted(0), Data::ok)
    }
    fn read16(&mut self, pa: u32, _ctx: &Origin) -> Data {
        self.get(pa & !1, 2).map_or(Data::aborted(0), Data::ok)
    }
    fn read8(&mut self, pa: u32, _ctx: &Origin) -> Data {
        self.get(pa, 1).map_or(Data::aborted(0), Data::ok)
    }
    fn write32(&mut self, pa: u32, v: u32, _ctx: &Origin) -> Ack {
        if self.put(pa & !3, 4, v) { Ack::OK } else { Ack::ABORT }
    }
    fn write16(&mut self, pa: u32, v: u16, _ctx: &Origin) -> Ack {
        if self.put(pa & !1, 2, u32::from(v)) {
            Ack::OK
        } else {
            Ack::ABORT
        }
    }
    fn write8(&mut self, pa: u32, v: u8, _ctx: &Origin) -> Ack {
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

impl ngfxe_emu_core::StepCrossing for Ram {}

// a few encodings
const fn mov(rd: u32, imm8: u32, rot: u32) -> u32 {
    assert!(rot < 16 && imm8 < 256);
    0xE3A0_0000 | (rd << 12) | (rot << 8) | imm8
}
const fn orr(rd: u32, rn: u32, imm8: u32, rot: u32) -> u32 {
    assert!(rot < 16 && imm8 < 256);
    0xE380_0000 | (rn << 16) | (rd << 12) | (rot << 8) | imm8
}
const fn mcr(rd: u32, crn: u32, crm: u32, op2: u32) -> u32 {
    0xEE00_0F10 | (crn << 16) | (rd << 12) | (op2 << 5) | crm
}
const fn mrc(rd: u32, crn: u32, crm: u32, op2: u32) -> u32 {
    0xEE10_0F10 | (crn << 16) | (rd << 12) | (op2 << 5) | crm
}
const fn ldr_pre_wb(rd: u32, rn: u32, off: u32) -> u32 {
    0xE5B0_0000 | (rn << 16) | (rd << 12) | off
}
const fn ldr(rd: u32, rn: u32, off: u32) -> u32 {
    0xE590_0000 | (rn << 16) | (rd << 12) | off
}
const fn str(rd: u32, rn: u32, off: u32) -> u32 {
    0xE580_0000 | (rn << 16) | (rd << 12) | off
}
const fn b(from: u32, to: u32) -> u32 {
    0xEA00_0000 | ((to.wrapping_sub(from).wrapping_sub(8) >> 2) & 0x00FF_FFFF)
}
const SWI: u32 = 0xEF00_0001;
const BKPT: u32 = 0xE120_0070;
const ENTRY: u32 = 0x1000;

fn run_n<V: ngfxe_cpu_arm::CoreVariant>(cpu: &mut Arm<V, Ram>, bus: &mut Ram, n: usize) -> StepResult {
    let mut r = StepResult::Ran;
    for _ in 0..n {
        r = cpu.step(bus);
    }
    r
}

/// A core at `ENTRY` in System mode with interrupts enabled.
fn core<V: ngfxe_cpu_arm::CoreVariant>() -> Arm<V, Ram> {
    let mut cpu = Arm::<V, Ram>::new();
    cpu.reset(ENTRY);
    cpu.set_cpsr(mode::SYSTEM);
    cpu
}

#[test]
fn the_exceptions_and_their_link_values() {
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[SWI, BKPT]);
    let mut cpu = core::<Arm7tdmiLe>();
    assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    assert_eq!(
        (cpu.pc(), cpu.gpr(LR), cpu.cpsr() & psr::MODE),
        (0x08, ENTRY + 4, mode::SUPERVISOR)
    );
    assert_eq!(cpu.spsr(), mode::SYSTEM, "the SPSR holds the CPSR as it was");
    assert_ne!(cpu.cpsr() & psr::I, 0);
    assert_eq!(cpu.cpsr() & psr::F, 0, "F is not set by an SWI");
    // BKPT is undefined on ARMv4T: LR the next instruction
    cpu.set_cpsr(mode::SYSTEM);
    cpu.set_gpr(PC, ENTRY + 4);
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc(), cpu.gpr(LR), cpu.cpsr() & psr::MODE),
        (0x04, ENTRY + 8, mode::UNDEFINED)
    );
    assert_eq!(cpu.counts().undef, 1);
    // Thumb's SWI: LR the next halfword
    bus.thumb(0x2000, &[0xDF01]);
    cpu.set_cpsr(mode::SYSTEM | psr::T);
    cpu.set_gpr(PC, 0x2000);
    cpu.step(&mut bus);
    assert_eq!((cpu.pc(), cpu.gpr(LR), cpu.is_thumb()), (0x08, 0x2002, false));
    assert_eq!(cpu.spsr(), mode::SYSTEM | psr::T);
}

#[test]
fn fiq_is_delivered_before_irq() {
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[mov(0, 1, 0), mov(0, 2, 0)]);
    let mut cpu = core::<Arm7tdmiLe>();
    cpu.set_irq_inputs(IrqInputs(IRQ_LINE.0 | FIQ_LINE.0));
    cpu.run_step(&mut bus);
    // FIQ taken (its entry sets I, so the IRQ waits): LR the next instruction + 4
    assert_eq!(
        (cpu.pc(), cpu.cpsr() & psr::MODE, cpu.gpr(LR)),
        (0x1C, mode::FIQ, ENTRY + 8)
    );
    assert_eq!(cpu.cpsr() & (psr::I | psr::F), psr::I | psr::F);
    assert_eq!((cpu.counts().fiq, cpu.counts().irq), (1, 0));
    // the IRQ alone, I clear
    let mut cpu = core::<Arm7tdmiLe>();
    cpu.set_irq_inputs(IRQ_LINE);
    cpu.run_step(&mut bus);
    assert_eq!(
        (cpu.pc(), cpu.cpsr() & psr::MODE, cpu.gpr(LR)),
        (0x18, mode::IRQ, ENTRY + 8)
    );
    assert_eq!(cpu.cpsr() & psr::F, 0);
}

#[test]
fn a_prefetch_abort_takes_the_instruction_s_place() {
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[b(ENTRY, 0x0020_0000)]);
    let mut cpu = core::<Ti925tLe>();
    assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    assert_eq!(cpu.pc(), 0x0020_0000);
    assert_eq!(cpu.step(&mut bus), StepResult::PrefetchAbort);
    assert_eq!(
        (cpu.pc(), cpu.gpr(LR), cpu.cpsr() & psr::MODE),
        (0x0C, 0x0020_0004, mode::ABORT)
    );
    let a = &cpu.counts().last_abort;
    assert!(a.prefetch && a.addr == 0x0020_0000);
    assert_eq!(cpu.mmu().far(), 0, "a prefetch abort writes no fault register");
}

#[test]
fn a_data_abort_restores_the_base() {
    let mut bus = Ram::new();
    // r1 = 1 MiB − 4: `ldr r0, [r1, #4]!` reaches past the RAM
    bus.arm(
        ENTRY,
        &[
            mov(1, 1, 6),        // r1 = 0x100000
            0xE241_1004,         // sub r1, r1, #4
            mov(0, 0x55, 0),     // r0 = 0x55
            ldr_pre_wb(0, 1, 4), // ldr r0, [r1, #4]!
            0xE8B1_000D,         // ldmia r1!, {r0, r2, r3}: its second word past the RAM
            0xE8A1_000C,         // stmia r1!, {r2, r3}: its second word past the RAM
        ],
    );
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 3);
    assert_eq!(cpu.step(&mut bus), StepResult::DataAbort);
    assert_eq!(
        (cpu.gpr(0), cpu.gpr(1)),
        (0x55, RAM - 4),
        "nothing loaded, no base written back"
    );
    assert_eq!(
        (cpu.pc(), cpu.gpr(LR), cpu.cpsr() & psr::MODE),
        (0x10, ENTRY + 12 + 8, mode::ABORT)
    );
    // the bus's refusal: an external abort in the fault registers
    assert_eq!((cpu.mmu().fsr(), cpu.mmu().far()), (0x08, RAM));
    // the block transfers, from System mode again
    bus.w32(RAM - 4, 0xAAAA_0001);
    cpu.set_cpsr(mode::SYSTEM);
    cpu.set_gpr(PC, ENTRY + 16);
    cpu.set_gpr(2, 0x22);
    cpu.set_gpr(3, 0x33);
    assert_eq!(cpu.step(&mut bus), StepResult::DataAbort);
    assert_eq!(
        (cpu.gpr(0), cpu.gpr(1), cpu.gpr(2)),
        (0x55, RAM - 4, 0x22),
        "no register of the LDM loaded"
    );
    cpu.set_cpsr(mode::SYSTEM);
    cpu.set_gpr(PC, ENTRY + 20);
    assert_eq!(cpu.step(&mut bus), StepResult::DataAbort);
    assert_eq!(bus.r32(RAM - 4), 0x22, "the STM's first word stored");
    assert_eq!(cpu.gpr(1), RAM - 4, "its base not written back");
    assert_eq!(cpu.counts().dabt, 3);
}

/// The 6230 boot code's order: the table at the SDRAM's base, sixteen domains "client", the table base, then the
/// control register's MMU, alignment and ROM-protection bits. Megabyte 1 maps onto megabyte 0, which maps onto itself
/// with AP 00 (read-only under ROM protection).
#[test]
fn the_mmu_comes_on_through_mcr() {
    let mut bus = Ram::new();
    const TABLE: u32 = 0x8000;
    bus.w32(TABLE, 0b10); // megabyte 0 → 0, AP 00, domain 0
    bus.w32(TABLE + 4, (3 << 10) | 0b10); // megabyte 1 → 0, AP 11
    bus.w32(0x0004_0000, 0x1234_5678);
    bus.arm(
        ENTRY,
        &[
            mov(0, 0x55, 0),
            orr(0, 0, 0x55, 4),  // r0 = 0x55000055
            orr(0, 0, 0x55, 8),  // r0 = 0x55550055
            orr(0, 0, 0x55, 12), // r0 = 0x55555555: every domain client
            mcr(0, 3, 0, 0),     // c3 = r0
            mov(1, 2, 9),        // r1 = 0x8000
            mcr(1, 2, 0, 0),     // c2 = 0x8000
            mov(2, 0x03, 0),     // r2 = M | A
            orr(2, 2, 0x02, 12), // | R (bit 9)
            mcr(2, 1, 0, 0),     // c1: the MMU on
            mov(3, 1, 6),        // r3 = 0x100000
            orr(3, 3, 1, 7),     // r3 = 0x140000
            ldr(4, 3, 0),        // r4 = [VA 0x140000] = [PA 0x40000]
            str(4, 3, 4),        // AP 11: written
            mov(5, 1, 7),        // r5 = 0x40000 (megabyte 0)
            str(4, 5, 8),        // AP 00 with R: a permission fault
        ],
    );
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 13);
    assert!(cpu.mmu().enabled());
    assert_eq!(cpu.gpr(4), 0x1234_5678, "read through megabyte 1");
    assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    assert_eq!(bus.r32(0x0004_0004), 0x1234_5678, "written through megabyte 1");
    run_n(&mut cpu, &mut bus, 1);
    assert_eq!(cpu.step(&mut bus), StepResult::DataAbort);
    assert_eq!(cpu.mmu().fsr(), 0x0D, "a permission fault on a section, domain 0");
    assert_eq!(cpu.mmu().far(), 0x0004_0008);
    assert_eq!(bus.r32(0x0004_0008), 0, "nothing written");
    // the abort handler reads them back through CP15 (the crash record's reads)
    bus.arm(0x10, &[mrc(6, 5, 0, 0), mrc(7, 6, 0, 0)]);
    run_n(&mut cpu, &mut bus, 2);
    assert_eq!((cpu.gpr(6), cpu.gpr(7)), (0x0D, 0x0004_0008));
}

#[test]
fn a_regime_change_moves_the_fetch_window() {
    // code at VA 0x100000 + x runs from PA x while megabyte 1 maps onto megabyte 0; with the MMU off, the next fetch
    // comes from PA 0x100000 + x, which is not RAM, so a prefetch abort shows the window followed each change
    let mut bus = Ram::new();
    const TABLE: u32 = 0x8000;
    bus.w32(TABLE, (3 << 10) | 0b10);
    bus.w32(TABLE + 4, (3 << 10) | 0b10);
    let mut cpu = core::<Ti925tLe>();
    cpu.mmu_mut().set_ttb(TABLE);
    cpu.mmu_mut().set_dacr(1);
    cpu.mmu_mut().set_control(1);
    bus.arm(0x3000, &[mov(0, 0, 0), mcr(0, 1, 0, 0), mov(1, 7, 0)]);
    cpu.set_gpr(PC, 0x0010_3000);
    assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    assert_eq!(cpu.step(&mut bus), StepResult::Ran, "c1 = 0: the MMU off");
    assert_eq!(
        cpu.step(&mut bus),
        StepResult::PrefetchAbort,
        "VA 0x103008 is PA 0x103008 now"
    );
}

#[test]
fn high_vectors() {
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[mov(0, 0x02, 10), mcr(0, 1, 0, 0), SWI]); // r0 = 1 << 13: V
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 3);
    assert_eq!(cpu.pc(), 0xFFFF_0008);
}

#[test]
fn coprocessor_access_in_user_mode_is_undefined() {
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[mrc(0, 0, 0, 0)]);
    let mut cpu = core::<Ti925tLe>();
    cpu.set_cpsr(mode::USER);
    cpu.step(&mut bus);
    assert_eq!((cpu.pc(), cpu.cpsr() & psr::MODE), (0x04, mode::UNDEFINED));
    // privileged: the main id
    let mut cpu = core::<Ti925tLe>();
    cpu.step(&mut bus);
    assert_eq!(cpu.gpr(0), 0x5402_9252);
}

#[test]
fn the_wait_for_an_interrupt_gates_the_run() {
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[mcr(0, 15, 8, 0), mov(1, 1, 0)]);
    bus.arm(0x18, &[mov(2, 2, 0)]);
    let mut cpu = core::<Ti925tLe>();
    cpu.set_cpsr(mode::SYSTEM | psr::I);
    assert_eq!(cpu.run(&mut bus, Time(100)), RunExit::Gated);
    assert!(cpu.waiting());
    assert_eq!(cpu.local(), Time(100), "it idled to the limit");
    // an IRQ input ends the wait though CPSR.I masks it; the next instruction runs, the IRQ is not taken
    cpu.set_irq_inputs(IRQ_LINE);
    assert_eq!(cpu.run(&mut bus, Time(101)), RunExit::Limit);
    assert!(!cpu.waiting());
    assert_eq!((cpu.gpr(1), cpu.counts().irq), (1, 0));
}

/// A SoC's clock stop from outside (`Arm::wait_for_interrupt`) is the coprocessor's wait: gated runs that take the
/// count to each limit, and `Arm::wait_to` leaves the count where they would; an input ends it whatever the CPSR masks.
#[test]
fn a_clock_stop_from_outside_is_the_cores_wait() {
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[mov(1, 1, 0), mov(2, 2, 0)]);
    let stopped = || {
        let mut cpu = core::<Ti925tLe>();
        cpu.set_clock(ClockDomain::new(360, 19).unwrap());
        cpu.set_cpsr(mode::SYSTEM | psr::I | psr::F);
        cpu.wait_for_interrupt();
        cpu
    };
    let (mut stepped, mut jumped) = (stopped(), stopped());
    // 90 master ticks a step: four gated steps, against one jump over them
    for k in 1..=4 {
        assert_eq!(stepped.run(&mut bus, Time(90 * k)), RunExit::Gated);
    }
    jumped.wait_to(Time(360));
    assert_eq!(
        (jumped.local(), jumped.counts().steps),
        (stepped.local(), stepped.counts().steps)
    );
    assert_eq!(jumped.local(), Time(360), "19 edges of 360/19 by 360");
    assert!(jumped.waiting());
    // a running core is left as it is
    let mut running = core::<Ti925tLe>();
    running.wait_to(Time(1_000));
    assert_eq!(running.local(), Time(0));
    // an FIQ input ends the wait though CPSR.F masks it; the next instruction runs, nothing is taken
    jumped.set_irq_inputs(FIQ_LINE);
    assert_eq!(jumped.run(&mut bus, Time(360 + 19)), RunExit::Limit);
    assert!(!jumped.waiting());
    assert_eq!((jumped.gpr(1), jumped.counts().fiq), (1, 0));
}

#[test]
fn the_clock_is_a_ratio() {
    let mut bus = Ram::new();
    // b .
    bus.arm(ENTRY, &[b(ENTRY, ENTRY)]);
    let mut cpu = core::<Arm7tdmiLe>();
    // 123.5 MHz of a 2.34 GHz master: 360/19 master ticks an instruction
    cpu.set_clock(ClockDomain::new(2_340_000_000, 123_500_000).unwrap());
    assert_eq!(cpu.clock().ratio(), (360, 19));
    assert_eq!(cpu.run(&mut bus, Time(360)), RunExit::Limit);
    assert_eq!(cpu.counts().steps, 19, "19 instructions end by 360 ticks");
    assert_eq!(cpu.local(), Time(360));
    assert_eq!(cpu.run(&mut bus, Time(378)), RunExit::Limit);
    assert_eq!(cpu.counts().steps, 19, "the 20th ends at ceil(20 × 360 / 19) = 379");
    assert_eq!(cpu.run(&mut bus, Time(379)), RunExit::Limit);
    assert_eq!(cpu.counts().steps, 20);
    // a new rate takes effect from the last instruction's end
    cpu.set_clock(ClockDomain::new(2, 1).unwrap());
    assert_eq!(cpu.local(), Time(379));
    assert_eq!(cpu.run(&mut bus, Time(389)), RunExit::Limit);
    assert_eq!(cpu.counts().steps, 25);
}

#[test]
fn the_state_section_round_trips() {
    assert_eq!((SECTION.name, SECTION.version), ("arm", STATE_VERSION));
    let mut bus = Ram::new();
    const TABLE: u32 = 0x8000;
    bus.w32(TABLE, (3 << 10) | 0b10);
    // a counting loop that stores and takes an SWI each turn (its handler returns)
    bus.arm(0x08, &[0xE1B0_F00E]); // movs pc, lr
    bus.arm(
        ENTRY,
        &[
            mov(0, 0, 0),
            0xE280_0001, // add r0, r0, #1
            str(0, 1, 0x100),
            SWI,
            b(ENTRY + 16, ENTRY + 4),
        ],
    );
    let mut cpu = core::<Ti925tLe>();
    cpu.mmu_mut().set_ttb(TABLE);
    cpu.mmu_mut().set_dacr(1);
    run_n(&mut cpu, &mut bus, 37);
    let snap = save(SECTION.name, &mut cpu).unwrap();
    let ram_at = bus.ram.clone();
    run_n(&mut cpu, &mut bus, 50);
    let (regs, counts) = (cpu.regs().clone(), cpu.counts().clone());
    // a fresh core loads the section and runs the 50 instructions alike
    let mut bus2 = Ram { ram: ram_at };
    let mut cpu2 = Arm::<Ti925tLe, Ram>::new();
    load(SECTION.name, &mut cpu2, &snap).unwrap();
    assert_eq!((cpu2.mmu().ttb(), cpu2.mmu().dacr()), (TABLE, 1));
    run_n(&mut cpu2, &mut bus2, 50);
    assert_eq!((cpu2.regs(), cpu2.counts()), (&regs, &counts));
    assert_eq!(bus2.ram, bus.ram);
}

/// TI's whole-D-cache clean as the 6230's software writes it: clean, read `I_min` and `I_max`, repeat while `I_max` is
/// above `I_min` (unsigned). A clean leaves `I_max` 0 and `I_min` `0xFF0`, so the loop ends after one turn.
#[test]
fn ti_s_clean_loop_ends_at_once() {
    let mut bus = Ram::new();
    bus.arm(
        ENTRY,
        &[
            mov(2, 0x7F, 14), // r2 = 0x7F0
            mcr(2, 15, 2, 0), // I_max = 0x7F0: some lines dirty
            mov(2, 0x10, 0),
            mcr(2, 15, 3, 0), // I_min = 0x10
            mov(0, 0, 0),
            mcr(0, 7, 10, 0), // clean the D-cache   (loop:)
            mrc(0, 15, 3, 0), // r0 = I_min
            mrc(1, 15, 2, 0), // r1 = I_max
            0xE151_0000,      // cmp r1, r0
            0x8AFF_FFFA,      // bhi loop
            mov(3, 1, 0),     // after it
        ],
    );
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 11);
    assert_eq!((cpu.gpr(0), cpu.gpr(1), cpu.gpr(3)), (0xFF0, 0, 1), "one turn, then on");
    assert_eq!(cpu.counts().steps, 11);
}
