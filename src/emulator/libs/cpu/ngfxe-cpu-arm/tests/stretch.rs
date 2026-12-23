// SPDX-License-Identifier: MPL-2.0

//! The architecture core over a stretch (`ngfxe_cpu_arm::arch::stretch`): where it ends, the time the bus is told before
//! a full access, and the landing of a run made elsewhere.

use ngfxe_cpu_arm::arch::SECTION;
use ngfxe_cpu_arm::arch::stretch::{Landing, Stretch};
use ngfxe_cpu_arm::{
    Ack, Arm, ArmBus, CoreVariant, Data, FetchRegion, IRQ_LINE, Ti915tLe, Ti925tLe, WaitStates, mode, psr,
};
use ngfxe_emu_core::{ClockDomain, Origin, Processor, RunExit, RunOn, StepCrossing, Time};
use ngfxe_emu_state::save;

const RAM: u32 = 0x1_0000;
/// Past the RAM: a device's word, read by the full path, after which the bus wants the node.
const DEVICE: u32 = 0x10_0000;

/// 64 KiB of RAM at 0, its reads and writes plain, and a device.
struct Bus {
    ram: Vec<u8>,
    /// The times told before a full access or a refused fetch.
    told: Vec<Time>,
    wants: bool,
}

impl Bus {
    fn new(code: &[u32]) -> Bus {
        let mut ram = vec![0; RAM as usize];
        for (k, w) in code.iter().enumerate() {
            ram[4 * k..4 * k + 4].copy_from_slice(&w.to_le_bytes());
        }
        Bus {
            ram,
            told: Vec::new(),
            wants: false,
        }
    }
    fn word(&self, a: usize) -> Option<u32> {
        let b = self.ram.get(a..a + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

impl StepCrossing for Bus {
    fn yield_after_step(&mut self) -> bool {
        core::mem::take(&mut self.wants)
    }
}

impl ArmBus for Bus {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        (pa < RAM).then_some(FetchRegion {
            base: 0,
            mask: RAM - 1,
            id: 0,
            waits: WaitStates::ZERO,
        })
    }
    fn fetch32(&mut self, _: u32, off: u32) -> [u8; 4] {
        self.word(off as usize).unwrap_or(0).to_le_bytes()
    }
    fn fetch16(&mut self, _: u32, off: u32) -> [u8; 2] {
        [self.ram[off as usize], self.ram[off as usize + 1]]
    }
    fn read_plain(&mut self, pa: u32, size: u8) -> Option<u32> {
        (size == 4).then(|| self.word(pa as usize)).flatten()
    }
    fn instruction_ends(&mut self, end: impl FnOnce() -> Time) {
        self.told.push(end());
    }
    fn read32(&mut self, pa: u32, _: &Origin) -> Data {
        assert_eq!(pa, DEVICE);
        self.wants = true;
        Data::ok(7)
    }
    fn read16(&mut self, _: u32, _: &Origin) -> Data {
        Data::aborted(0)
    }
    fn read8(&mut self, _: u32, _: &Origin) -> Data {
        Data::aborted(0)
    }
    fn write32(&mut self, _: u32, _: u32, _: &Origin) -> Ack {
        Ack::ABORT
    }
    fn write16(&mut self, _: u32, _: u16, _: &Origin) -> Ack {
        Ack::ABORT
    }
    fn write8(&mut self, _: u32, _: u8, _: &Origin) -> Ack {
        Ack::ABORT
    }
}

/// The 6230's clock: 360/19 master ticks a cycle, no whole number; the core counts eighths of it (45/19).
fn core() -> Arm<Ti925tLe, Bus> {
    core_of()
}

fn core_of<V: CoreVariant>() -> Arm<V, Bus> {
    let mut c = Arm::<V, Bus>::new();
    c.reset(0);
    c.set_cpsr(mode::SYSTEM);
    c.set_clock(ClockDomain::new(360, 19).unwrap());
    c
}

const ADD: u32 = 0xE280_0001; // ADD r0, r0, #1: a cycle, 8 eighths
const BACK: u32 = 0xEAFF_FFFC; // B to two words before it: 3 cycles, 24 eighths
const LDR_DEVICE: u32 = 0xE591_2000; // LDR r2, [r1]: a cycle (the next instruction does not use r2)

/// A stretch to a count is the core's runs to the times in between: the same instructions, the same state.
#[test]
fn a_stretch_is_the_runs_it_takes_in_one() {
    let code = [ADD, ADD, ADD, BACK];
    let (mut a, mut b) = (core(), core());
    let (mut ba, mut bb) = (Bus::new(&code), Bus::new(&code));
    let mut t = 0;
    while t < 90 * 1000 {
        t += 90;
        assert_eq!(a.run(&mut ba, Time(t)), RunExit::Limit);
    }
    let last = b.count_by(Time(t));
    assert_eq!(b.run_stretch(&mut bb, last, false), Stretch::Count);
    assert_eq!((a.count(), a.regs(), a.counts()), (b.count(), b.regs(), b.counts()));
    assert_eq!(a.local(), b.local());
    // every instruction that starts before the time has run, and none after: the last one started below the bound
    assert!(b.count() >= last && b.count() - u64::from(b.took()) < last);
    assert!(b.end_of(last) <= Time(t) && b.end_of(last + 1) > Time(t));
}

#[test]
fn it_ends_after_a_branch_where_asked_and_where_the_bus_wants_the_node() {
    let mut c = core();
    let mut bus = Bus::new(&[ADD, ADD, ADD, BACK]);
    assert_eq!(c.run_stretch(&mut bus, 100, true), Stretch::Head);
    assert_eq!((c.count(), c.pc()), (3 * 8 + 24, 4));
    // to a bound inside an instruction: it runs, as it starts before the bound
    assert_eq!(c.run_stretch(&mut bus, 48 + 9, true), Stretch::Count);
    assert_eq!((c.count(), c.counts().steps), (48 + 16, 6));
    assert!(bus.told.is_empty(), "no full access: nothing told");

    // a device's read: its first eighth's end told before it, the stretch over after it
    let mut c = core();
    c.set_gpr(1, DEVICE);
    let mut bus = Bus::new(&[ADD, ADD, LDR_DEVICE, ADD]);
    assert_eq!(c.run_stretch(&mut bus, 100, false), Stretch::Yield);
    assert_eq!((c.count(), c.gpr(2)), (24, 7));
    assert_eq!(bus.told, [c.end_of(17)]);
    assert_eq!(c.local(), c.end_of(24));

    // a fetch the bus refuses is told too, and its abort's entry takes three cycles in the instruction's place
    let mut c = core();
    c.set_gpr(1, DEVICE);
    let mut bus = Bus::new(&[0xE1A0_F001]); // MOV pc, r1: 3 cycles
    assert_eq!(c.run_stretch(&mut bus, 25, false), Stretch::Count);
    assert_eq!((c.counts().pabt, bus.told), (1, vec![c.end_of(25)]));
    assert_eq!(c.count(), 24 + 24);
}

#[test]
fn a_waiting_core_runs_nothing_and_an_unmasked_line_is_the_interpreters() {
    let mut c = core();
    let mut bus = Bus::new(&[ADD, ADD]);
    c.wait_for_interrupt();
    assert_eq!(c.run_stretch(&mut bus, 10, false), Stretch::Waits);
    assert_eq!(c.count(), 0);

    let mut c = core();
    assert!(!c.takes_interrupt());
    Processor::set_irq_inputs(&mut c, IRQ_LINE);
    assert!(c.takes_interrupt());
    c.set_cpsr(mode::SYSTEM | psr::I);
    assert!(!c.takes_interrupt(), "masked");
}

/// A landing leaves the core as the instructions it stands for do: registers, flags, state, the instructions and the
/// count; the mode and the masks are its own.
#[test]
fn a_landing_is_the_instructions_it_stands_for() {
    // ADD r0, r0, #1; CMP r0, #1; BX r1 (Thumb)
    let code = [ADD, 0xE350_0001, 0xE12F_FF11];
    let (mut a, mut b) = (core(), core());
    let mut bus = Bus::new(&code);
    for c in [&mut a, &mut b] {
        c.set_gpr(1, 0x101);
    }
    // 1 + 1 + 3 cycles
    assert_eq!(a.run_stretch(&mut bus, 40, false), Stretch::Count);
    b.land(&Landing {
        r: core::array::from_fn(|i| [1, 0x101][..].get(i).copied().unwrap_or(0)),
        pc: 0x100,
        thumb: true,
        nzcv: 0x6000_0000,
        n: 3,
        units: 40,
        fold: 0,
    });
    assert_eq!((a.regs(), a.count(), a.counts()), (b.regs(), b.count(), b.counts()));
    assert_eq!(a.census(), b.census());
}

/// What a landed run did to the masks and with the coprocessor's cache operations, landed after it: every byte of the
/// core's state as the instructions leave it.
#[test]
fn a_landing_s_status_is_the_instructions_it_stands_for() {
    // MSR CPSR_c, #0x5F; MCR p15, 0, r0, c7, c10, 4; MCR p15, 0, r0, c7, c5, 0; ADD r0, r0, #1
    let code = [0xE321_F05F, 0xEE07_0F9A, 0xEE07_0F15, ADD];
    let (mut a, mut b) = (core_of::<Ti915tLe>(), core_of::<Ti915tLe>());
    let mut bus = Bus::new(&code);
    // the dirty index written, as a cache operation reads back clean: MCR p15, 0, r3, c15, c2, 0
    for c in [&mut a, &mut b] {
        c.set_gpr(3, 5);
        let mut bus = Bus::new(&[0xEE0F_3F12, 0xEAFF_FFFD]);
        assert_eq!(c.run_stretch(&mut bus, 9, false), Stretch::Count);
        assert_eq!(c.pc(), 0);
        c.set_cpsr(mode::SYSTEM | psr::I | psr::F | psr::Z);
    }
    let from = a.count();
    let writes = a.events().cp_writes;
    for _ in 0..4 {
        let next = a.count() + 1;
        assert_eq!(a.run_stretch(&mut bus, next, false), Stretch::Count);
    }
    assert_eq!((a.pc(), a.events().cp_writes - writes), (16, 2));
    b.land(&Landing {
        r: core::array::from_fn(|i| [1, 0, 0, 5][..].get(i).copied().unwrap_or(0)),
        pc: 16,
        thumb: false,
        nzcv: psr::Z,
        n: 4,
        units: a.count() - from,
        fold: 0,
    });
    let [want, before] = [&mut a, &mut b].map(|c| save(SECTION.name, c).unwrap());
    assert_ne!(want, before, "the masks and the dirty index are not the landing's");
    b.land_status(mode::SYSTEM | psr::F, 2);
    assert_eq!(save(SECTION.name, &mut b).unwrap(), want);
    assert_eq!(b.events().cp_writes, a.events().cp_writes);
    // nothing moved: nothing landed
    b.land_status(mode::SYSTEM | psr::F, 0);
    assert_eq!(save(SECTION.name, &mut b).unwrap(), want);
}

/// The regime lag's kept instructions: two after a control write that turns the MMU on, none otherwise.
#[test]
fn a_core_lags_after_its_regime_moved() {
    // MCR p15, 0, r0, c1, c0, 0 (the MMU on, its tables all fault entries)
    let mut c = core_of::<Ti915tLe>();
    c.set_gpr(0, 1);
    let mut bus = Bus::new(&[0xEE01_0F10, ADD, ADD, ADD]);
    assert!(!c.lagging());
    assert_eq!(c.run_stretch(&mut bus, 1, false), Stretch::Count);
    assert!(c.lagging());
    assert_eq!(c.run_stretch(&mut bus, c.count() + 16, false), Stretch::Count);
    assert!(!c.lagging());
    assert_eq!((c.gpr(0), c.counts().pabt), (3, 0));
}

/// The stretch that ends at a back edge: after a branch back within reach, not after one forward or one further back.
#[test]
fn it_ends_after_a_back_edge_within_reach() {
    // ADD; B over the next; (ADD); ADD; ADD; B back to the first ADD (20 bytes back)
    let code = [ADD, 0xEA00_0000, ADD, ADD, ADD, 0xEAFF_FFF9];
    let mut c = core();
    let mut bus = Bus::new(&code);
    assert_eq!(c.run_stretch_back(&mut bus, 1000, 20), Stretch::Head);
    // three ADDs and two branches
    assert_eq!((c.count(), c.pc(), c.last_pc()), (3 * 8 + 2 * 24, 0, 20));
    assert_eq!(c.gpr(0), 3, "the ADD branched over ran not");
    // 16 bytes of reach: the same branch is no back edge, and the stretch runs to its count past two passes, the ADD
    // that starts below it whole
    let pass = 3 * 8 + 2 * 24;
    let mut c = core();
    let mut bus = Bus::new(&code);
    assert_eq!(c.run_stretch_back(&mut bus, 2 * pass + 1, 16), Stretch::Count);
    assert_eq!(c.count(), 2 * pass + 8);
}
