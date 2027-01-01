// SPDX-License-Identifier: MPL-2.0

//! The architecture core: ARMv4T as the architecture manual writes it, with the variant's MMU and system control
//! coprocessor (the TI925T's, [`Ti925tLe`](crate::Ti925tLe), in the 6230; the TI915T's, [`Ti915tLe`](crate::Ti915tLe),
//! in the 7610).
//!
//! [`Arm<V, B>`] runs on the physical bus every core shares ([`ArmBus`]), monomorphic in its variant and its bus.
//!
//! - No pipeline. Between instructions `r15` is the address of the next one; while one runs, `r15` reads as its
//!   address + 8 (ARM) or + 4 (Thumb). Each instruction is fetched as it executes, through a window (the part of the
//!   bus region inside the instruction's page, [`FetchRegion::bounded`](crate::FetchRegion::bounded)), derived again
//!   when the PC leaves it or the MMU's generation or the privilege changes. A refused fetch is a prefetch abort,
//!   taken in the instruction's place.
//! - Instructions are `ngfxe-isa-arm`'s decode classes with the manual's semantics where it defines a result. For
//!   UNPREDICTABLE forms the core takes the ARM7TDMI's results that SingleStepTests records, except where the
//!   architecture or the part decides: no ARMv5 form (BLX, BKPT and the `NV` space are undefined or never run), the
//!   multiplies leave C as it was, MSR writes every bit of the fields it names that the variant's PSRs keep (every bit
//!   unless the variant says otherwise: [`CoreVariant::PSR_BITS`]), and a store multiple stores a base it writes back
//!   as it stood where the variant says so ([`CoreVariant::STORES_OLD_BASE`]). This crate's
//!   `tests/golden/singlestep/README.md` lists where its SingleStepTests results and the mGBA core's differ.
//! - Aborts are base-restored (the ARM9TDMI's model): an aborted access leaves every register as it was before the
//!   instruction, and the data abort is taken after it (LR = its address + 8). A store multiple stops at the refused
//!   access. The MMU records the fault; an external abort (the bus's refusal) is recorded as one.
//! - `MCR`/`MRC` go to the variant's [`Coprocessor`], and are undefined where it answers nothing or in User mode.
//!   `MRC` to r15 sets the flags. A write that waits for an interrupt stops the core until one is asserted.
//! - The regime lag ([`CoreVariant::REGIME_LAG`]), 0 unless a variant states one: an ARM9TDMI executing an `MCR` has
//!   already fetched the two instructions after it (its decode and fetch stages), so after a control-register write
//!   that moves the fetch's translation ([`CpWrite::Control`] with the MMU's generation moved: on the TI925T, c1's M,
//!   which switches the translation, or S or R, which decide whether a section with AP 00 may be fetched) those two
//!   run under the old translation and the third is the first under the new \[D\]; qembian, a QEMU board for the WD2
//!   phones, models it for the 6630's secure driver \[R\]. TI names the same two instructions for every ARM925T: they
//!   are in the pipeline already when an `MCR` changes the configuration, so two NOPs should follow it (the OMAP5910's
//!   erratum MPU_INST_1, SPRZ016F p. 37) \[C:doc\]. With a lag of `n` the core fetches the `n` instructions
//!   after each `MCR` before its write (a refused fetch is that instruction's prefetch abort, taken in its place) and
//!   keeps them where the write is such a one. A taken branch or an exception drops what is kept, as the pipeline
//!   refills under the new translation; a second control write among them keeps what is still kept and fetches the
//!   rest. Those rules are the pipeline's reading \[D\], measured on no part \[U\]. The other writes that move the
//!   translation (the table base, the domains, the TLB, the FCSE id) reach the next fetch at once \[U\].
//! - Exceptions enter at the vectors' base the coprocessor names (low or high), with the manual's link values. Entry
//!   sets I, and F too for FIQ and reset. [`processor`] delivers interrupts and keeps time.
//! - Each instruction takes the ARM9TDMI's cycles (`ngfxe_isa_arm::arm9`: its class's, a multiply's early termination
//!   by its operand, a load's interlock with the two instructions after it in memory, read in the same 1 KiB block) and
//!   the fold of the memory it was fetched from: the fetch region's wait state (`WaitStates::seq16`) read as eighths of
//!   a cycle, the caches' misses spread over every instruction run there. The core's clock counts eighths
//!   ([`UNITS`]). An instruction the regime lag kept takes its cycles alone: the control write dropped the window, so
//!   no fold and no interlock read past it \[S\].
//! - A variant with caches ([`CoreVariant::Caches`]) has no use for the fold: each access its caches do not serve waits
//!   for the memory, by what the bus says it costs ([`ArmBus::outside`]), and for the writes still in the buffer.
//!
//! [`CpWrite::Control`]: crate::cp::CpWrite::Control

use alloc::format;
use core::marker::PhantomData;

use ngfxe_isa_arm::arm9;
use ngfxe_isa_arm::{ArmClass, ThumbClass};

