// SPDX-License-Identifier: MPL-2.0

//! The architecture core on a little-endian RAM, its aborts in the base-restored model, its regime lag, the TI915T's
//! identity.

use ngfxe_cpu_arm::arch::{SECTION, STATE_VERSION};
use ngfxe_cpu_arm::{
    Ack, Arm, Arm7tdmiLe, ArmBus, CoreVariant, Data, Endian, FIQ_LINE, FetchRegion, IRQ_LINE, LR, MmuRegisters,
    NoCaches, PC, SectionMmu, SourceBuf, StepResult, Ti915tLe, Ti925tCp15, Ti925tLe, Ti925tPagesLe, WaitStates, mode,
    psr,
};
use ngfxe_emu_core::{ClockDomain, IrqInputs, Origin, Processor, ResultCode, RunExit, RunOn, Time};
use ngfxe_emu_state::{Visit, load, save};

/// Little-endian RAM at 0, 1 MiB unless made larger (a power of two); anything past it is refused and not executable.
/// Its fetches take `fold` eighths of a cycle (the wait state `seq16`).
struct Ram {
    ram: Vec<u8>,
    fold: u8,
}

const RAM: u32 = 0x10_0000;

impl Ram {
    fn new() -> Self {
        Self::of(RAM)
    }
    fn of(bytes: u32) -> Self {
        Self {
            ram: vec![0; bytes as usize],
            fold: 0,
        }
    }
    fn size(&self) -> u32 {
        self.ram.len() as u32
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
        (pa.checked_add(n)? <= self.size()).then(|| {
            let a = pa as usize;
            (0..n as usize).fold(0u32, |v, k| v | (u32::from(self.ram[a + k]) << (8 * k)))
        })
    }
    fn put(&mut self, pa: u32, n: u32, v: u32) -> bool {
        if pa.checked_add(n).is_none_or(|e| e > self.size()) {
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
        (pa < self.size()).then_some(FetchRegion {
            base: 0,
            mask: self.size() - 1,
            id: 0,
            waits: WaitStates {
                seq16: self.fold,
                ..WaitStates::ZERO
            },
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
const fn bx(rm: u32) -> u32 {
    0xE12F_FF10 | rm
}
const SWI: u32 = 0xEF00_0001;
const BKPT: u32 = 0xE120_0070;
const ENTRY: u32 = 0x1000;

fn run_n<V: CoreVariant>(cpu: &mut Arm<V, Ram>, bus: &mut Ram, n: usize) -> StepResult {
    let mut r = StepResult::Ran;
    for _ in 0..n {
        r = cpu.step(bus);
    }
    r
}

/// A core at `ENTRY` in System mode with interrupts enabled.
fn core<V: CoreVariant>() -> Arm<V, Ram> {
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

/// What `STMIA r2!, {r1, r2}` stores of r2, 0x2000 before it, in ARM or Thumb state: a base written back that is not
/// the list's lowest register.
fn stored_base<V: CoreVariant>(thumb: bool) -> u32 {
    let mut bus = Ram::new();
    let mut cpu = core::<V>();
    if thumb {
        bus.thumb(ENTRY, &[0xC206]);
        cpu.set_cpsr(mode::SYSTEM | psr::T);
    } else {
        bus.arm(ENTRY, &[0xE8A2_0006]);
    }
    cpu.set_gpr(1, 0x11);
    cpu.set_gpr(2, 0x2000);
    assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    assert_eq!((bus.r32(0x2000), cpu.gpr(2)), (0x11, 0x2008), "Thumb: {thumb}");
    bus.r32(0x2004)
}

/// The variant's rule for it ([`CoreVariant::STORES_OLD_BASE`]): as it stood on the OMAP1510's TI925T, measured in ARM
/// state \[C:hw\], as moved on every other.
#[test]
fn a_store_multiple_stores_its_base_by_the_variant_s_rule() {
    for thumb in [false, true] {
        assert_eq!(stored_base::<Ti925tPagesLe>(thumb), 0x2000, "Thumb: {thumb}");
        assert_eq!(stored_base::<Ti925tLe>(thumb), 0x2008, "Thumb: {thumb}");
        assert_eq!(stored_base::<Ti915tLe>(thumb), 0x2008, "Thumb: {thumb}");
        assert_eq!(stored_base::<Arm7tdmiLe>(thumb), 0x2008, "Thumb: {thumb}");
    }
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

/// An ARM-state `BX` to an address with bit 1 set runs the word below: ARMv4T leaves it UNPREDICTABLE and a pre-v6
/// core takes it so. A Thumb `bx pc` at a halfword address (r15 reads + 4, bit 1 set) lands there too, which WD2
/// software relies on \[R\].
#[test]
fn an_arm_state_bx_ignores_bit_1() {
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[mov(0, 2, 10), orr(0, 0, 2, 0), bx(0)]); // r0 = 0x2002
    // the marker at 0x2000; a word read at 0x2002 would be the halves of two instructions
    bus.arm(0x2000, &[mov(1, 0x11, 0), mov(1, 0x22, 0)]);
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 3);
    assert_eq!((cpu.pc(), cpu.is_thumb()), (0x2000, false));
    assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    assert_eq!((cpu.gpr(1), cpu.pc()), (0x11, 0x2004));
    // Thumb's `bx pc` at 0x3002: r15 reads 0x3006, so ARM state at 0x3004
    bus.thumb(0x3002, &[0x4778]);
    bus.arm(0x3004, &[mov(2, 0x33, 0)]);
    cpu.set_cpsr(mode::SYSTEM | psr::T);
    cpu.set_gpr(PC, 0x3002);
    assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    assert_eq!((cpu.pc(), cpu.is_thumb()), (0x3004, false));
    assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    assert_eq!(cpu.gpr(2), 0x33);
}

/// `MSR` of the flags with bit 27 (ARMv5TE's Q) set, as the 7610's EUser makes one (a descriptor's type and length
/// laid into the flags, `0x50389A20`): the TI915T and the OMAP1510's TI925T keep ARMv4T's bits alone, in the CPSR and
/// in the SPSR; every other variant, the 6230's TI925T among them, keeps every bit of the field, as before.
#[test]
fn the_ti915t_s_msr_keeps_armv4t_s_bits() {
    assert_eq!(msr_q::<Ti915tLe>(), (0x2000_0000 | mode::SUPERVISOR, 0x2000_0000));
    assert_eq!(msr_q::<Ti925tPagesLe>(), (0x2000_0000 | mode::SUPERVISOR, 0x2000_0000));
    assert_eq!(msr_q::<Ti925tLe>(), (0x2800_0000 | mode::SUPERVISOR, 0x2800_0000));
    assert_eq!(Ti915tLe::PSR_BITS, ngfxe_cpu_arm::PSR_ARMV4T);
    assert_eq!((Ti925tLe::PSR_BITS, Arm7tdmiLe::PSR_BITS), (u32::MAX, u32::MAX));
}

/// The CPSR and SPSR after `mov r3, #0x28000000; msr cpsr_f, r3; msr spsr_f, r3` in Supervisor mode on `V`.
fn msr_q<V: CoreVariant>() -> (u32, u32) {
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[mov(3, 0x28, 4), 0xE128_F003, 0xE168_F003]);
    let mut cpu = core::<V>();
    cpu.set_cpsr(mode::SUPERVISOR);
    run_n(&mut cpu, &mut bus, 3);
    (cpu.cpsr(), cpu.regs().spsr)
}

/// The table base the regime lag's tests use.
const TTB: u32 = 0x8000;

/// The TI925T with the regime lag of its ARM9TDMI pipeline, as a die whose software relies on it states it.
struct Ti925tLag;

impl CoreVariant for Ti925tLag {
    const ENDIAN: Endian = Endian::Little;
    const REGIME_LAG: u8 = 2;
    type Mmu = SectionMmu;
    type Cp15 = Ti925tCp15;
    type Caches = NoCaches;
}

/// `bytes` of RAM with a table at [`TTB`] that maps megabytes 0 and 1 onto megabyte 0 (AP 11, domain 0), every other
/// megabyte a fault entry.
fn tabled(bytes: u32) -> Ram {
    let mut bus = Ram::of(bytes);
    bus.w32(TTB, (3 << 10) | 0b10);
    bus.w32(TTB + 4, (3 << 10) | 0b10);
    bus
}

/// A core at `pc` in System mode with the table at [`TTB`] (domain 0 a client), its MMU on or off.
fn mapped<V: CoreVariant<Mmu: MmuRegisters>>(pc: u32, on: bool) -> Arm<V, Ram> {
    let mut cpu = core::<V>();
    cpu.mmu_mut().set_ttb(TTB);
    cpu.mmu_mut().set_dacr(1);
    if on {
        cpu.mmu_mut().set_control(1);
    }
    cpu.set_gpr(PC, pc);
    cpu
}

/// Code at VA 0x103000 that turns the MMU on and off again: run flat from PA 0x103000 and, translated, from PA 0x3000.
/// The three instructions after each switch lie at both physical places, `mov rN, #1` where the old translation reads
/// them and `mov rN, #2` where the new one does: r1–r3 after the MMU comes on, r4–r6 after it goes off.
fn switching() -> Ram {
    let mut bus = tabled(2 * RAM);
    let (flat, translated) = (0x10_3000, 0x3000);
    bus.arm(
        flat,
        &[mov(0, 1, 0), mcr(0, 1, 0, 0), mov(1, 1, 0), mov(2, 1, 0), mov(3, 1, 0)],
    );
    bus.arm(
        translated + 8,
        &[mov(1, 2, 0), mov(2, 2, 0), mov(3, 2, 0), mov(0, 0, 0), mcr(0, 1, 0, 0)],
    );
    bus.arm(translated + 0x1C, &[mov(4, 1, 0), mov(5, 1, 0), mov(6, 1, 0)]);
    bus.arm(flat + 0x1C, &[mov(4, 2, 0), mov(5, 2, 0), mov(6, 2, 0)]);
    bus
}

/// The MMU switched off from the end of megabyte 1 (onto megabyte 0): the next two instructions are the last word of
/// megabyte 1 and the first of megabyte 2, a fault entry in the old table and flat RAM in the new mapping.
fn crossing<V: CoreVariant<Mmu: MmuRegisters>>() -> (Arm<V, Ram>, Ram) {
    let mut bus = tabled(4 * RAM);
    bus.arm(0x0F_FFF4, &[mov(0, 0, 0), mcr(0, 1, 0, 0), mov(1, 1, 0)]);
    bus.arm(0x1F_FFFC, &[mov(1, 2, 0), mov(2, 2, 0)]);
    (mapped::<V>(0x1F_FFF4, true), bus)
}

/// A regime lag of 2, the ARM9TDMI's: the two instructions after a control write that switches the MMU run as fetched
/// under the old translation and the third under the new, the MMU coming on and going off alike. Each regime lag test
/// runs on the TI925T with the lag stated ([`Ti925tLag`]) and on the two variants that state it: the TI915T
/// ([`Ti915tLe`]) and the OMAP1510's TI925T ([`Ti925tPagesLe`]).
#[test]
fn a_regime_lag_runs_the_next_two_under_the_old_translation() {
    runs_the_next_two_under_the_old_translation::<Ti925tLag>();
    runs_the_next_two_under_the_old_translation::<Ti915tLe>();
    runs_the_next_two_under_the_old_translation::<Ti925tPagesLe>();
}

fn runs_the_next_two_under_the_old_translation<V: CoreVariant<Mmu: MmuRegisters>>() {
    let mut bus = switching();
    let mut cpu = mapped::<V>(0x10_3000, false);
    for _ in 0..10 {
        assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    }
    let r: Vec<u32> = (1..=6).map(|i| cpu.gpr(i)).collect();
    assert_eq!(r, [1, 1, 2, 1, 1, 2]);
    assert_eq!((cpu.pc(), cpu.mmu().enabled()), (0x10_3028, false));
}

/// Without a regime lag (every variant the phones run, TIKU's included) the fetch after the switch takes the new
/// translation: the same program reads the new place throughout, as `a_regime_change_moves_the_fetch_window` shows
/// with an abort.
#[test]
fn without_a_regime_lag_the_next_fetch_takes_the_new_translation() {
    let mut bus = switching();
    let mut cpu = mapped::<Ti925tLe>(0x10_3000, false);
    for _ in 0..10 {
        assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    }
    let r: Vec<u32> = (1..=6).map(|i| cpu.gpr(i)).collect();
    assert_eq!(r, [2, 2, 2, 2, 2, 2]);
    assert_eq!((cpu.pc(), cpu.mmu().enabled()), (0x10_3028, false));
}

/// A taken branch or an exception among the instructions a regime lag keeps ends it: the pipeline refills under the
/// new translation.
#[test]
fn a_branch_or_an_exception_ends_the_regime_lag() {
    a_branch_or_an_exception_ends_it::<Ti925tLag>();
    a_branch_or_an_exception_ends_it::<Ti915tLe>();
    a_branch_or_an_exception_ends_it::<Ti925tPagesLe>();
}

fn a_branch_or_an_exception_ends_it<V: CoreVariant<Mmu: MmuRegisters>>() {
    // the MMU comes on; the first instruction after it, as fetched before, branches to the second, which is fetched
    // again under the new translation
    let mut bus = tabled(2 * RAM);
    bus.arm(
        0x10_3000,
        &[mov(0, 1, 0), mcr(0, 1, 0, 0), b(0x10_3008, 0x10_300C), mov(2, 1, 0)],
    );
    bus.arm(0x3008, &[mov(1, 2, 0), mov(2, 2, 0)]);
    let mut cpu = mapped::<V>(0x10_3000, false);
    run_n(&mut cpu, &mut bus, 4);
    assert_eq!((cpu.gpr(1), cpu.gpr(2), cpu.pc()), (0, 2, 0x10_3010));
    // an interrupt right after the switch, whose vector is the very next address: only the exception's own rule tells
    // the word kept (PA 0x18) from the vector under the new translation (megabyte 0 onto megabyte 1: PA 0x100018)
    let mut bus = Ram::of(2 * RAM);
    bus.w32(TTB, (1 << 20) | (3 << 10) | 0b10);
    bus.arm(0x10, &[mov(0, 1, 0), mcr(0, 1, 0, 0), mov(1, 1, 0)]);
    bus.arm(0x10_0018, &[mov(1, 2, 0)]);
    let mut cpu = mapped::<V>(0x10, false);
    run_n(&mut cpu, &mut bus, 2);
    assert_eq!(cpu.deliver(IRQ_LINE), (false, true));
    assert_eq!(cpu.step(&mut bus), StepResult::Ran);
    assert_eq!((cpu.gpr(1), cpu.cpsr() & psr::MODE, cpu.gpr(LR)), (2, mode::IRQ, 0x1C));
}

/// A second control write among the instructions a regime lag keeps keeps what is still kept and fetches the rest
/// under the translation between the two: three instructions in a row under three translations.
#[test]
fn a_control_write_among_the_kept_instructions_keeps_them() {
    a_control_write_among_them_keeps_them::<Ti925tLag>();
    a_control_write_among_them_keeps_them::<Ti915tLe>();
    a_control_write_among_them_keeps_them::<Ti925tPagesLe>();
}

fn a_control_write_among_them_keeps_them<V: CoreVariant<Mmu: MmuRegisters>>() {
    // flat words write 1 and translated ones 2; the MMU comes on, then goes off by the instruction kept after it
    // (r1 = 0)
    let mut bus = tabled(2 * RAM);
    bus.arm(
        0x10_3000,
        &[
            mov(0, 1, 0),
            mcr(0, 1, 0, 0),
            mcr(1, 1, 0, 0),
            mov(2, 1, 0),
            mov(3, 1, 0),
            mov(4, 1, 0),
        ],
    );
    bus.arm(0x300C, &[mov(2, 2, 0), mov(3, 2, 0), mov(4, 2, 0)]);
    let mut cpu = mapped::<V>(0x10_3000, false);
    run_n(&mut cpu, &mut bus, 6);
    // r2 as fetched before both writes, r3 between them, r4 after both
    assert_eq!(
        (cpu.gpr(2), cpu.gpr(3), cpu.gpr(4), cpu.mmu().enabled()),
        (1, 2, 1, false)
    );
}

/// The instructions a regime lag keeps were fetched under the old translation wherever they lie, past a section's end
/// too: there the old table refuses what the new mapping would run, and the prefetch abort is taken in that
/// instruction's place.
#[test]
fn a_regime_lag_fetches_past_a_section_under_the_old_translation() {
    fetches_past_a_section_under_the_old_translation::<Ti925tLag>();
    fetches_past_a_section_under_the_old_translation::<Ti915tLe>();
    fetches_past_a_section_under_the_old_translation::<Ti925tPagesLe>();
    // without the lag both come from the flat RAM
    let (mut cpu, mut bus) = crossing::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 4);
    assert_eq!((cpu.gpr(1), cpu.gpr(2), cpu.counts().pabt), (2, 2, 0));
}

fn fetches_past_a_section_under_the_old_translation<V: CoreVariant<Mmu: MmuRegisters>>() {
    let (mut cpu, mut bus) = crossing::<V>();
    run_n(&mut cpu, &mut bus, 3);
    assert_eq!(
        cpu.gpr(1),
        1,
        "the last word of megabyte 1, as fetched before the switch"
    );
    assert_eq!(
        cpu.step(&mut bus),
        StepResult::PrefetchAbort,
        "megabyte 2 in the old table"
    );
    assert_eq!(
        (cpu.pc(), cpu.gpr(LR), cpu.cpsr() & psr::MODE),
        (0x0C, 0x20_0004, mode::ABORT)
    );
    let a = &cpu.counts().last_abort;
    assert!(a.prefetch && a.addr == 0x20_0000);
}

/// The lag is a control write's: a table base write, which moves the translation too, reaches the next fetch at once,
/// as every other write does \[U: the pipeline holds two instructions then as well; no software is known to rely on
/// it\].
#[test]
fn a_table_base_write_reaches_the_next_fetch_with_a_regime_lag_too() {
    a_table_base_write_reaches_the_next_fetch::<Ti925tLag>();
    a_table_base_write_reaches_the_next_fetch::<Ti915tLe>();
    a_table_base_write_reaches_the_next_fetch::<Ti925tPagesLe>();
}

fn a_table_base_write_reaches_the_next_fetch<V: CoreVariant<Mmu: MmuRegisters>>() {
    // the table at 0x8000 runs megabyte 1 from megabyte 0; the one at 0xC000 maps it onto itself
    let mut bus = tabled(2 * RAM);
    bus.w32(0xC000, (3 << 10) | 0b10);
    bus.w32(0xC004, (1 << 20) | (3 << 10) | 0b10);
    bus.arm(0x3000, &[mov(0, 3, 9), mcr(0, 2, 0, 0), mov(1, 1, 0)]); // r0 = 0xC000; c2 = r0
    bus.arm(0x10_3008, &[mov(1, 2, 0)]);
    let mut cpu = mapped::<V>(0x10_3000, true);
    run_n(&mut cpu, &mut bus, 3);
    assert_eq!((cpu.gpr(1), cpu.mmu().ttb()), (2, 0xC000));
}

/// What a regime lag keeps is in the section: a core loaded between the switch and the instructions kept runs them as
/// the saved one does, a fetch the old translation refused included. Loading refuses more kept than the lag, and a
/// kind no fetch's.
#[test]
fn the_state_section_holds_what_the_regime_lag_keeps() {
    the_section_holds_what_it_keeps::<Ti925tLag>();
    the_section_holds_what_it_keeps::<Ti915tLe>();
    the_section_holds_what_it_keeps::<Ti925tPagesLe>();
}

fn the_section_holds_what_it_keeps<V: CoreVariant<Mmu: MmuRegisters + Visit>>()
where
    V::Cp15: Visit,
{
    let (mut cpu, mut bus) = crossing::<V>();
    run_n(&mut cpu, &mut bus, 2);
    let snap = save(SECTION.name, &mut cpu).unwrap();
    let ram_at = bus.ram.clone();
    let ran: Vec<StepResult> = (0..3).map(|_| cpu.step(&mut bus)).collect();
    assert_eq!(ran, [StepResult::Ran, StepResult::PrefetchAbort, StepResult::Ran]);
    let mut bus2 = Ram { ram: ram_at, fold: 0 };
    let mut cpu2 = Arm::<V, Ram>::new();
    load(SECTION.name, &mut cpu2, &snap).unwrap();
    let ran2: Vec<StepResult> = (0..3).map(|_| cpu2.step(&mut bus2)).collect();
    assert_eq!(ran2, ran);
    assert_eq!((cpu2.regs(), cpu2.counts()), (cpu.regs(), cpu.counts()));
    // what is kept ends the section: its count and next address, then each fetch's kind and value
    let kept = snap.len() - (1 + 4 + 2 * (1 + 4));
    let mut bad = snap.clone();
    bad[kept] = 3;
    assert_eq!(
        load(SECTION.name, &mut cpu2, &bad).unwrap_err().code,
        ResultCode::ErrFormat
    );
    let mut bad = snap;
    bad[kept + 5] = 7;
    assert_eq!(
        load(SECTION.name, &mut cpu2, &bad).unwrap_err().code,
        ResultCode::ErrFormat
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
    assert_eq!(jumped.local(), Time(360), "152 eighths of 360/19 by 360: 19 cycles");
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

/// The clock is a ratio and the count its eighths: at 123.5 MHz of a 2.34 GHz master a cycle is 360/19 ticks and an
/// eighth 45/19. An instruction runs if its first eighth ends by the limit, so a run stops at the first instruction
/// boundary at or past the limit's count.
#[test]
fn the_clock_is_a_ratio() {
    let mut bus = Ram::new();
    // nineteen MOVs (a cycle each), then b . (three)
    let at = ENTRY + 4 * 19;
    let mut code = vec![mov(1, 1, 0); 19];
    code.push(b(at, at));
    bus.arm(ENTRY, &code);
    let mut cpu = core::<Ti925tLe>();
    cpu.set_clock(ClockDomain::new(2_340_000_000, 123_500_000).unwrap());
    assert_eq!(cpu.clock().ratio(), (360, 19));
    assert_eq!(cpu.run(&mut bus, Time(360)), RunExit::Limit);
    assert_eq!(
        (cpu.counts().steps, cpu.count()),
        (19, 152),
        "360 ticks are 152 eighths: 19 cycles"
    );
    assert_eq!(cpu.local(), Time(360));
    // the branch's first eighth ends at ceil(153 × 45 / 19) = 363: a run to 362 runs nothing, one to 363 runs it whole
    assert_eq!(cpu.run(&mut bus, Time(362)), RunExit::Limit);
    assert_eq!(cpu.counts().steps, 19);
    assert_eq!(cpu.run(&mut bus, Time(363)), RunExit::Limit);
    assert_eq!((cpu.counts().steps, cpu.count()), (20, 176));
    // the next starts at 176; its first eighth ends at ceil(177 × 45 / 19) = 420
    assert_eq!(cpu.run(&mut bus, Time(419)), RunExit::Limit);
    assert_eq!(cpu.counts().steps, 20);
    assert_eq!(cpu.local(), Time(417), "ceil(176 × 45 / 19)");
    // a new rate takes effect from the last instruction's end: two ticks a cycle, b . six
    cpu.set_clock(ClockDomain::new(2, 1).unwrap());
    assert_eq!((cpu.local(), cpu.count()), (Time(417), 0));
    assert_eq!(cpu.run(&mut bus, Time(417 + 12)), RunExit::Limit);
    assert_eq!((cpu.counts().steps, cpu.count()), (22, 48));
    // a rate set with the origin kept: the count goes on in the new unit
    cpu.set_rate(ClockDomain::new(4, 1).unwrap());
    assert_eq!((cpu.local(), cpu.count()), (Time(417 + 24), 48));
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
    let mut bus2 = Ram { ram: ram_at, fold: 0 };
    let mut cpu2 = Arm::<Ti925tLe, Ram>::new();
    load(SECTION.name, &mut cpu2, &snap).unwrap();
    assert_eq!((cpu2.mmu().ttb(), cpu2.mmu().dacr()), (TABLE, 1));
    run_n(&mut cpu2, &mut bus2, 50);
    assert_eq!((cpu2.regs(), cpu2.counts()), (&regs, &counts));
    assert_eq!(bus2.ram, bus.ram);
}

/// The TI925T's section byte for byte as it was saved before the regime lag existed, after a program that reaches every
/// part of it (the MMU on through c3, c2 and c1, a c15 write, a data abort): a variant without a lag saves nothing
/// more, so TIKU's saved states read and write as before.
#[test]
fn a_variant_without_a_regime_lag_saves_its_section_as_before() {
    let mut bus = Ram::new();
    bus.w32(TTB, (3 << 10) | 0b10); // megabyte 0 onto itself, AP 11; megabyte 2 a fault entry
    bus.arm(
        ENTRY,
        &[
            mov(0, 1, 0),
            mcr(0, 3, 0, 0), // domain 0 a client
            mov(1, 2, 9),    // r1 = 0x8000
            mcr(1, 2, 0, 0), // the table base
            mov(2, 1, 0),
            mcr(2, 1, 0, 0),  // c1 = M: the MMU on
            mcr(1, 15, 4, 0), // the thread id
            mov(3, 2, 6),     // r3 = 0x200000
            ldr(4, 3, 0),     // megabyte 2: a translation fault
        ],
    );
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 8);
    assert_eq!(cpu.step(&mut bus), StepResult::DataAbort);
    let snap = save(SECTION.name, &mut cpu).unwrap();
    assert_eq!(
        (snap.len(), ngfxe_digest::sha256_hex(&snap).to_string()),
        (
            470,
            "d076bda79bf11dc0092da3a3bd203bab95134cd22cb9921c97752a0f51b21ec1".to_string()
        )
    );
}

/// The TI915T saves the TI925T's section, then its TLB lockdown, then what its regime lag keeps: TI's CP15 holds the
/// same registers whatever the die and the page MMU the section MMU's, the program leaves the lockdown at its reset
/// value (two words of zero), and the data abort that ends it has refilled the pipeline, so nothing is kept (count 0,
/// address 0, two empty fetches). The program is the one whose TI925T section is pinned above.
#[test]
fn the_ti915t_saves_the_ti925t_s_section_then_its_lockdown_and_what_its_lag_keeps() {
    fn section<V: CoreVariant<Mmu: Visit>>() -> Vec<u8>
    where
        V::Cp15: Visit,
    {
        let mut bus = Ram::new();
        bus.w32(TTB, (3 << 10) | 0b10);
        bus.arm(
            ENTRY,
            &[
                mov(0, 1, 0),
                mcr(0, 3, 0, 0),
                mov(1, 2, 9),
                mcr(1, 2, 0, 0),
                mov(2, 1, 0),
                mcr(2, 1, 0, 0),
                mcr(1, 15, 4, 0),
                mov(3, 2, 6),
                ldr(4, 3, 0),
            ],
        );
        let mut cpu = core::<V>();
        run_n(&mut cpu, &mut bus, 8);
        assert_eq!(cpu.step(&mut bus), StepResult::DataAbort);
        save(SECTION.name, &mut cpu).unwrap()
    }
    let (ti925t, ti915t) = (section::<Ti925tLe>(), section::<Ti915tLe>());
    assert_eq!(ti925t.len(), 470);
    assert_eq!(ti915t.len(), ti925t.len() + 2 * 4 + 1 + 4 + 2 * (1 + 4));
    assert_eq!(ti915t[..ti925t.len()], ti925t[..]);
    assert!(
        ti915t[ti925t.len()..].iter().all(|b| *b == 0),
        "the lockdown at reset, nothing kept"
    );
}

/// The TI915T's TLB lockdown, written by `MCR` and read back by `MRC` (each TLB its own), is in its section: a core
/// loaded from it reads the same.
#[test]
fn the_ti915t_s_tlb_lockdown_is_in_its_section() {
    let mut bus = Ram::new();
    bus.arm(
        ENTRY,
        &[
            mov(0, 0x0E, 4),  // r0 = 0x0E000000
            orr(0, 0, 3, 6),  // r0 = 0x0E300000: base 3, victim 0x23
            mcr(0, 10, 0, 0), // the data TLB's
            mov(1, 0x3D, 6),  // r1 = 0x03D00000: victim 0x3D
            mcr(1, 10, 0, 1), // the instruction TLB's
            mrc(2, 10, 0, 0),
            mrc(3, 10, 0, 1),
        ],
    );
    let mut cpu = core::<Ti915tLe>();
    run_n(&mut cpu, &mut bus, 7);
    assert_eq!((cpu.gpr(2), cpu.gpr(3)), (0x0E30_0000, 0x03D0_0000));
    let snap = save(SECTION.name, &mut cpu).unwrap();
    let mut cpu2 = Arm::<Ti915tLe, Ram>::new();
    load(SECTION.name, &mut cpu2, &snap).unwrap();
    assert_eq!(cpu2.cp15().tlb_lockdown(), [0x0E30_0000, 0x03D0_0000]);
    // the TI925T's model reads both as zero
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 7);
    assert_eq!((cpu.gpr(2), cpu.gpr(3)), (0, 0));
}

/// The TI915T answers its own identity, read on a retail RH-51: the main id `0x54029152` (TI, ARMv4T, part `0x915`,
/// revision 2) and the cache type `0x05109149` \[C:hw\]. The configuration's OS-type bit, which turns the TI925T's
/// main id into that one (QEMU's reading \[S\]), is kept and read back, and the main id stays the die's own.
#[test]
fn an_mrc_on_the_ti915t_reads_its_own_identity() {
    let mut bus = Ram::new();
    bus.arm(
        ENTRY,
        &[
            mrc(0, 0, 0, 0),  // the main id
            mrc(1, 0, 0, 1),  // the cache type
            mov(2, 0x20, 0),  // the OS-type bit
            mcr(2, 15, 1, 0), // into the configuration
            mrc(3, 0, 0, 0),  // the main id again
            mrc(4, 15, 1, 0), // the configuration
        ],
    );
    let mut cpu = core::<Ti915tLe>();
    run_n(&mut cpu, &mut bus, 6);
    let r: Vec<u32> = (0..=4).map(|i| cpu.gpr(i)).collect();
    assert_eq!(r, [0x5402_9152, 0x0510_9149, 0x20, 0x5402_9152, 0x20]);
    // the TI925T answers its own until the bit is set, then the TI915T's; the same caches
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 6);
    let r: Vec<u32> = (0..=4).map(|i| cpu.gpr(i)).collect();
    assert_eq!(r, [0x5402_9252, 0x0510_9149, 0x20, 0x5402_9152, 0x20]);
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

/// A mark set again is the core as the instructions up to it left it, both counts with it: ordinary instructions moved no
/// event.
#[test]
fn a_mark_set_again_is_the_core_as_it_was() {
    let mut bus = Ram::new();
    bus.arm(
        ENTRY,
        &[
            mov(0, 5, 0),
            mov(1, 0x80, 12), // r1 = 0x8000
            0xE290_0001,      // adds r0, r0, #1   (loop:)
            str(0, 1, 0),
            ldr(2, 1, 0),
            0xE128_F002, // msr cpsr_f, r2: the flags only
            b(ENTRY + 24, ENTRY + 8),
        ],
    );
    let (mut a, mut b) = (core::<Ti925tLe>(), core::<Ti925tLe>());
    let mut ba = Ram {
        ram: bus.ram.clone(),
        fold: bus.fold,
    };
    run_n(&mut a, &mut ba, 3);
    run_n(&mut b, &mut bus, 3);
    let (m, e) = (b.mark(), b.events());
    run_n(&mut b, &mut bus, 11);
    assert_eq!(b.events(), e, "plain instructions move no event");
    assert_ne!(b.mark(), m);
    b.set_mark(&m);
    assert_eq!((a.regs(), a.counts(), a.count()), (b.regs(), b.counts(), b.count()));
    assert_eq!(b.mark(), m);
}

/// The events move with what a mark does not hold: an exception, a mode change, a coprocessor write (the MMU's regime
/// with it), a wait. A coprocessor read moves none.
#[test]
fn the_events_move_with_what_a_mark_does_not_hold() {
    let mut bus = Ram::new();
    bus.arm(
        ENTRY,
        &[
            mrc(3, 1, 0, 0), // the control register: nothing moves
            mov(0, 1, 0),    // r0 = 1
            mcr(0, 3, 0, 0), // the domains: a write, a new regime
            0xE321_F0D2,     // msr cpsr_c, #0xD2: IRQ mode, I and F set
            SWI,             // an exception
        ],
    );
    let mut cpu = core::<Ti925tLe>();
    let e0 = cpu.events();
    run_n(&mut cpu, &mut bus, 2);
    assert_eq!(cpu.events(), e0);
    run_n(&mut cpu, &mut bus, 1);
    let e1 = cpu.events();
    assert_eq!((e1.cp_writes, e1.regime != e0.regime), (e0.cp_writes + 1, true));
    run_n(&mut cpu, &mut bus, 1);
    let e2 = cpu.events();
    assert_eq!((e2.bank_mode, e2.exceptions), (mode::IRQ, e1.exceptions));
    run_n(&mut cpu, &mut bus, 1);
    assert_eq!(cpu.events().exceptions[1], e2.exceptions[1] + 1, "the SWI counted");
    // the wait: a write of c15, c8
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[mcr(0, 15, 8, 0)]);
    let mut cpu = core::<Ti925tLe>();
    let e0 = cpu.events();
    run_n(&mut cpu, &mut bus, 1);
    let e = cpu.events();
    assert!(e.waiting && e.cp_writes == e0.cp_writes + 1 && e.regime == e0.regime);
}

/// The core after `n` interpreted instructions from now, its mark and the counts.
fn stepped(cpu: &Arm<Ti925tLe, Ram>, bus: &Ram, n: u64) -> ngfxe_cpu_arm::arch::ArchMark {
    let mut c = Arm::<Ti925tLe, Ram>::new();
    c.reset(ENTRY);
    c.set_cpsr(cpu.cpsr());
    c.regs_mut().r = cpu.regs().r;
    let mut b = Ram {
        ram: bus.ram.clone(),
        fold: bus.fold,
    };
    let base = cpu.mark();
    for _ in 0..n {
        c.run_step(&mut b);
    }
    let mut m = c.mark();
    m.steps = base.steps + c.counts().steps;
    m.since = base.since + c.count();
    m.fold = base.fold + c.census().fold;
    m
}

/// The counts since the head at each of the first `n` instruction boundaries from it (the head's 0 first), stepped.
fn counts_stepped(cpu: &Arm<Ti925tLe, Ram>, bus: &Ram, n: u64) -> Vec<u64> {
    let mut c = Arm::<Ti925tLe, Ram>::new();
    c.reset(ENTRY);
    c.set_cpsr(cpu.cpsr());
    c.regs_mut().r = cpu.regs().r;
    let mut b = Ram {
        ram: bus.ram.clone(),
        fold: bus.fold,
    };
    let mut out = vec![0];
    for _ in 0..n {
        c.run_step(&mut b);
        out.push(c.count());
    }
    out
}

/// A counting loop's closed form against the interpreter, ARM and Thumb, every condition it takes, from memory with no
/// fold and with one: each instruction of a short loop and each count's boundary, and for one too long to step, the
/// last two from a head the arithmetic says it passes. The loops of 0, 1 and 2^32 − 1 turns back.
#[test]
fn a_counting_loop_in_closed_form_is_the_interpreter_s() {
    const CONDS: [u32; 6] = [0x2, 0x8, 0x1, 0xA, 0xC, 0x5];
    let xs = [0u32, 1, 2, 3, 7, 0x7FFF_FFFF, 0x8000_0000, 0x8000_0001, 0xFFFF_FFFF];
    let mut taken = 0;
    for (thumb, fold) in [(false, 0u8), (true, 0), (false, 6), (true, 6)] {
        for &cond in &CONDS {
            for k in [1u32, 3, 7] {
                for &x0 in &xs {
                    let mut bus = Ram::new();
                    bus.fold = fold;
                    let rd = 4;
                    if thumb {
                        // SUB r4, #k; Bcc back; MOV r5, #1
                        bus.thumb(
                            ENTRY,
                            &[(0x3800 | rd << 8 | k) as u16, (0xD0FD | cond << 8) as u16, 0x2501],
                        );
                    } else {
                        // SUBS r4, r4, #k; Bcc back; MOV r5, #1
                        bus.arm(ENTRY, &[0xE254_4000 | k, cond << 28 | 0x0AFF_FFFD, mov(5, 1, 0)]);
                    }
                    let mut cpu = core::<Ti925tLe>();
                    if thumb {
                        cpu.set_cpsr(cpu.cpsr() | psr::T);
                    }
                    cpu.set_gpr(rd as usize, x0);
                    let Some(l) = cpu.count_loop(&mut bus) else {
                        // only a loop that never ends: NE from a start no multiple of k reaches
                        assert_eq!(cond, 0x1, "x0 {x0:#x} k {k}");
                        continue;
                    };
                    taken += 1;
                    let n = l.insns();
                    // the ARM9TDMI's: a decrement a cycle, a branch three taken and one falling through, each with
                    // the fold
                    let f = u64::from(fold);
                    assert_eq!(l.cost(), [8 + f, 24 + f, 8 + f]);
                    // a run to a count stops at the first boundary at or past it, or at the exit
                    let count_at = |m: u64| l.mark_after(m).since - l.base().since;
                    let end = count_at(n);
                    let near = [0, 1, 7, 8, 9, 8 + f, 9 + f, 32 + 2 * f, 33 + 2 * f];
                    for d in near.into_iter().chain([end.saturating_sub(1), end, end + 1]) {
                        let m = l.boundary(d);
                        assert!(
                            m <= n && (m == n || count_at(m) >= d),
                            "x0 {x0:#x} k {k} cond {cond:#x} d {d}"
                        );
                        assert!(
                            m == 0 || count_at(m - 1) < d,
                            "x0 {x0:#x} k {k} cond {cond:#x} d {d}: {m} not the first"
                        );
                    }
                    if n <= 64 {
                        // every count's boundary as the interpreter's own: the first at or past it
                        let counts = counts_stepped(&cpu, &bus, n);
                        for d in 0..=counts[n as usize] + 1 {
                            let want = counts.iter().position(|&c| c >= d).map_or(n, |m| m as u64);
                            assert_eq!(l.boundary(d), want, "x0 {x0:#x} k {k} cond {cond:#x} d {d}");
                        }
                        for m in 0..=n {
                            assert_eq!(
                                l.mark_after(m),
                                stepped(&cpu, &bus, m),
                                "x0 {x0:#x} k {k} cond {cond:#x} m {m}"
                            );
                        }
                        // past the exit: the next instruction is the one after the branch
                        let mut c = core::<Ti925tLe>();
                        c.set_mark(&l.mark_after(n));
                        c.run_step(&mut bus);
                        assert_eq!(c.gpr(5), 1);
                        continue;
                    }
                    // too long to step: the last two instructions of iteration j, from the head the closed form gives
                    for j in [1, 2, l.iterations() / 2, l.iterations() - 1, l.iterations()] {
                        let at = l.mark_after(2 * (j - 1));
                        let mut c = core::<Ti925tLe>();
                        c.set_mark(&at);
                        let want = l.mark_after(2 * j);
                        let got = stepped(&c, &bus, 2);
                        assert_eq!(got, want, "x0 {x0:#x} k {k} cond {cond:#x} iteration {j}");
                    }
                    if thumb && cond == 0x1 && k == 1 && x0 == 0xFFFF_FFFF {
                        assert_eq!(l.iterations(), 0xFFFF_FFFF, "2^32 - 1 turns");
                    }
                }
            }
        }
    }
    assert!(taken > 300, "{taken} loops");
    // 0 turns back: BCS from 0 falls through at once; 1: BNE from 2 by 1
    for (x0, cond, iters) in [(0u32, 0x2u32, 1u64), (2, 0x1, 2), (0, 0x1, 1 << 32)] {
        let mut bus = Ram::new();
        bus.arm(ENTRY, &[0xE254_4001, cond << 28 | 0x0AFF_FFFD]);
        let mut cpu = core::<Ti925tLe>();
        cpu.set_gpr(4, x0);
        assert_eq!(cpu.count_loop(&mut bus).map(|l| l.iterations()), Some(iters));
    }
}

/// Not a counting loop: the decrement of another register than the branch tests' shape, a branch elsewhere, a branch
/// always, a decrement that sets no flags, a wait.
#[test]
fn only_the_shape_is_a_counting_loop() {
    let cases: [[u32; 2]; 4] = [
        [0xE254_4001, 0x0AFF_FFFC], // the branch two words back
        [0xE254_4001, 0xEAFF_FFFD], // always: never ends
        [0xE244_4001, 0x1AFF_FFFD], // SUB, no flags
        [0xE253_4001, 0x1AFF_FFFD], // SUBS r4, r3, #1
    ];
    for code in cases {
        let mut bus = Ram::new();
        bus.arm(ENTRY, &code);
        let mut cpu = core::<Ti925tLe>();
        cpu.set_gpr(4, 10);
        assert!(cpu.count_loop(&mut bus).is_none(), "{code:x?}");
    }
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[0xE254_4001, 0x1AFF_FFFD]);
    let mut cpu = core::<Ti925tLe>();
    cpu.set_gpr(4, 10);
    assert_eq!(cpu.count_loop(&mut bus).map(|l| l.iterations()), Some(10));
    cpu.wait_for_interrupt();
    assert!(cpu.count_loop(&mut bus).is_none(), "a waiting core runs nothing");
}

/// A user-bank `LDM^` in a mode with its own bank writes another mode's registers, which a mark does not hold: an
/// event. In System mode, whose bank is the User mode's, it moves none.
#[test]
fn a_user_bank_load_in_a_banked_mode_is_an_event() {
    let mut bus = Ram::new();
    bus.w32(0x8000, 0x1234_5678);
    bus.w32(0x8004, 0x9ABC_DEF0);
    // ldmia r1, {r13, r14}^
    let ldm_user = 0xE8D1_6000;
    bus.arm(ENTRY, &[mov(1, 0x80, 12), ldm_user, ldm_user]);
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 2);
    let e = cpu.events();
    assert_eq!(e.bank_writes, 0, "System mode's bank is the User mode's");
    assert_eq!((cpu.gpr(13), cpu.gpr(14)), (0x1234_5678, 0x9ABC_DEF0));
    cpu.set_cpsr(mode::IRQ | psr::I | psr::F);
    let m = cpu.mark();
    run_n(&mut cpu, &mut bus, 1);
    let moved = cpu.events();
    assert_eq!(moved.bank_writes, 2, "the User mode's r13 and r14, from IRQ mode");
    assert_eq!(cpu.mark().r[..15], m.r[..15], "the IRQ mode's own registers stand");
}

