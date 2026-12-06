// SPDX-License-Identifier: MPL-2.0

//! The machine-facing surface: `Processor`, `RunOn` and the debug port. The run loop's step is the tripwire, the
//! instruction, then the delivery at the boundary (FIQ before IRQ, each gated by its CPSR bit).
//!
//! LST1 end to end: the run loop traces a program that loops, stores, takes an SWI, a data abort, an FIQ and an IRQ,
//! and goes to Thumb; the replayer re-executes the trace on a fresh core with no divergence and finds a changed byte.

mod support;

use ngfxe_cpu_arm::mgba::lst1::{self, Lst1RegionRef, Lst1Writer, ReplayError};
use ngfxe_cpu_arm::mgba::{Arm7tdmi, MgbaBus, TapKind};
use ngfxe_cpu_arm::{
    Ack, Arm7tdmiBe32, ArmBus, Data, FIQ_LINE, FetchRegion, IRQ_LINE, LR, StepResult, WaitStates, mode, psr, vector,
};
use ngfxe_emu_core::{IrqInputs, Origin, Processor, ResetKind, RunExit, RunOn, Time};

const RAM: u32 = 0x1_0000;
const ENTRY: u32 = 0x100;

/// 64 KiB of BE-32 RAM at 0, everything else refused; it holds the one-shot lines ([`run_one_shot`]), logs the
/// entries, may ask to yield, and records LST1.
struct TestBus {
    ram: Vec<u8>,
    /// FIQ and IRQ raised: CPSR.I was clear before a step.
    armed: bool,
    /// The lines up, each until its entry.
    pending: IrqInputs,
    entries: Vec<bool>,
    yield_every: bool,
    w: Lst1Writer,
    /// The trace keeps records (`MgbaBus::lst1_open`).
    open: bool,
}

impl TestBus {
    fn new() -> Self {
        Self {
            ram: vec![0; RAM as usize],
            armed: false,
            pending: IrqInputs::NONE,
            entries: Vec::new(),
            yield_every: false,
            w: Lst1Writer::default(),
            open: true,
        }
    }

    fn lay_arm(&mut self, at: u32, words: &[u32]) {
        support::lay_arm(&mut self.ram, at, words);
    }

    fn lay_thumb(&mut self, at: u32, halves: &[u16]) {
        support::lay_thumb(&mut self.ram, at, halves);
    }

    /// The one-shot lines before a step at CPSR `cpsr`: FIQ and IRQ raised once CPSR.I is first clear, each held until
    /// its entry.
    fn one_shot_lines(&mut self, cpsr: u32) -> IrqInputs {
        if !self.armed && cpsr & psr::I == 0 {
            self.armed = true;
            self.pending = IrqInputs(FIQ_LINE.0 | IRQ_LINE.0);
        }
        self.pending
    }

    fn load(&self, pa: u32, size: u8) -> Data {
        if pa >= RAM {
            return Data::aborted(0);
        }
        let a = (pa & !(u32::from(size) - 1)) as usize;
        let b = &self.ram;
        Data::ok(match size {
            1 => u32::from(b[a]),
            2 => u32::from(u16::from_be_bytes([b[a], b[a + 1]])),
            _ => u32::from_be_bytes([b[a], b[a + 1], b[a + 2], b[a + 3]]),
        })
    }

    fn store(&mut self, pa: u32, size: u8, v: u32) -> Ack {
        if pa >= RAM {
            return Ack::ABORT;
        }
        let a = (pa & !(u32::from(size) - 1)) as usize;
        let be = v.to_be_bytes();
        let lanes = &be[4 - usize::from(size)..];
        self.ram[a..a + lanes.len()].copy_from_slice(lanes);
        Ack::OK
    }
}