use crate::abort::CpuAbort;
use crate::bus::ArmBus;
use crate::cache::{Caches, Cost, Load, Outside, Side, Store, Use};
use crate::cp::{Coprocessor, CpReg};
use crate::mmu::{Fault, Mmu};
use crate::regs::{self, LR, PC, StepResult, mode, mode_has_spsr, psr, vector};
use crate::variant::{CoreVariant, REGIME_LAG_MAX};
use ngfxe_emu_core::Origin;

pub mod count;
mod exec_arm;
mod exec_thumb;
pub mod mark;
mod mem;
pub mod processor;
pub mod save;
pub mod state;
pub mod stretch;

pub use self::count::ArchCountLoop;
pub use self::mark::{ArchEvents, ArchMark};
pub use self::save::{ArchSave, Ti915tSave};
pub use self::state::{SECTION, STATE_VERSION};

/// The core's count in a cycle: it counts eighths of a cycle, the grain of the memory's fold (`arm9::UNITS`).
pub const UNITS: u32 = arm9::UNITS;

/// What the core charged since it was made: its instructions, its eighths (the instructions', the exceptions' entries'),
/// and of those the memory's fold. A census, not state: a load starts it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Census {
    /// The instructions.
    pub insns: u64,
    /// Their eighths of a cycle, exception entries included.
    pub units: u64,
    /// The eighths of them that are the memory's fold.
    pub fold: u64,
}

/// The ARM decode classes, by `ngfxe_isa_arm::arm_index`.
static ARM_CLASSES: [ArmClass; 0x1000] = {
    let mut t = [ArmClass::Ill; 0x1000];
    let mut i = 0;
    while i < 0x1000 {
        t[i] = ArmClass::of_index(i as u16);
        i += 1;
    }
    t
};

/// The Thumb decode classes, by `ngfxe_isa_arm::thumb_index`.
static THUMB_CLASSES: [ThumbClass; 0x400] = {
    let mut t = [ThumbClass::Ill; 0x400];
    let mut i = 0;
    while i < 0x400 {
        t[i] = ThumbClass::of_index(i as u16);
        i += 1;
    }
    t
};

/// The architectural registers.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ArchRegs {
    /// The current mode's registers.
    pub r: [u32; 16],
    /// CPSR.
    pub cpsr: u32,
    /// The current mode's SPSR.
    pub spsr: u32,
    /// The banked registers of the modes not current, by bank ([`select_bank`](regs::select_bank)):
    /// `[r13, r14, r8, r9, r10, r11, r12]`, slots 2–6 for the User and FIQ banks only.
    pub banked: [[u32; 7]; 6],
    /// The banked SPSRs, by bank.
    pub banked_spsr: [u32; 6],
    /// The mode whose registers `r` holds: the CPSR's mode once an instruction is done.
    pub bank_mode: u32,
}

/// The counts a run keeps; the state section saves them.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ArchCounts {
    /// Instructions run (prefetch aborts taken in an instruction's place included).
    pub steps: u64,
    /// Undefined instructions taken (coprocessor and BKPT included).
    pub undef: u64,
    /// SWIs taken.
    pub swi: u64,
    /// Prefetch aborts taken.
    pub pabt: u64,
    /// Data aborts taken.
    pub dabt: u64,
    /// IRQs taken.
    pub irq: u64,
    /// FIQs taken.
    pub fiq: u64,
    /// The last abort taken.
    pub last_abort: CpuAbort,
}

/// The fetch window: virtual addresses `va ..= va + mask` fetch from bus region `id` at offset `pc + delta`, each
/// instruction there costing `fold` eighths of a cycle more.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Window {
    va: u32,
    mask: u32,
    delta: u32,
    id: u32,
    generation: u32,
    privileged: bool,
    fold: u32,
    /// What added to a virtual address of the window gives its physical one.
    physical: u32,
}

impl Window {
    /// No window: nothing fits it.
    const NONE: Self = Self {
        va: u32::MAX,
        mask: 0,
        delta: 0,
        id: 0,
        generation: 0,
        privileged: false,
        fold: 0,
        physical: 0,
    };
}

/// [`Arm::code_line`] for no line: no line's address.
const NO_LINE: u32 = 1;

/// What an instruction's fetch gives: its word, or the prefetch abort's fault (`Err(None)`: the bus's refusal).
pub(crate) type Fetched = Result<u32, Option<Fault>>;

/// What a regime lag keeps ([`CoreVariant::REGIME_LAG`]): the instructions fetched before a control write moved the
/// translation, run in order from `pc`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Prefetched {
    /// How many are kept (0: none).
    pub(crate) count: u8,
    /// The next one's address.
    pub(crate) pc: u32,
    /// Their fetches, the next one's first.
    pub(crate) slots: [Fetched; REGIME_LAG_MAX as usize],
}

impl Prefetched {
    /// Nothing kept.
    pub(crate) const NONE: Self = Self {
        count: 0,
        pc: 0,
        slots: [Ok(0); REGIME_LAG_MAX as usize],
    };

    /// The fetch kept for `va`, if one is.
    fn at(&self, va: u32) -> Option<Fetched> {
        let off = va.wrapping_sub(self.pc);
        if !off.is_multiple_of(4) || off / 4 >= u32::from(self.count) {
            return None;
        }
        self.slots.get((off / 4) as usize).copied()
    }