/// A save set again puts the core back across what a mark does not hold: a coprocessor write to the MMU (a new regime)
/// and to CP15, and a data abort (another mode's registers, its count, the fault registers). The save, then a mark taken
/// after it, set the core where the ordinary instructions up to the mark left it, as the state section saves it.
#[test]
fn a_save_then_a_mark_set_the_core_back_across_events() {
    let mut bus = Ram::new();
    bus.arm(
        ENTRY,
        &[
            mov(0, 5, 0),
            mov(1, 0x80, 12), // r1 = 0x8000
            0xE290_0001,      // adds r0, r0, #1
            str(0, 1, 0),
            mov(2, 1, 0),     // r2 = 1
            mcr(2, 3, 0, 0),  // the domains: a new regime
            mcr(2, 13, 0, 1), // CP15's context register
            mov(4, 2, 6),     // r4 = 0x200000, past the RAM
            ldr(3, 4, 0),     // a data abort
        ],
    );
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 2);
    let (s, e, far, census) = (cpu.save(), cpu.events(), cpu.mmu().far(), *cpu.census());
    let at_save = save(SECTION.name, &mut cpu).unwrap();
    run_n(&mut cpu, &mut bus, 2);
    assert_eq!(cpu.events(), e, "ordinary instructions");
    let m = cpu.mark();
    let at_mark = save(SECTION.name, &mut cpu).unwrap();
    assert_eq!(run_n(&mut cpu, &mut bus, 5), StepResult::DataAbort);
    let moved = cpu.events();
    assert_eq!(
        (moved.cp_writes, moved.exceptions[3], moved.bank_mode),
        (e.cp_writes + 2, e.exceptions[3] + 1, mode::ABORT)
    );
    assert!(moved.regime != e.regime && cpu.mmu().far() == 0x20_0000 && far == 0);
    cpu.restore(&s);
    cpu.set_mark(&m);
    assert_eq!(
        save(SECTION.name, &mut cpu).unwrap(),
        at_mark,
        "the save, then the mark"
    );
    cpu.restore(&s);
    assert_eq!(save(SECTION.name, &mut cpu).unwrap(), at_save, "the save alone");
    assert_eq!((cpu.save(), *cpu.census()), (s, census));
}