impl ArmBus for TestBus {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        (pa < RAM).then_some(FetchRegion {
            base: 0,
            mask: RAM - 1,
            id: 0,
            waits: WaitStates::ZERO,
        })
    }
    fn fetch32(&mut self, _id: u32, off: u32) -> [u8; 4] {
        let o = off as usize;
        [self.ram[o], self.ram[o + 1], self.ram[o + 2], self.ram[o + 3]]
    }
    fn fetch16(&mut self, _id: u32, off: u32) -> [u8; 2] {
        let o = off as usize;
        [self.ram[o], self.ram[o + 1]]
    }
    fn read32(&mut self, pa: u32, _: &Origin) -> Data {
        self.load(pa, 4)
    }
    fn read16(&mut self, pa: u32, _: &Origin) -> Data {
        self.load(pa, 2)
    }
    fn read8(&mut self, pa: u32, _: &Origin) -> Data {
        self.load(pa, 1)
    }
    fn write32(&mut self, pa: u32, v: u32, _: &Origin) -> Ack {
        self.store(pa, 4, v)
    }
    fn write16(&mut self, pa: u32, v: u16, _: &Origin) -> Ack {
        self.store(pa, 2, u32::from(v))
    }
    fn write8(&mut self, pa: u32, v: u8, _: &Origin) -> Ack {
        self.store(pa, 1, u32::from(v))
    }
}

impl ngfxe_emu_core::StepCrossing for TestBus {
    fn yield_after_step(&mut self) -> bool {
        self.yield_every
    }
}

impl MgbaBus for TestBus {
    const TAP: bool = true;
    const LST1: bool = true;
    fn irq_entry(&mut self, fiq: bool) {
        self.entries.push(fiq);
        self.pending.set(if fiq { FIQ_LINE } else { IRQ_LINE }, false);
    }
    fn tap(&mut self, kind: TapKind, size: u8, addr: u32, value: u32) {
        self.w.data(kind, size, addr, value);
    }
    fn lst1(&mut self, record: &[u8]) {
        self.w.record(record);
    }
    fn lst1_open(&self) -> bool {
        self.open
    }
}

type Cpu = Arm7tdmi<Arm7tdmiBe32, TestBus>;

/// The vectors: reset to `ENTRY`; every other handler returns at once (a data abort past the aborted instruction).
fn vectors(bus: &mut TestBus) {
    bus.lay_arm(
        0,
        &[
            0xEA00_003E, // b ENTRY
            0xE1B0_F00E, // movs pc, lr
            0xE1B0_F00E, // movs pc, lr
            0xE25E_F004, // subs pc, lr, #4
            0xE25E_F004, // subs pc, lr, #4
            0xE1B0_F00E, // (unused)
            0xE25E_F004, // subs pc, lr, #4
            0xE25E_F004, // subs pc, lr, #4
        ],
    );
}

/// The program: a store/load loop, an SWI, a data abort, I and F cleared, a few steps, then Thumb.
fn program(bus: &mut TestBus) {
    vectors(bus);
    bus.lay_arm(
        ENTRY,
        &[
            0xE3A0_0A01, // mov r0, #0x1000
            0xE3A0_1005, // mov r1, #5
            0xE480_1004, // str r1, [r0], #4      (loop, ENTRY + 8)
            0xE510_2004, // ldr r2, [r0, #-4]
            0xE083_3002, // add r3, r3, r2
            0xE251_1001, // subs r1, r1, #1
            0x1AFF_FFFA, // bne loop
            0xEF00_0012, // swi #0x12
            0xE3A0_4601, // mov r4, #0x100000   (nothing there)
            0xE594_5000, // ldr r5, [r4]         (a data abort)
            0xE321_F013, // msr cpsr_c, #0x13   (Supervisor, I = F = 0)
            0xE1A0_7007, // mov r7, r7
            0xE1A0_7007, // mov r7, r7
            0xE1A0_7007, // mov r7, r7
            0xE28F_6001, // add r6, pc, #1      (the Thumb code, bit 0 set)
            0xE12F_FF16, // bx r6
        ],
    );
    bus.lay_thumb(
        ENTRY + 0x40,
        &[
            0x2001, // movs r0, #1
            0x3002, // adds r0, #2
            0xE7FE, // b .
        ],
    );
}

/// Runs to step `to` one step (one tick) at a time, as the node does, giving the core the one-shot lines before each
/// (`Processor::set_irq_inputs`).
fn run_one_shot(cpu: &mut Cpu, bus: &mut TestBus, to: u64) {
    while cpu.steps() < to {
        let lines = bus.one_shot_lines(cpu.cpsr());
        cpu.set_irq_inputs(lines);
        assert_eq!(cpu.run(bus, Time(cpu.steps() + 1)), RunExit::Limit);
    }
}

fn built() -> (Cpu, TestBus) {
    let mut bus = TestBus::new();
    program(&mut bus);
    let mut cpu: Cpu = Arm7tdmi::new();
    cpu.reset(&mut bus, ENTRY);
    (cpu, bus)
}