    /// The next fetch kept, taken, when it is `pc`'s. The last one taken leaves [`Prefetched::NONE`], so a state saves
    /// the same bytes however it came to keep nothing.
    fn take(&mut self, pc: u32) -> Option<Fetched> {
        if self.count == 0 || pc != self.pc {
            return None;
        }
        let f = self.slots[0];
        self.slots.rotate_left(1);
        if let Some(last) = self.slots.last_mut() {
            *last = Ok(0);
        }
        self.count -= 1;
        self.pc = pc.wrapping_add(4);
        if self.count == 0 {
            *self = Self::NONE;
        }
        Some(f)
    }
}

/// A data access's abort, noted by the access and taken after the instruction.
#[derive(Copy, Clone, Debug)]
pub(crate) struct DataAbort {
    pub(crate) va: u32,
    pub(crate) size: u8,
    pub(crate) write: bool,
    /// The MMU's fault; `None` for the bus's refusal (an external abort).
    pub(crate) fault: Option<Fault>,
}

/// The architecture core of variant `V` on bus `B`.
pub struct Arm<V: CoreVariant, B: ArmBus> {
    pub(crate) regs: ArchRegs,
    pub(crate) mmu: V::Mmu,
    pub(crate) cp15: V::Cp15,
    pub(crate) caches: V::Caches,
    /// The line the last instruction came from, held by the instruction cache since; [`NO_LINE`] for none. Not state.
    code_line: u32,
    /// The eighths the executing instruction has waited for memory so far, with caches. Not state.
    pub(crate) stall: u32,
    pub(crate) counts: ArchCounts,
    /// Waiting for an interrupt (a coprocessor's wait).
    pub(crate) waiting: bool,
    /// The executing instruction's address.
    pub(crate) exec_pc: u32,
    /// The instruction wrote r15 (a branch, a load, an exception).
    pub(crate) branched: bool,
    /// The instruction's data abort, if one of its accesses was refused.
    pub(crate) dabt: Option<DataAbort>,
    /// The coprocessor's writes since the core was made ([`ArchEvents::cp_writes`]). Not state.
    pub(crate) cp_writes: u64,
    /// The writes to another mode's registers since the core was made ([`ArchEvents::bank_writes`]). Not state.
    pub(crate) bank_writes: u64,
    /// The cycles the executing instruction adds to its class's: a multiply's early termination. Not state.
    pub(crate) extra: u32,
    /// The executing instruction became an exception's entry (an undefined instruction, `SWI`): it costs
    /// `arm9::TRAP` whatever its class. Not state.
    pub(crate) trapped: bool,
    /// The eighths the last instruction took (its cycles and its fetch's fold; a data abort's entry), which
    /// [`processor`] adds to the clock's count. Not state.
    pub(crate) took: u32,
    /// What the core charged ([`Census`]). Not state.
    pub(crate) census: Census,
    window: Window,
    pub(crate) run: processor::RunState,
    /// What the regime lag keeps (always nothing without one).
    pub(crate) prefetched: Prefetched,
    _b: PhantomData<B>,
}

impl<V: CoreVariant, B: ArmBus> core::fmt::Debug for Arm<V, B> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Arm")
            .field("regs", &self.regs)
            .field("counts", &self.counts)
            .field("waiting", &self.waiting)
            .finish_non_exhaustive()
    }
}

impl<V: CoreVariant, B: ArmBus> Default for Arm<V, B> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: CoreVariant, B: ArmBus> Arm<V, B> {
    /// A core as the part comes out of reset at 0, before its first fetch. A variant whose regime lag is past
    /// [`REGIME_LAG_MAX`] is refused at build time:
    ///
    /// ```compile_fail
    /// use ngfxe_cpu_arm::mgba::lst1::ReplayBus;
    /// use ngfxe_cpu_arm::{Arm, CoreVariant, Endian, NoCaches, NoCoprocessor, NoMmu};
    ///
    /// struct Deep;
    /// impl CoreVariant for Deep {
    ///     const ENDIAN: Endian = Endian::Little;
    ///     const REGIME_LAG: u8 = 3;
    ///     type Mmu = NoMmu;
    ///     type Cp15 = NoCoprocessor;
    ///     type Caches = NoCaches;
    /// }
    /// let _ = Arm::<Deep, ReplayBus>::new();
    /// ```
    #[must_use]
    pub fn new() -> Self {
        const {
            assert!(
                V::REGIME_LAG <= REGIME_LAG_MAX,
                "a regime lag of at most REGIME_LAG_MAX instructions"
            )
        };
        let mut c = Self {
            regs: ArchRegs::default(),
            mmu: V::Mmu::default(),
            cp15: V::Cp15::default(),
            caches: V::Caches::default(),
            code_line: NO_LINE,
            stall: 0,
            counts: ArchCounts::default(),
            waiting: false,
            exec_pc: 0,
            branched: false,
            dabt: None,
            cp_writes: 0,
            bank_writes: 0,
            extra: 0,
            trapped: false,
            took: 0,
            census: Census::default(),
            window: Window::NONE,
            run: processor::RunState::default(),
            prefetched: Prefetched::NONE,
            _b: PhantomData,
        };
        c.reset_registers(0);
        c
    }