/// The TI915T's save, taken before any instruction of a program and set again at its end: the core is as it was, and the
/// program run again ends as it did. It writes the domains, the table base, the control register (the MMU on) and the
/// TLB lockdown, fills the TLB, runs what the regime lag keeps and ends in a data abort.
#[test]
fn the_ti915t_s_save_sets_the_core_back_from_a_later_point() {
    let program = [
        mov(0, 1, 0),
        mcr(0, 3, 0, 0),
        mov(1, 2, 9),
        mcr(1, 2, 0, 0),
        mov(2, 1, 0),
        mcr(2, 1, 0, 0),
        mcr(1, 10, 0, 0),
        mov(3, 2, 6),
        ldr(4, 3, 0),
    ];
    for k in 0..program.len() {
        let mut bus = Ram::new();
        bus.w32(TTB, (3 << 10) | 0b10);
        bus.arm(ENTRY, &program);
        let mut cpu = core::<Ti915tLe>();
        if k != 0 {
            run_n(&mut cpu, &mut bus, k);
        }
        let (s, at) = (cpu.save(), save(SECTION.name, &mut cpu).unwrap());
        assert_eq!(run_n(&mut cpu, &mut bus, program.len() - k), StepResult::DataAbort);
        let end = save(SECTION.name, &mut cpu).unwrap();
        cpu.restore(&s);
        assert_eq!(save(SECTION.name, &mut cpu).unwrap(), at, "set back to {k}");
        assert_eq!(run_n(&mut cpu, &mut bus, program.len() - k), StepResult::DataAbort);
        assert_eq!(save(SECTION.name, &mut cpu).unwrap(), end, "from {k} again");
    }
}