#[test]
fn run_counts_steps_and_stops_at_the_limit() {
    let (mut cpu, mut bus) = built();
    cpu.set_step_ticks(90);
    assert_eq!(cpu.run(&mut bus, Time(90 * 2 + 89)), RunExit::Limit);
    assert_eq!(cpu.steps(), 2, "a step runs only if it ends by the limit");
    assert_eq!(cpu.local(), Time(180));
    assert_eq!(cpu.gpr(0), 0x1000);
    assert_eq!(cpu.gpr(1), 5);
    assert_eq!(cpu.run(&mut bus, Time(180)), RunExit::Limit, "no step fits");
    assert_eq!(cpu.steps(), 2);
}

#[test]
fn fiq_before_irq_each_gated_by_its_bit() {
    let (mut cpu, mut bus) = built();
    // the node's lines: both up from the start; I and F are set after reset, so nothing is taken
    cpu.set_irq_inputs(IrqInputs(FIQ_LINE.0 | IRQ_LINE.0));
    let r = cpu.run_step(&mut bus);
    assert_eq!(r, StepResult::Ran);
    assert_eq!(cpu.cpsr() & psr::MODE, mode::SUPERVISOR, "masked: nothing taken");

    // clear I and F by hand, as if an MSR had: FIQ is taken first, and it masks I, so IRQ waits
    cpu.core_mut().cpsr &= !(psr::I | psr::F);
    let before = cpu.exec_pc();
    cpu.run_step(&mut bus);
    assert_eq!(cpu.cpsr() & psr::MODE, mode::FIQ);
    assert_eq!(cpu.exec_pc(), vector::FIQ);
    assert_eq!(cpu.gpr(LR), before + 4 + 4, "LR = the next instruction + 4");
    assert_ne!(cpu.cpsr() & psr::I, 0, "the FIQ entry masks IRQ");
}

#[test]
fn the_lines_given_are_delivered_at_the_boundary() {
    let (mut cpu, mut bus) = built();
    // FIQ and IRQ given as soon as CPSR.I is clear, each until taken
    run_one_shot(&mut cpu, &mut bus, 60);
    assert_eq!(
        bus.entries,
        vec![true, false],
        "FIQ first, then IRQ once the FIQ handler has returned"
    );
    assert!(cpu.is_thumb(), "the program reached its Thumb loop");
    assert_eq!(cpu.gpr(0), 3);
    assert_eq!(cpu.binding().n_swi, 1);
    assert_eq!(cpu.binding().n_dabt, 1);
}

#[test]
fn a_bus_can_ask_to_yield_after_each_step() {
    let (mut cpu, mut bus) = built();
    bus.yield_every = true;
    assert_eq!(cpu.run(&mut bus, Time(1000)), RunExit::Yield);
    assert_eq!(cpu.steps(), 1);
}

#[test]
fn breakpoints_stop_before_and_resume_through() {
    let (mut cpu, mut bus) = built();
    let loop_pc = u64::from(ENTRY + 8);
    assert!(cpu.debug().add_breakpoint(loop_pc, false));
    assert_eq!(cpu.run(&mut bus, Time(1000)), RunExit::Breakpoint { pc: loop_pc });
    assert_eq!(cpu.steps(), 2, "stopped before the instruction at the breakpoint");
    // resuming runs it, and stops the next time round
    assert_eq!(cpu.run(&mut bus, Time(1000)), RunExit::Breakpoint { pc: loop_pc });
    assert_eq!(cpu.steps(), 7, "one turn of the five-instruction loop later");
    assert!(cpu.debug().remove_breakpoint(loop_pc, false));
    assert!(!cpu.debug().remove_breakpoint(loop_pc, false));
    let d = cpu.debug();
    assert_eq!(d.reg_name(13), "sp");
    assert_eq!(d.reg(15), Some(loop_pc));
    assert_eq!(d.pc(), loop_pc);
    assert!(d.set_reg(3, 0x55));
    assert_eq!(d.reg(3), Some(0x55));
    assert!(!d.set_reg(3, 1 << 40), "wider than a register");
    assert_eq!(d.reg(18), None);
}