    /// The registers, raw.
    #[must_use]
    pub fn regs(&self) -> &ArchRegs {
        &self.regs
    }

    /// The registers, raw, for a harness. A mode change must go through [`Arm::set_cpsr`].
    pub fn regs_mut(&mut self) -> &mut ArchRegs {
        &mut self.regs
    }

    /// The MMU.
    #[must_use]
    pub fn mmu(&self) -> &V::Mmu {
        &self.mmu
    }

    /// The MMU, raw.
    pub fn mmu_mut(&mut self) -> &mut V::Mmu {
        &mut self.mmu
    }

    /// The system control coprocessor.
    #[must_use]
    pub fn cp15(&self) -> &V::Cp15 {
        &self.cp15
    }

    /// The counts.
    #[must_use]
    pub fn counts(&self) -> &ArchCounts {
        &self.counts
    }

    /// What the core charged since it was made or loaded ([`Census`]).
    #[must_use]
    pub fn census(&self) -> &Census {
        &self.census
    }

    /// The eighths of a cycle each instruction of the current fetch window costs beyond its cycles: the memory's fold
    /// (0 with no window).
    #[must_use]
    pub fn fold(&self) -> u32 {
        self.window.fold
    }

    /// Register `i` of the current mode.
    #[must_use]
    #[inline]
    pub fn gpr(&self, i: usize) -> u32 {
        self.regs.r[i & 15]
    }

    /// Sets register `i` of the current mode.
    #[inline]
    pub fn set_gpr(&mut self, i: usize, v: u32) {
        self.regs.r[i & 15] = v;
    }

    /// The address of the next instruction.
    #[must_use]
    #[inline]
    pub fn pc(&self) -> u32 {
        self.regs.r[PC]
    }

    /// CPSR.
    #[must_use]
    #[inline]
    pub fn cpsr(&self) -> u32 {
        self.regs.cpsr
    }

    /// The current mode's SPSR.
    #[must_use]
    #[inline]
    pub fn spsr(&self) -> u32 {
        self.regs.spsr
    }

    /// Thumb state.
    #[must_use]
    #[inline]
    pub fn is_thumb(&self) -> bool {
        self.regs.cpsr & psr::T != 0
    }

    /// Whether the core waits for an interrupt.
    #[must_use]
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// Puts the core in its wait, as the coprocessor's wait does: it executes nothing more until an interrupt input is
    /// asserted, whether or not the CPSR masks it. For a SoC whose clock stop its interrupts end.
    pub fn wait_for_interrupt(&mut self) {
        self.waiting = true;
    }

    /// Sets the CPSR, its mode's registers banked in.
    pub fn set_cpsr(&mut self, v: u32) {
        self.switch_bank(v & psr::MODE);
        self.regs.cpsr = v;
    }

    /// The caches: which lines are held.
    #[must_use]
    pub fn caches(&self) -> &V::Caches {
        &self.caches
    }

    /// Drops the fetch window: the next fetch derives it again.
    pub fn drop_window(&mut self) {
        self.window = Window::NONE;
        self.code_line = NO_LINE;
    }

    // ------------------------------------------------------------------------------------------------------------
    // modes

    /// Banks in mode `m`'s registers; the CPSR is untouched.
    pub(crate) fn switch_bank(&mut self, m: u32) {
        let r = &mut self.regs;
        if m == r.bank_mode {
            return;
        }
        regs::switch_bank(&mut r.r, &mut r.spsr, &mut r.banked, &mut r.banked_spsr, r.bank_mode, m);
        r.bank_mode = m;
    }

    /// Whether the current mode is privileged.
    #[inline(always)]
    pub(crate) fn privileged(&self) -> bool {
        self.regs.cpsr & psr::MODE != mode::USER
    }

    /// The CPSR restored from the SPSR (an exception return), when the mode has one.
    pub(crate) fn restore_cpsr(&mut self) {
        if mode_has_spsr(self.regs.cpsr & psr::MODE) {
            let s = self.regs.spsr;
            self.set_cpsr(s);
        }
    }

    // ------------------------------------------------------------------------------------------------------------
    // exceptions

    /// Enters mode `m` at vector `vec` with LR `lr`, as an exception does.
    pub(crate) fn enter(&mut self, m: u32, vec: u32, lr: u32, fiq: bool) {
        let old = self.regs.cpsr;
        self.switch_bank(m);
        self.regs.spsr = old;
        let mut cpsr = (old & !(psr::MODE | psr::T)) | m | psr::I;
        if fiq {
            cpsr |= psr::F;
        }
        self.regs.cpsr = cpsr;
        self.regs.r[LR] = lr;
        self.regs.r[PC] = self.cp15.vectors() | vec;
        self.branched = true;
        self.waiting = false;
        // the pipeline refills from the vector: what the regime lag keeps is not run
        if V::REGIME_LAG > 0 {
            self.prefetched = Prefetched::NONE;
        }
    }