/// A breakpoint reported just before the save is passed by the run after it each time the save is set again, its
/// instruction run; one met since is reported again.
#[test]
fn a_breakpoint_just_reported_is_passed_again_after_a_set_back() {
    let mut bus = Ram::new();
    bus.arm(ENTRY, &[mov(1, 1, 0), mov(2, 2, 0), mov(3, 3, 0)]);
    let mut cpu = core::<Ti915tLe>();
    let stop = |at: u32| RunExit::Breakpoint { pc: u64::from(at) };
    for at in [ENTRY + 4, ENTRY + 8] {
        assert!(cpu.debug().add_breakpoint(u64::from(at), true));
    }
    assert_eq!(cpu.run(&mut bus, Time(100)), stop(ENTRY + 4));
    let s = cpu.save();
    for k in 0..2 {
        assert_eq!(cpu.run(&mut bus, Time(100)), stop(ENTRY + 8), "run {k}");
        assert_eq!((cpu.gpr(1), cpu.gpr(2), cpu.gpr(3)), (1, 2, 0), "run {k}");
        cpu.restore(&s);
        assert_eq!((cpu.pc(), cpu.gpr(2)), (ENTRY + 4, 0));
    }
}

/// A table's entry written after the save, the TLB emptied and the new page read: with the core and the table's word set
/// back, the core reads the old page.
#[test]
fn a_set_back_reads_the_old_page_where_a_table_moved_since() {
    const PAGE: u32 = 0x10_0000;
    let mut bus = tabled(2 * RAM);
    bus.w32(0x2000, 1);
    bus.w32(PAGE + 0x2000, 2);
    bus.arm(ENTRY, &[ldr(1, 0, 0), str(3, 4, 0), mcr(0, 8, 7, 0), ldr(1, 0, 0)]);
    let mut cpu = mapped::<Ti915tLe>(ENTRY, true);
    for (r, v) in [(0, PAGE + 0x2000), (3, PAGE | (3 << 10) | 0b10), (4, TTB + 4)] {
        cpu.set_gpr(r, v);
    }
    run_n(&mut cpu, &mut bus, 1);
    assert_eq!(cpu.gpr(1), 1);
    let (s, word) = (cpu.save(), bus.r32(TTB + 4));
    run_n(&mut cpu, &mut bus, 3);
    assert_eq!(cpu.gpr(1), 2, "the new page");
    cpu.restore(&s);
    bus.w32(TTB + 4, word);
    cpu.set_gpr(PC, ENTRY);
    run_n(&mut cpu, &mut bus, 1);
    assert_eq!(cpu.gpr(1), 1, "the old one");
}