#[test]
fn a_debugger_pc_write_takes_effect_at_the_next_run() {
    let (mut cpu, mut bus) = built();
    let thumb = u64::from(ENTRY + 0x40);
    assert!(cpu.debug().set_reg(16, u64::from(0x33 | psr::T))); // Thumb, Supervisor, I = F = 0 ... then the PC
    assert!(cpu.debug().set_reg(15, thumb));
    assert_eq!(cpu.debug().pc(), thumb);
    let _ = cpu.run(&mut bus, Time(2));
    assert_eq!(cpu.gpr(0), 3, "movs r0, #1; adds r0, #2");
}

#[test]
fn a_reset_settles_at_the_next_run() {
    let (mut cpu, mut bus) = built();
    let _ = cpu.run(&mut bus, Time(10));
    cpu.set_reset_entry(ENTRY);
    Processor::reset(&mut cpu, ResetKind::PowerOn);
    assert_eq!(cpu.cpsr(), mode::SUPERVISOR | psr::I | psr::F, "the registers at once");
    assert_eq!(cpu.debug().pc(), u64::from(ENTRY), "the entry is where it will run");
    assert_eq!(
        cpu.run(&mut bus, Time(10)),
        RunExit::Limit,
        "a run at its limit only settles"
    );
    assert_eq!(cpu.exec_pc(), ENTRY);
    assert_eq!(
        cpu.core().prefetch[0],
        0xE3A0_0A01,
        "the pipeline refilled at the entry"
    );
    Processor::reset(&mut cpu, ResetKind::Block);
    assert_eq!(cpu.exec_pc(), ENTRY, "a block reset is not the CPU's");
}

#[test]
fn lst1_written_by_the_run_loop_replays_with_no_divergence() {
    let (mut cpu, mut bus) = built();
    let region = [Lst1RegionRef {
        base: 0,
        size: RAM,
        kind: lst1::kind::RAM,
        exec_ok: true,
        alias_delta: 0,
        writable: true,
        name: "ram",
        bytes: Some(&bus.ram),
    }];
    let w = Lst1Writer::open(&region, &cpu);
    bus.w = w;
    run_one_shot(&mut cpu, &mut bus, 60);
    let (n_steps, n_data, n_events) = (bus.w.n_steps, bus.w.n_data, bus.w.n_events);
    assert_eq!(n_steps, 60, "an `S` per instruction: no prefetch abort in the program");
    assert_eq!(n_events, 3, "the data abort's `A`, the FIQ's `F`, the IRQ's `I`");
    let trace = bus.w.drain();

    let stats = lst1::replay::<Arm7tdmiBe32, _>(&trace[..], &[], None).unwrap();
    assert_eq!((stats.steps, stats.data, stats.events), (n_steps, n_data, n_events));
    assert_eq!((stats.fiqs, stats.irqs, stats.dabts), (1, 1, 1));
    assert_eq!(stats.bytes, trace.len() as u64);

    // negative control: a store's value changed in the trace is found
    let mut bad = trace.clone();
    let w_at = bad
        .windows(6)
        .position(|w| w[0] == b'W' && w[1] == 4 && w[2..6] == 0x1000u32.to_le_bytes())
        .expect("the loop's first store");
    bad[w_at + 6] ^= 1;
    match lst1::replay::<Arm7tdmiBe32, _>(&bad[..], &[], None) {
        Err(ReplayError::Diverged(d)) => {
            assert!(d.what.contains("a write of 4 byte(s) at 0x00001000"), "{d}");
            assert_eq!(d.step, 2, "the loop's first store is the third instruction");
        }
        other => panic!("the changed byte went unnoticed: {other:?}"),
    }
}

#[test]
fn no_record_is_made_while_the_trace_keeps_none() {
    let (mut cpu, mut bus) = built();
    bus.open = false;
    run_one_shot(&mut cpu, &mut bus, 60);
    assert_eq!((bus.w.n_steps, bus.w.n_events), (0, 0), "no `S`, no `A`, `F` or `I`");
    assert_eq!(
        (bus.entries.len(), cpu.binding().n_dabt),
        (2, 1),
        "the run as with the trace open: the data abort, the FIQ and the IRQ taken"
    );
    // opened: the next instruction's `S` is the first record
    bus.open = true;
    run_one_shot(&mut cpu, &mut bus, 61);
    assert_eq!((bus.w.n_steps, bus.w.n_events), (1, 0));
}