    /// The registers as a reset leaves them, r15 at `entry`.
    pub(crate) fn reset_registers(&mut self, entry: u32) {
        self.regs = ArchRegs {
            bank_mode: mode::SUPERVISOR,
            cpsr: mode::SUPERVISOR | psr::I | psr::F,
            ..ArchRegs::default()
        };
        self.regs.r[PC] = entry;
        self.waiting = false;
        self.dabt = None;
        self.drop_window();
        self.prefetched = Prefetched::NONE;
    }

    /// A reset of the part, entering at `entry` (the reset vector, or where a boot stage hands over). The counts are
    /// kept.
    pub fn reset(&mut self, entry: u32) {
        self.mmu = V::Mmu::default();
        self.cp15.reset();
        self.caches.reset();
        self.reset_registers(entry);
    }

    /// The undefined instruction exception, from the executing instruction (LR = the next instruction).
    pub(crate) fn undefined(&mut self) {
        self.counts.undef += 1;
        self.trapped = true;
        let next = self.exec_pc.wrapping_add(self.width());
        self.enter(mode::UNDEFINED, vector::UNDEF, next, false);
    }

    /// SWI, from the executing instruction (LR = the next instruction).
    pub(crate) fn swi(&mut self) {
        self.counts.swi += 1;
        self.trapped = true;
        let next = self.exec_pc.wrapping_add(self.width());
        self.enter(mode::SUPERVISOR, vector::SWI, next, false);
    }

    /// IRQ at a boundary, unless CPSR.I masks it: LR = the next instruction + 4.
    pub fn take_irq(&mut self) -> bool {
        if self.regs.cpsr & psr::I != 0 {
            return false;
        }
        self.counts.irq += 1;
        let lr = self.regs.r[PC].wrapping_add(4);
        self.enter(mode::IRQ, vector::IRQ, lr, false);
        true
    }

    /// FIQ at a boundary, unless CPSR.F masks it: LR = the next instruction + 4; I and F set.
    pub fn take_fiq(&mut self) -> bool {
        if self.regs.cpsr & psr::F != 0 {
            return false;
        }
        self.counts.fiq += 1;
        let lr = self.regs.r[PC].wrapping_add(4);
        self.enter(mode::FIQ, vector::FIQ, lr, true);
        true
    }

    /// The width of the current state's instructions.
    #[inline(always)]
    pub(crate) fn width(&self) -> u32 {
        if self.regs.cpsr & psr::T != 0 { 2 } else { 4 }
    }

    /// Records the abort of access `a` by the instruction at `pc`, with its source text.
    fn abort_record(&mut self, bus: &mut B, pc: u32, a: DataAbort, prefetch: bool) {
        let mut r = CpuAbort {
            step: self.counts.steps,
            pc,
            addr: a.va,
            size: a.size,
            is_write: a.write,
            prefetch,
            thumb: self.regs.cpsr & psr::T != 0,
            mode: (self.regs.cpsr & psr::MODE) as u8,
            ..CpuAbort::default()
        };
        match a.fault {
            Some(f) => r.source.set(&format!("MMU fault, status {:#04x}", f.fsr())),
            None if prefetch => {
                let ctx = Origin {
                    pc: pc.wrapping_add(2 * self.width()),
                    lr: self.regs.r[LR],
                    mode: r.mode,
                };
                bus.fetch_fault_source(a.va, a.size, &ctx, &mut r.source);
            }
            None => bus.abort_source(&mut r.source),
        }
        self.counts.last_abort = r;
    }

    /// The prefetch abort, in the place of the instruction at `pc` (LR = `pc` + 4).
    #[cold]
    #[inline(never)]
    fn prefetch_abort(&mut self, bus: &mut B, pc: u32, fault: Option<Fault>) {
        bus.instruction_ends(|| self.ends());
        let a = DataAbort {
            va: pc,
            size: self.width() as u8,
            write: false,
            fault,
        };
        self.abort_record(bus, pc, a, true);
        self.counts.pabt += 1;
        self.enter(mode::ABORT, vector::PABT, pc.wrapping_add(4), false);
    }

    /// The data abort after the instruction at `exec_pc` (LR = its address + 8).
    #[cold]
    #[inline(never)]
    fn data_abort(&mut self, bus: &mut B, a: DataAbort) {
        let pc = self.exec_pc;
        if a.fault.is_none() {
            // the bus refused it: an external abort, recorded as the part records one
            self.mmu.record(
                Fault {
                    status: Fault::EXTERNAL_SECTION,
                    domain: 0,
                },
                a.va,
            );
        }
        self.abort_record(bus, pc, a, false);
        self.counts.dabt += 1;
        self.enter(mode::ABORT, vector::DABT, pc.wrapping_add(8), false);
    }

    // ------------------------------------------------------------------------------------------------------------
    // the fetch