/// A register of the MMU's or CP15's written after the save (the domains, the fault registers, the TLB lockdown, the
/// process id) is the save's again after a set-back: the core reads it so, and its memory as before. The TLB is kept.
#[test]
fn a_set_back_undoes_a_coprocessor_register_s_write() {
    const READS: u32 = ENTRY + 0x100;
    for (crn, v, old) in [
        (3, 0, 1),
        (5, 2, 0),
        (6, 0x123, 0),
        (10, 0x0E30_0000, 0),
        (13, 0x0200_0000, 0),
    ] {
        let mut bus = tabled(2 * RAM);
        bus.w32(0x2000, 7);
        bus.arm(ENTRY, &[ldr(1, 4, 0), mcr(0, crn, 0, 0)]);
        bus.arm(READS, &[mrc(2, crn, 0, 0), ldr(3, 4, 0)]);
        let mut cpu = mapped::<Ti915tLe>(ENTRY, true);
        cpu.set_gpr(0, v);
        cpu.set_gpr(4, 0x2000);
        run_n(&mut cpu, &mut bus, 1);
        let (s, tlb) = (cpu.save(), cpu.mmu().counts());
        run_n(&mut cpu, &mut bus, 1);
        cpu.restore(&s);
        assert_eq!(cpu.mmu().counts(), tlb, "c{crn}");
        cpu.set_gpr(PC, READS);
        run_n(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.gpr(2), cpu.gpr(3)), (old, 7), "c{crn}");
    }
}

/// A coprocessor write that leaves CP15's and the MMU's registers as a save holds them (a cache's operation, the TLB's)
/// moves nothing a set-back to the save puts back; one that writes a register does.
#[test]
fn a_cache_operation_leaves_the_coprocessors_as_saved() {
    let mut bus = Ram::new();
    bus.arm(
        ENTRY,
        &[
            mcr(0, 7, 7, 0),  // both caches invalidated: the dirty bounds read clean
            mcr(0, 7, 10, 4), // the write buffer drained
            mcr(0, 8, 7, 0),  // the TLB flushed
            mov(2, 1, 0),
            mcr(2, 3, 0, 0), // the domains written
        ],
    );
    let mut cpu = core::<Ti925tLe>();
    run_n(&mut cpu, &mut bus, 1);
    let (s, e) = (cpu.save(), cpu.events());
    run_n(&mut cpu, &mut bus, 2);
    assert_eq!(cpu.events().cp_writes, e.cp_writes + 2);
    assert!(cpu.coprocessors_as(&s), "a cache's and the TLB's operations");
    run_n(&mut cpu, &mut bus, 2);
    assert!(!cpu.coprocessors_as(&s), "the domains");
}