    /// Derives the window around `pc`: `Err` with the MMU's fault, or `Ok(false)` when the bus has no executable
    /// region there.
    #[cold]
    #[inline(never)]
    fn derive(&mut self, bus: &mut B, pc: u32, privileged: bool) -> Result<bool, Fault> {
        let page = self.mmu.fetch(bus, pc, privileged)?;
        let pa = page.pa_of(pc);
        let Some(r) = bus.fetch_region(pa) else {
            return Ok(false);
        };
        let (pa_base, mask) = r.bounded(pa, page.mask);
        let va = pc & !mask;
        self.window = Window {
            va,
            mask,
            delta: pa_base.wrapping_sub(r.base).wrapping_sub(va),
            id: r.id,
            generation: self.mmu.generation(),
            privileged,
            fold: u32::from(r.waits.seq16),
            physical: pa_base.wrapping_sub(va),
        };
        Ok(true)
    }

    /// The instruction at `a` in the current state, read through the fetch window as it stands (no window derived, no
    /// bus access): `None` past the window or outside the 1 KiB block of `from` (`arm9::BLOCK`).
    #[inline]
    fn peek(&mut self, bus: &mut B, from: u32, a: u32, thumb: bool) -> Option<u32> {
        let w = &self.window;
        if !arm9::same_block(from, a) || a.wrapping_sub(w.va) > w.mask {
            return None;
        }
        let off = a.wrapping_add(w.delta);
        Some(if thumb {
            u32::from(V::ENDIAN.half(bus.fetch16(w.id, off)))
        } else {
            V::ENDIAN.word(bus.fetch32(w.id, off))
        })
    }

    /// The interlock cycles load `l`, the instruction at `pc`, costs before the instructions after it in memory
    /// (`ngfxe_isa_arm::arm9::interlock`): none where they lie outside its 1 KiB block or the fetch window.
    #[inline(never)]
    fn interlock(&mut self, bus: &mut B, pc: u32, l: arm9::Load, thumb: bool) -> u32 {
        let w = if thumb { 2 } else { 4 };
        let uses = |op: u32| {
            if thumb {
                arm9::thumb_uses_of(op as u16)
            } else {
                arm9::arm_uses(op, ARM_CLASSES[ngfxe_isa_arm::arm_index(op) as usize & 0xFFF])
            }
        };
        let Some(next) = self.peek(bus, pc, pc.wrapping_add(w), thumb).map(uses) else {
            return 0;
        };
        let then = if arm9::reads_then(l, next) {
            self.peek(bus, pc, pc.wrapping_add(2 * w), thumb).map(uses)
        } else {
            None
        };
        arm9::interlock(l, next, then)
    }

    /// The instruction at `pc` in the current state, or the prefetch abort's fault (`Err(None)`: the bus's refusal).
    #[inline(always)]
    fn fetch(&mut self, bus: &mut B, pc: u32, thumb: bool) -> Result<u32, Option<Fault>> {
        let privileged = self.privileged();
        let w = &self.window;
        if pc.wrapping_sub(w.va) > w.mask || w.generation != self.mmu.generation() || w.privileged != privileged {
            match self.derive(bus, pc, privileged) {
                Ok(true) => {}
                Ok(false) => return Err(None),
                Err(f) => return Err(Some(f)),
            }
        }
        let off = pc.wrapping_add(self.window.delta);
        Ok(if thumb {
            u32::from(V::ENDIAN.half(bus.fetch16(self.window.id, off)))
        } else {
            V::ENDIAN.word(bus.fetch32(self.window.id, off))
        })
    }

    /// The instruction at `pc` from what the regime lag keeps, when it is the next one kept and the state is ARM's;
    /// else what is kept is dropped (the core went elsewhere) and `pc` is fetched. Whether it was one kept.
    #[cold]
    #[inline(never)]
    fn take_prefetched(&mut self, bus: &mut B, pc: u32, thumb: bool) -> (Fetched, bool) {
        if !thumb && let Some(f) = self.prefetched.take(pc) {
            return (f, true);
        }
        self.prefetched = Prefetched::NONE;
        (self.fetch(bus, pc, thumb), false)
    }

    /// The regime lag's instructions after the executing `MCR`, as the pipeline holds them while it executes: those
    /// still kept from an earlier control write, then fetched now, under the translation its write has not yet moved.
    #[cold]
    #[inline(never)]
    pub(crate) fn prefetch(&mut self, bus: &mut B) -> Prefetched {
        let first = self.exec_pc.wrapping_add(4);
        let mut p = Prefetched {
            count: V::REGIME_LAG,
            pc: first,
            ..Prefetched::NONE
        };
        for (k, slot) in p.slots.iter_mut().take(usize::from(V::REGIME_LAG)).enumerate() {
            let va = first.wrapping_add(4 * k as u32);
            *slot = match self.prefetched.at(va) {
                Some(f) => f,
                None => self.fetch(bus, va, false),
            };
        }
        p
    }

    // ------------------------------------------------------------------------------------------------------------
    // the step

    /// Runs one instruction, or its prefetch abort in its place, and takes a data abort after it; what it took is
    /// [`Arm::took`]'s. The caller delivers interrupts and keeps time ([`processor`]).
    #[inline]
    pub fn step(&mut self, bus: &mut B) -> StepResult {
        let pc = self.regs.r[PC];
        let thumb = self.regs.cpsr & psr::T != 0;
        self.counts.steps = self.counts.steps.wrapping_add(1);
        let (fetched, kept) = if V::REGIME_LAG > 0 && self.prefetched.count != 0 {
            self.take_prefetched(bus, pc, thumb)
        } else {
            (self.fetch(bus, pc, thumb), false)
        };
        let op = match fetched {
            Ok(op) => op,
            Err(fault) => {
                self.exec_pc = pc;
                self.prefetch_abort(bus, pc, fault);
                self.charge(arm9::ENTRY * UNITS, 0);
                return StepResult::PrefetchAbort;
            }
        };
        // the fold of the window the instruction came from (a regime it changes drops the window)
        let fold = self.window.fold;
        if V::Caches::PRESENT {
            self.stall = 0;
            // one kept came before the write that ended the regime: the next one fetched asks for its line
            if pc & !(V::Caches::LINE - 1) != self.code_line && !kept {
                self.code_waits(bus, pc, self.window.physical);
            }
        }
        self.exec_pc = pc;
        self.branched = false;
        self.extra = 0;
        self.trapped = false;
        let cycles = if thumb {
            self.regs.r[PC] = pc.wrapping_add(4);
            let class = THUMB_CLASSES[(op >> 6) as usize & 0x3FF];
            self.exec_thumb(bus, op, class);
            let taken = self.branched;
            if !self.branched {
                self.regs.r[PC] = pc.wrapping_add(2);
            }
            self.cycles(bus, (pc, true), arm9::thumb_cycles(op as u16, class, taken), || {
                arm9::thumb_load(op as u16, class)
            })
        } else {
            self.regs.r[PC] = pc.wrapping_add(8);
            let cond = op >> 28;
            // the `NV` space runs nothing on ARMv4T
            let c = if cond == 0xE || (cond != 0xF && ngfxe_isa_arm::cond::passes(cond, self.regs.cpsr)) {
                let class = ARM_CLASSES[ngfxe_isa_arm::arm_index(op) as usize & 0xFFF];
                self.exec_arm(bus, op, class);
                self.cycles(bus, (pc, false), arm9::arm_cycles(op, class), || {
                    arm9::arm_load(op, class)
                })
            } else {
                arm9::FAILED
            };
            if !self.branched {
                self.regs.r[PC] = pc.wrapping_add(4);
            }
            c
        };
        // a taken branch refills the pipeline from its target: what the regime lag keeps is not run
        if V::REGIME_LAG > 0 && self.branched {
            self.prefetched = Prefetched::NONE;
        }
        let fold = if V::Caches::PRESENT { fold + self.stall } else { fold };
        if let Some(a) = self.dabt.take() {
            self.data_abort(bus, a);
            self.charge((cycles + arm9::ENTRY) * UNITS + fold, fold);
            return StepResult::DataAbort;
        }
        self.charge(cycles * UNITS + fold, fold);
        StepResult::Ran
    }

    // ------------------------------------------------------------------------------------------------------------
    // the memory's waits, with caches

    /// The core waits for a read outside that costs `cost`, after the writes the buffer still holds.
    fn waits_for_read(&mut self, cost: Cost) {
        let now = self.run.since + u64::from(self.stall);
        let done = self.run.outside.max(now) + u64::from(cost.whole());
        self.run.outside = done;
        self.stall += (done - now) as u32;
    }

    /// Writes outside that cost `cost` together: the core waits while more than `room` of them is still to be made.
    fn waits_for_writes(&mut self, cost: u32, room: u32) {
        let now = self.run.since + u64::from(self.stall);
        let done = self.run.outside.max(now) + u64::from(cost);
        self.run.outside = done;
        self.stall += (done - now).saturating_sub(u64::from(room)) as u32;
    }

    /// The walk for `va`, whose translation TLB `side` does not hold.
    #[inline(never)]
    fn walk_waits<W: ArmBus>(&mut self, bus: &mut W, side: Side, va: u32) {
        let Some(w) = self.mmu.walk_of(va) else {
            return;
        };
        for at in core::iter::once(w.first).chain(w.second) {
            self.waits_for_read(bus.outside(at, Outside::Table));
        }
        self.caches.walked(side, self.mmu.modified(va), w.mask);
    }

    /// The instruction at `pc` comes from another line than the last one did, or from no line held; `physical` more is its
    /// physical address.
    #[inline(never)]
    fn code_waits<W: ArmBus>(&mut self, bus: &mut W, pc: u32, physical: u32) {
        let mva = self.mmu.modified(pc);
        if self.caches.ready(Use::Fetch, mva) {
            self.code_line = pc & !(V::Caches::LINE - 1);
            return;
        }
        if !self.caches.translated(Side::Code, mva) {
            self.walk_waits(bus, Side::Code, pc);
        }
        let asked = self.caches.fetch(mva);
        self.code_line = match asked {
            Some(Outside::Read) => NO_LINE,
            _ => pc & !(V::Caches::LINE - 1),
        };
        if let Some(access) = asked {
            let cost = bus.outside(pc.wrapping_add(physical), access);
            self.waits_for_read(cost);
        }
    }

    /// A data read at `va`, its physical address `pa`: what the data cache does not serve waits for the memory.
    #[inline(always)]
    pub(crate) fn load_waits<W: ArmBus>(&mut self, bus: &mut W, va: u32, pa: u32) {
        let mva = self.mmu.modified(va);
        if !self.caches.ready(Use::Load, mva) {
            self.load_asks(bus, va, mva, pa, 0);
        }
    }

    /// A read at `va` that is not ready, and with it the `more` words behind it in its line where each is a read of its
    /// own: how many of them it made.
    #[inline(never)]
    fn load_asks<W: ArmBus>(&mut self, bus: &mut W, va: u32, mva: u32, pa: u32, more: u32) -> u32 {
        if !self.caches.translated(Side::Data, mva) {
            self.walk_waits(bus, Side::Data, va);
        }
        if self.caches.serves(mva) {
            return 0;
        }
        match self.caches.load(mva, pa, self.mmu.page_bits()) {
            Load::Line(replaced) => {
                self.waits_for_read(bus.outside(pa, Outside::Line));
                if let Some(frame) = replaced {
                    self.line_out(bus, frame);
                }
                0
            }
            Load::Single => {
                for k in 0..=more {
                    self.waits_for_read(bus.outside(pa + 4 * k, Outside::Read));
                }
                more
            }
        }
    }

    /// A data write at `va`, its physical address `pa`: what leaves the data cache waits for room in the write buffer, or
    /// for its end.
    #[inline(always)]
    pub(crate) fn store_waits<W: ArmBus>(&mut self, bus: &mut W, va: u32, pa: u32) {
        let mva = self.mmu.modified(va);
        if !self.caches.ready(Use::Store, mva) {
            self.store_asks(bus, va, mva, pa, 0);
        }
    }

    /// A write at `va` that is not ready, and with it the `more` words behind it in its line where the line does not
    /// keep them: how many of them it made.
    #[inline(never)]
    fn store_asks<W: ArmBus>(&mut self, bus: &mut W, va: u32, mva: u32, pa: u32, more: u32) -> u32 {
        if !self.caches.translated(Side::Data, mva) {
            self.walk_waits(bus, Side::Data, va);
        }
        let Store::Out { buffered } = self.caches.store(mva, self.mmu.page_bits()) else {
            return 0;
        };
        // a write that goes outside leaves the caches as the first did
        for k in 0..=more {
            let cost = bus.outside(pa + 4 * k, Outside::Write);
            let room = if buffered { V::Caches::BUFFER * cost.takes } else { 0 };
            self.waits_for_writes(cost.whole(), room);
        }
        more
    }

    /// The dirty line at physical address `frame` goes outside through the write buffer.
    fn line_out<W: ArmBus>(&mut self, bus: &mut W, frame: u32) {
        let word = bus.outside(frame, Outside::Write);
        let line = word.opens + V::Caches::LINE / 4 * word.takes;
        self.waits_for_writes(line, V::Caches::BUFFER * word.takes);
    }

    /// The coprocessor took a write to `reg`: the caches' part of it.
    pub(crate) fn cache_order<W: ArmBus>(&mut self, bus: &mut W, reg: CpReg, value: u32) {
        self.code_line = NO_LINE;
        // the lines go out one after the other, each waiting for room
        let (mut done, room) = (self.run.outside, u64::from(V::Caches::BUFFER));
        let now = self.run.since + u64::from(self.stall);
        let mut at = now;
        let drains = self.caches.written(reg, value, &mut |frame| {
            let word = bus.outside(frame, Outside::Write);
            done = done.max(at) + u64::from(word.opens + V::Caches::LINE / 4 * word.takes);
            at = at.max(done.saturating_sub(room * u64::from(word.takes)));
        });
        if drains {
            at = at.max(done);
        }
        self.run.outside = done;
        self.stall += (at - now) as u32;
    }

    /// The cycles of the executed instruction at `pc` in its state (`thumb`): its class's `class` and what it added (a
    /// multiply's `m`), its load's interlock (`load`, where the load completed), or an exception's entry's in its
    /// place.
    #[inline(always)]
    fn cycles(
        &mut self,
        bus: &mut B,
        (pc, thumb): (u32, bool),
        class: u32,
        load: impl FnOnce() -> Option<arm9::Load>,
    ) -> u32 {
        if self.trapped {
            return arm9::TRAP;
        }
        let c = class + self.extra;
        match load() {
            Some(l) if self.dabt.is_none() => c + self.interlock(bus, pc, l, thumb),
            _ => c,
        }
    }

    /// The last instruction took `units` eighths, `fold` of them the memory's.
    #[inline(always)]
    fn charge(&mut self, units: u32, fold: u32) {
        self.took = units;
        let c = &mut self.census;
        c.insns = c.insns.wrapping_add(1);
        c.units = c.units.wrapping_add(u64::from(units));
        c.fold = c.fold.wrapping_add(u64::from(fold));
    }

    /// The eighths of a cycle the last instruction took ([`Arm::step`]): its cycles, its fetch's fold, a data abort's
    /// entry after it, a prefetch abort's in its place.
    #[must_use]
    pub fn took(&self) -> u32 {
        self.took
    }
}
