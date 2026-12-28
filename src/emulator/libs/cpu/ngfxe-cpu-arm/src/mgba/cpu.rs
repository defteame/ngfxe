// SPDX-License-Identifier: MPL-2.0

//! The core: mGBA's `ARMCore` state and lifecycle (`arm.c`, `isa-inlines.h`: MPL-2.0, Copyright (c) 2013-2014 Jeffrey
//! Pfau) with the binding's latches, fetch window, exception hooks and step, ported to Rust with mGBA's copyright kept.

use alloc::boxed::Box;
use alloc::vec;
use core::marker::PhantomData;

use crate::abort::CpuAbort;
use crate::bus::{FetchRegion, WaitStates};
use crate::cp::Coprocessor;
use crate::mgba::MgbaBus;
use crate::mgba::processor::{Pending, RunState};
use crate::mgba::records::{CpuInsn, SWI_IMMS, SwiEvent};
use crate::mgba::tripwire::Tripwire;
use crate::mgba::{exec_arm, exec_thumb};
use crate::mmu::Mmu;
use crate::regs::{self, LR, PC, StepResult, mode, psr, vector};
use crate::variant::{CoreVariant, Endian};
use ngfxe_emu_core::Origin;

/// The size of the page a refused fetch parks on: [`BRANCH_SELF`] over and over, in the variant's byte order
/// ([`branch_self`]).
const SENTINEL_SIZE: u32 = 256;
/// The window id of the sentinel page.
pub(crate) const SENTINEL: u32 = u32::MAX;
/// The sentinel page's wait states: one of each.
const SENTINEL_WAITS: WaitStates = WaitStates {
    seq16: 1,
    nonseq16: 1,
    seq32: 1,
    nonseq32: 1,
};

/// `B .`: an ARM branch to itself, the word of the page a refused fetch parks on.
pub const BRANCH_SELF: u32 = 0xEAFF_FFFE;

/// [`BRANCH_SELF`] in byte order `e`, so a fetch in that order reads `B .` (the bus's sentinel lays the same bytes).
#[must_use]
#[inline(always)]
const fn branch_self(e: Endian) -> [u8; 4] {
    match e {
        Endian::Big => BRANCH_SELF.to_be_bytes(),
        Endian::Little => BRANCH_SELF.to_le_bytes(),
    }
}

/// The fields of mGBA's `struct ARMCore` the machine can observe.
///
/// `gprs` is the current mode's view; `banked_registers[bank]` holds `[r13, r14, r8, r9, r10, r11, r12]` of the
/// modes not current (slots 2–6 for the User and FIQ banks only), stale for the current one, as mGBA keeps them.
///
/// Nothing in the machine reads `cycles`, `nextEvent` or `shifterOperand`; the `cpu` section saves them as the
/// binding leaves them. Every state switch sets `nextEvent` to `cycles`; the binding's event hook around each step
/// sets it to `cycles + 1`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MgbaCore {
    /// The registers of the current mode; `gprs[15]` leads the pending instruction by one width between steps.
    pub gprs: [u32; 16],
    /// CPSR.
    pub cpsr: u32,
    /// The current mode's SPSR slot.
    pub spsr: u32,
    /// `halted` (only ever cleared).
    pub halted: i32,
    /// The banked registers, by bank.
    pub banked_registers: [[u32; 7]; 6],
    /// The banked SPSRs, by bank.
    pub banked_spsrs: [u32; 6],
    /// The shifter's carry-out as mGBA computes it in every ARM data-processing instruction (0, 1, or −1 where
    /// mGBA stores `ARM_SIGN` of a signed value); ARM `MULS`/`MLAS` set C from it.
    pub shifter_carry_out: i32,
    /// The two-entry prefetch: `prefetch[0]` is the pending instruction.
    pub prefetch: [u32; 2],
    /// `executionMode`: Thumb.
    pub thumb: bool,
    /// `privilegeMode` (may disagree with `cpsr` inside `LDM^`/`STM^`/`LDRT`, as in mGBA).
    pub privilege_mode: u32,
    /// `cycles`: each instruction's `currentCycles` and each exception entry's refill, at the fetch window's wait
    /// states, rebased to 0 past [`CYCLE_REBASE_AT`].
    pub cycles: i32,
    /// `nextEvent`.
    pub next_event: i32,
    /// `shifterOperand`: the last data-processing instruction's second operand.
    pub shifter_operand: u32,
}

/// Where the binding's event hook pulls `cycles` back to 0: long before `cycles + 1` could wrap.
pub const CYCLE_REBASE_AT: i32 = 0x4000_0000;

/// The fetch window's cycle charges, precomputed from mGBA's cached wait states (`arm.h` `ARMMemory.active*Cycles*`).
/// Each is the `i32` the unsigned fields' difference wraps to (`N − S` may be negative).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Active {
    /// `ARM_PREFETCH_CYCLES`, `1 + S32`.
    prefetch32: i32,
    /// `THUMB_PREFETCH_CYCLES`, `1 + S16`.
    prefetch16: i32,
    /// A 32-bit data access's `N32 − S32`.
    data32: i32,
    /// A Thumb data access's `N16 − S16`.
    data16: i32,
    /// `ARMWritePC`'s `2 + N32 + S32`.
    refill32: i32,
    /// `ThumbWritePC`'s `2 + N16 + S16`.
    refill16: i32,
}

impl Active {
    #[inline(always)]
    const fn of(w: WaitStates) -> Self {
        let (s16, n16, s32, n32) = (w.seq16 as i32, w.nonseq16 as i32, w.seq32 as i32, w.nonseq32 as i32);
        Self {
            prefetch32: 1 + s32,
            prefetch16: 1 + s16,
            data32: n32 - s32,
            data16: n16 - s16,
            refill32: 2 + n32 + s32,
            refill16: 2 + n16 + s16,
        }
    }
}

/// The fetch window (`activeRegion`, `activeMask` and their cached wait states), re-derived at each write of the PC.
/// Its fields move together; a load drops only the region.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Window {
    /// `memory.activeMask`.
    pub(crate) mask: u32,
    /// Its backing: a bus region id, or [`SENTINEL`].
    pub(crate) id: u32,
    /// Its region; `None` for the sentinel, or until derived.
    pub(crate) region: Option<FetchRegion>,
    /// Its charges.
    pub(crate) waits: Active,
}

/// The binding's latches and counters that are saved state.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Binding {
    /// A prefetch abort is latched for the next boundary.
    pub pending_pabt: bool,
    /// The address the latched fetch was refused at.
    pub pabt_addr: u32,
    /// Exactly the two stub CP15 opcodes are no-ops (off by default).
    pub cp15_noop: bool,
    /// How often the CP15 no-op fired.
    pub n_cp15_hits: u64,
    /// `--swi-nop` \[debug\]: a SWI completes with nothing entered.
    pub swi_nop: bool,
    /// The last SWI taken.
    pub last_swi: SwiEvent,
    /// The distinct SWI immediates seen.
    pub swi_imm: [u32; SWI_IMMS],
    /// How often each was seen.
    pub swi_imm_n: [u64; SWI_IMMS],
    /// Immediates past the table.
    pub n_swi_other: u64,
    /// Undefined instructions taken (BKPT and coprocessor included).
    pub n_undef: u64,
    /// SWIs taken.
    pub n_swi: u64,
    /// Fetches parked on the sentinel.
    pub n_fetch_sentinel: u64,
    /// The tripwire.
    pub trip: Tripwire,
    /// Data aborts taken.
    pub n_dabt: u64,
    /// Prefetch aborts taken.
    pub n_pabt: u64,
    /// The first abort taken.
    pub first_abort: CpuAbort,
    /// The last abort taken.
    pub last_abort: CpuAbort,
    /// `--abort-at` \[debug\]: the first data access at or after this step is refused (0 = off).
    pub inject_dabt_at: u64,
    /// `--abort-at STEP:fetch` \[debug\]: the instruction fetched at or after this step is refused (0 = off).
    pub inject_pabt_at: u64,
    /// The latched prefetch abort is an injected one.
    pub pabt_injected: bool,
}

/// The instruction in flight inside [`Arm7tdmi::step`] (empty at every boundary).
#[derive(Clone, Debug, Default)]
pub(crate) struct InFlight {
    pub(crate) in_step: bool,
    pub(crate) step_pc: u32,
    pub(crate) step_op: u32,
    pub(crate) step_cpsr: u32,
    pub(crate) step_thumb: bool,
    pub(crate) step_class: CpuInsn,
    pub(crate) dabt: bool,
    pub(crate) dabt_info: CpuAbort,
    pub(crate) dabt_regs: [u32; 16],
    /// The machine step the instruction runs at.
    pub(crate) steps: u64,
}

/// An instruction's handler, ARM or Thumb; it returns the instruction's `currentCycles`.
pub(crate) type Handler<V, B> = fn(&mut Arm7tdmi<V, B>, &mut B, u32) -> i32;

/// The ARM core of variant `V` on bus `B`.
pub struct Arm7tdmi<V: CoreVariant, B: MgbaBus> {
    pub(crate) core: MgbaCore,
    pub(crate) bind: Binding,
    pub(crate) fly: InFlight,
    /// The fetch window.
    pub(crate) win: Window,
    /// The machine-facing state.
    pub(crate) run: RunState,
    /// Bumped at every switch of the banked registers ([`Arm7tdmi::set_privilege_mode`]); the MCU lead's marks take
    /// the other banks only when it moved (`crate::mgba::lead`). Not state.
    pub(crate) bank_gen: u32,
    /// Bumped whenever the tripwire's checks leave their in-line path, where a form's count can move; the marks take
    /// the form counts only when it moved. Not state.
    pub(crate) trip_gen: u32,
    /// The code pages (`crate::mgba::code`). Not state.
    pub(crate) code: crate::mgba::code::CodePages,
    /// The decoded block cache (`crate::mgba::blocks`). Not state.
    pub(crate) blocks: crate::mgba::blocks::Blocks<V, B>,
    arm_table: Box<[Handler<V, B>; 0x1000]>,
    thumb_table: Box<[Handler<V, B>; 0x400]>,
    _v: PhantomData<V>,
}

impl<V: CoreVariant, B: MgbaBus> core::fmt::Debug for Arm7tdmi<V, B> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Arm7tdmi")
            .field("core", &self.core)
            .field("bind", &self.bind)
            .field("active_mask", &self.win.mask)
            .field("window", &self.win.id)
            .field("fetch_r", &self.win.region)
            .finish_non_exhaustive()
    }
}

impl<V: CoreVariant, B: MgbaBus> Default for Arm7tdmi<V, B> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// A core with its dispatch tables built: not reset, every counter zero, the fetch window empty (reset derives it).
    ///
    /// A variant whose MMU translates, that has a coprocessor or a regime lag, is refused at build time (mGBA's core
    /// translates nothing, asks no coprocessor and keeps its own prefetch):
    ///
    /// ```compile_fail
    /// use ngfxe_cpu_arm::mgba::lst1::ReplayBus;
    /// use ngfxe_cpu_arm::mgba::Arm7tdmi;
    /// use ngfxe_cpu_arm::mmu::{Access, Fault, Page};
    /// use ngfxe_cpu_arm::{ArmBus, CoreVariant, Endian, Mmu, NoCaches, NoCoprocessor};
    ///
    /// #[derive(Clone, Default)]
    /// struct Translates;
    /// impl Mmu for Translates {
    ///     const TRANSLATES: bool = true;
    ///     fn data<B: ArmBus>(&mut self, _: &mut B, va: u32, _: Access) -> Result<u32, Fault> { Ok(va) }
    ///     fn fetch<B: ArmBus>(&mut self, _: &mut B, _: u32, _: bool) -> Result<Page, Fault> { Ok(Page::FLAT) }
    ///     fn record(&mut self, _: Fault, _: u32) {}
    ///     fn generation(&self) -> u32 { 0 }
    /// }
    /// struct WithMmu;
    /// impl CoreVariant for WithMmu {
    ///     const ENDIAN: Endian = Endian::Big;
    ///     type Mmu = Translates;
    ///     type Cp15 = NoCoprocessor;
    ///     type Caches = NoCaches;
    /// }
    /// let _ = Arm7tdmi::<WithMmu, ReplayBus>::new();
    /// ```
    ///
    /// ```compile_fail
    /// use ngfxe_cpu_arm::mgba::lst1::ReplayBus;
    /// use ngfxe_cpu_arm::mgba::Arm7tdmi;
    /// use ngfxe_cpu_arm::{Coprocessor, CoreVariant, CpReg, CpWrite, Endian, NoCaches, NoMmu};
    ///
    /// #[derive(Clone, Default)]
    /// struct Answers;
    /// impl Coprocessor<NoMmu> for Answers {
    ///     fn read(&mut self, _: &NoMmu, _: CpReg, _: bool) -> Option<u32> { Some(0) }
    ///     fn write(&mut self, _: &mut NoMmu, _: CpReg, _: u32, _: bool) -> Option<CpWrite> { Some(CpWrite::Done) }
    /// }
    /// struct WithCp15;
    /// impl CoreVariant for WithCp15 {
    ///     const ENDIAN: Endian = Endian::Big;
    ///     type Mmu = NoMmu;
    ///     type Cp15 = Answers;
    ///     type Caches = NoCaches;
    /// }
    /// let _ = Arm7tdmi::<WithCp15, ReplayBus>::new();
    /// ```
    ///
    /// ```compile_fail
    /// use ngfxe_cpu_arm::mgba::lst1::ReplayBus;
    /// use ngfxe_cpu_arm::mgba::Arm7tdmi;
    /// use ngfxe_cpu_arm::{CoreVariant, Endian, NoCaches, NoCoprocessor, NoMmu};
    ///
    /// struct Lags;
    /// impl CoreVariant for Lags {
    ///     const ENDIAN: Endian = Endian::Big;
    ///     const REGIME_LAG: u8 = 2;
    ///     type Mmu = NoMmu;
    ///     type Cp15 = NoCoprocessor;
    ///     type Caches = NoCaches;
    /// }
    /// let _ = Arm7tdmi::<Lags, ReplayBus>::new();
    /// ```
    #[must_use]
    pub fn new() -> Self {
        const { assert!(!V::Mmu::TRANSLATES, "the mGBA core runs on a variant without an MMU") };
        const {
            assert!(
                !V::Cp15::PRESENT,
                "the mGBA core runs on a variant without a coprocessor"
            )
        };
        const {
            assert!(
                V::REGIME_LAG == 0,
                "the mGBA core runs on a variant without a regime lag"
            )
        };
        let arm: Box<[Handler<V, B>]> = vec![exec_arm::ill as Handler<V, B>; 0x1000].into_boxed_slice();
        let mut arm_table: Box<[Handler<V, B>; 0x1000]> = match arm.try_into() {
            Ok(t) => t,
            Err(_) => unreachable!("the vector has 4096 entries"),
        };
        exec_arm::build_table(&mut arm_table);
        let thumb: Box<[Handler<V, B>]> = vec![exec_thumb::ill as Handler<V, B>; 0x400].into_boxed_slice();
        let mut thumb_table: Box<[Handler<V, B>; 0x400]> = match thumb.try_into() {
            Ok(t) => t,
            Err(_) => unreachable!("the vector has 1024 entries"),
        };
        exec_thumb::build_table(&mut thumb_table);
        Self {
            core: MgbaCore::default(),
            bind: Binding::default(),
            fly: InFlight::default(),
            win: Window {
                mask: 0,
                id: SENTINEL,
                region: None,
                waits: Active::default(),
            },
            run: RunState::default(),
            bank_gen: 0,
            trip_gen: 0,
            code: crate::mgba::code::CodePages::default(),
            blocks: crate::mgba::blocks::Blocks::<V, B>::new(),
            arm_table,
            thumb_table,
            _v: PhantomData,
        }
    }

    /// mGBA's state.
    #[must_use]
    pub fn core(&self) -> &MgbaCore {
        &self.core
    }

    /// mGBA's state, raw, for tests and harnesses; nothing is re-derived. A runner that restores the core uses
    /// [`Arm7tdmi::land`] or [`Arm7tdmi::set_iteration`] instead.
    pub fn core_mut(&mut self) -> &mut MgbaCore {
        &mut self.core
    }

    /// The binding's latches and counters.
    #[must_use]
    pub fn binding(&self) -> &Binding {
        &self.bind
    }

    /// The binding's latches and counters, raw, for the debug switches (`--swi-nop`, `--abort-at`) and tests; nothing
    /// is re-derived.
    pub fn binding_mut(&mut self) -> &mut Binding {
        &mut self.bind
    }

    /// The tripwire.
    #[must_use]
    pub fn trip(&self) -> &Tripwire {
        &self.bind.trip
    }

    /// `memory.activeMask`.
    #[must_use]
    pub fn active_mask(&self) -> u32 {
        self.win.mask
    }

    /// The region the fetch window shows (`None`: the sentinel, or not derived yet).
    #[must_use]
    pub fn fetch_region(&self) -> Option<FetchRegion> {
        self.win.region
    }

    /// Sets the fetch window without deriving it (a harness's `activeRegion`/`activeMask`): `None` is the sentinel.
    pub fn set_fetch_window(&mut self, region: Option<FetchRegion>, active_mask: u32) {
        self.win.id = region.map_or(SENTINEL, |r| r.id);
        self.win.waits = Active::of(region.map_or(SENTINEL_WAITS, |r| r.waits));
        self.win.region = region;
        self.win.mask = active_mask;
    }

    /// `cycles += c` (mGBA's `int32_t`, wrapping).
    #[inline(always)]
    pub(crate) fn add_cycles(&mut self, c: i32) {
        self.core.cycles = self.core.cycles.wrapping_add(c);
    }

    /// `ARM_PREFETCH_CYCLES`: `1 + activeSeqCycles32` at the window the instruction starts in.
    #[inline(always)]
    pub(crate) fn prefetch_cycles_32(&self) -> i32 {
        self.win.waits.prefetch32
    }

    /// `THUMB_PREFETCH_CYCLES`: `1 + activeSeqCycles16`.
    #[inline(always)]
    pub(crate) fn prefetch_cycles_16(&self) -> i32 {
        self.win.waits.prefetch16
    }

    /// `ARMWritePC`'s refill: `2 + activeNonseqCycles32 + activeSeqCycles32` at the window.
    #[inline(always)]
    pub(crate) fn refill_cycles_32(&self) -> i32 {
        self.win.waits.refill32
    }

    /// `ThumbWritePC`'s refill: `2 + activeNonseqCycles16 + activeSeqCycles16`.
    #[inline(always)]
    pub(crate) fn refill_cycles_16(&self) -> i32 {
        self.win.waits.refill16
    }

    /// A 32-bit data access's `activeNonseqCycles32 - activeSeqCycles32`.
    #[inline(always)]
    pub(crate) fn data_cycles_32(&self) -> i32 {
        self.win.waits.data32
    }

    /// A Thumb data access's `activeNonseqCycles16 - activeSeqCycles16`.
    #[inline(always)]
    pub(crate) fn data_cycles_16(&self) -> i32 {
        self.win.waits.data16
    }

    /// The binding's event hook before an instruction (`while (cycles >= nextEvent) irqh.processEvents(cpu)`), due
    /// only after an exception entry, a prefetch abort, a reset or a load moved `cycles` or `nextEvent`.
    #[inline(always)]
    pub(crate) fn events_before(&mut self) {
        if self.core.cycles >= self.core.next_event {
            self.process_events();
        }
    }

    /// `irqh.processEvents`: `cycles` back to 0 past [`CYCLE_REBASE_AT`] or below 0, then `nextEvent = cycles + 1`,
    /// which ends the caller's loop at once.
    #[cold]
    #[inline(never)]
    fn process_events(&mut self) {
        // `cycles >= CYCLE_REBASE_AT || cycles < 0`, in one compare
        if self.core.cycles as u32 >= CYCLE_REBASE_AT as u32 {
            self.core.cycles = 0;
        }
        self.core.next_event = self.core.cycles + 1;
    }

    /// `cycles += currentCycles`, then the event hook after the instruction, due whenever the step before left
    /// `nextEvent = cycles + 1` (every instruction adds at least one).
    #[inline(always)]
    pub(crate) fn events_after(&mut self, current: i32) {
        let cycles = self.core.cycles.wrapping_add(current);
        if cycles >= self.core.next_event {
            let cycles = if cycles as u32 >= CYCLE_REBASE_AT as u32 {
                0
            } else {
                cycles
            };
            self.core.cycles = cycles;
            self.core.next_event = cycles + 1;
        } else {
            self.core.cycles = cycles;
        }
    }

    /// Register `i` as the current mode sees it.
    #[must_use]
    #[inline]
    pub fn gpr(&self, i: usize) -> u32 {
        self.core.gprs[i & 15]
    }

    /// Sets register `i` of the current mode (raw: writing r15 refills nothing).
    #[inline]
    pub fn set_gpr(&mut self, i: usize, v: u32) {
        self.core.gprs[i & 15] = v;
    }

    /// CPSR.
    #[must_use]
    #[inline]
    pub fn cpsr(&self) -> u32 {
        self.core.cpsr
    }

    /// The current mode's SPSR slot.
    #[must_use]
    #[inline]
    pub fn spsr(&self) -> u32 {
        self.core.spsr
    }

    /// Thumb state (`executionMode`).
    #[must_use]
    #[inline]
    pub fn is_thumb(&self) -> bool {
        self.core.thumb
    }

    /// The address of the instruction the next step executes. Between steps mGBA's PC leads it by one width (4 ARM, 2
    /// Thumb), not the architectural two.
    #[must_use]
    #[inline]
    pub fn exec_pc(&self) -> u32 {
        self.core.gprs[PC].wrapping_sub(self.width()) & !1
    }

    /// The width of the current state's instructions: 2 Thumb, 4 ARM.
    #[inline(always)]
    pub(crate) fn width(&self) -> u32 {
        if self.core.thumb { 2 } else { 4 }
    }

    /// Whether the next [`Arm7tdmi::step`] takes a prefetch abort instead of running an instruction.
    #[must_use]
    #[inline]
    pub fn pabt_due(&self, steps: u64) -> bool {
        self.bind.pending_pabt || (self.bind.inject_pabt_at != 0 && steps >= self.bind.inject_pabt_at)
    }

    // ------------------------------------------------------------------------------------------------------------
    // the access's origin and the fetch window

    #[inline(always)]
    pub(crate) fn ctx(&self) -> Origin {
        Origin {
            pc: self.core.gprs[PC],
            lr: self.core.gprs[LR],
            mode: self.core.privilege_mode as u8,
        }
    }

    /// `LOAD_32(dst, off, activeRegion)`.
    #[inline(always)]
    pub(crate) fn fetch32(&mut self, bus: &mut B, off: u32) -> u32 {
        let bytes = if self.win.id == SENTINEL {
            sentinel4(off, branch_self(V::ENDIAN))
        } else {
            bus.fetch32(self.win.id, off)
        };
        V::ENDIAN.word(bytes)
    }

    /// `LOAD_16(dst, off, activeRegion)`.
    #[inline(always)]
    pub(crate) fn fetch16(&mut self, bus: &mut B, off: u32) -> u32 {
        let bytes = if self.win.id == SENTINEL {
            let w = sentinel4(off, branch_self(V::ENDIAN));
            [w[0], w[1]]
        } else {
            bus.fetch16(self.win.id, off)
        };
        u32::from(V::ENDIAN.half(bytes))
    }

    /// `setActiveRegion`: the fetch window at `addr` (kept when `addr` is inside it), or the sentinel with a prefetch
    /// abort latched.
    pub(crate) fn set_active_region(&mut self, bus: &mut B, addr: u32) {
        if let Some(f) = self.win.region
            && f.contains(addr)
        {
            self.bind.pending_pabt = false;
            return;
        }
        match bus.fetch_region(addr) {
            None => {
                self.win.id = SENTINEL;
                self.win.mask = SENTINEL_SIZE - 1;
                self.win.waits = Active::of(SENTINEL_WAITS);
                self.bind.pending_pabt = true;
                self.bind.pabt_addr = addr;
                self.bind.n_fetch_sentinel += 1;
                self.win.region = None;
            }
            Some(r) => {
                self.bind.pending_pabt = false;
                self.win.id = r.id;
                self.win.mask = r.mask;
                self.win.waits = Active::of(r.waits);
                self.win.region = Some(r);
            }
        }
    }

    /// `ARMWritePC`, dropping the PC's low two bits (mGBA's drops bit 0 alone; an ARMv4T `LDM` to the PC does not
    /// interwork). Returns the refill's `2 + N32 + S32` at the new window.
    pub(crate) fn arm_write_pc(&mut self, bus: &mut B) -> i32 {
        let pc = self.core.gprs[PC] & !3;
        self.refill_at(bus, pc, false);
        self.win.waits.refill32
    }

    /// `ThumbWritePC`: `2 + N16 + S16`.
    pub(crate) fn thumb_write_pc(&mut self, bus: &mut B) -> i32 {
        let pc = self.core.gprs[PC] & !1;
        self.refill_at(bus, pc, true);
        self.win.waits.refill16
    }

    /// The pipeline refilled at `pc` with instructions of state `thumb`: the fetch window derived there (kept when
    /// `pc` is inside it), both prefetch words fetched, `r15` one width ahead. No alignment, no cycles: the caller's.
    #[inline(always)]
    fn refill_at(&mut self, bus: &mut B, pc: u32, thumb: bool) {
        self.set_active_region(bus, pc);
        let next = if thumb {
            self.core.prefetch[0] = self.fetch16(bus, pc & self.win.mask);
            let n = pc.wrapping_add(2);
            self.core.prefetch[1] = self.fetch16(bus, n & self.win.mask);
            n
        } else {
            self.core.prefetch[0] = self.fetch32(bus, pc & self.win.mask);
            let n = pc.wrapping_add(4);
            self.core.prefetch[1] = self.fetch32(bus, n & self.win.mask);
            n
        };
        self.core.gprs[PC] = next;
    }

    /// The write-PC of the current state, and its cycles.
    #[inline]
    pub(crate) fn write_pc(&mut self, bus: &mut B) -> i32 {
        if self.core.thumb {
            self.thumb_write_pc(bus)
        } else {
            self.arm_write_pc(bus)
        }
    }

    /// Refills the pipeline at the current `r15` in the current state, charging no cycles: for a harness that set the
    /// registers itself.
    pub fn refill(&mut self, bus: &mut B) {
        let _ = self.write_pc(bus);
    }

    // ------------------------------------------------------------------------------------------------------------
    // modes

    /// `ARMSetPrivilegeMode`: switch the banked registers and the SPSR slot; the CPSR is not touched.
    pub fn set_privilege_mode(&mut self, m: u32) {
        let c = &mut self.core;
        if m == c.privilege_mode {
            return;
        }
        let from = c.privilege_mode;
        if regs::switch_bank(
            &mut c.gprs,
            &mut c.spsr,
            &mut c.banked_registers,
            &mut c.banked_spsrs,
            from,
            m,
        ) {
            self.bank_gen = self.bank_gen.wrapping_add(1);
        }
        c.privilege_mode = m;
    }

    /// `_ARMSetMode`: the execution state, the CPSR's T bit and the fetch mask's bit 1; `nextEvent = cycles`.
    #[inline]
    pub(crate) fn set_exec_mode(&mut self, thumb: bool) {
        if thumb == self.core.thumb {
            return;
        }
        self.flip_state(thumb);
        self.core.next_event = self.core.cycles;
    }

    /// The execution state `thumb`, the CPSR's T bit and the fetch mask's bit 1 with it: `_ARMSetMode`'s switch,
    /// without its `nextEvent`.
    #[inline(always)]
    fn flip_state(&mut self, thumb: bool) {
        self.core.thumb = thumb;
        if thumb {
            self.core.cpsr |= psr::T;
            self.win.mask |= 2;
        } else {
            self.core.cpsr &= !psr::T;
            self.win.mask &= !2;
        }
    }

    /// `_ARMReadCPSR`: the execution state and privilege mode follow the CPSR.
    #[inline]
    pub(crate) fn read_cpsr(&mut self) {
        self.set_exec_mode(self.core.cpsr & psr::T != 0);
        self.set_privilege_mode(self.core.cpsr & psr::MODE);
    }

    /// `cpu->cpsr.priv = m`.
    #[inline]
    fn set_cpsr_mode(&mut self, m: u32) {
        self.core.cpsr = (self.core.cpsr & !psr::MODE) | (m & psr::MODE);
    }

    // ------------------------------------------------------------------------------------------------------------
    // exceptions (arm.c, with the FIQ entry mGBA lacks and the DCT-4's reset state)

    /// `ARMReset`, into Supervisor with I = F = 1 (mGBA's resets into System with both enabled), then the binding's
    /// reset: the entry point in ARM state. The binding's counters survive; the latch and the last SWI do not.
    pub fn reset(&mut self, bus: &mut B, entry: u32) {
        self.reset_registers();
        self.reset_refill(bus, entry);
    }

    /// The part of the reset that needs no bus: every register, the latch, the last SWI (`ARMReset` up to its
    /// first `ARMWritePC`).
    pub(crate) fn reset_registers(&mut self) {
        self.bind.pending_pabt = false;
        self.bind.pabt_injected = false;
        self.bind.last_swi = SwiEvent::default();
        let c = &mut self.core;
        c.gprs = [0; 16];
        c.banked_registers = [[0; 7]; 6];
        c.banked_spsrs = [0; 6];
        c.privilege_mode = mode::SUPERVISOR;
        c.cpsr = mode::SUPERVISOR | psr::I | psr::F;
        c.spsr = 0;
        c.shifter_operand = 0;
        c.shifter_carry_out = 0;
        c.thumb = true;
        c.halted = 0;
        self.set_exec_mode(false);
        // ARMReset zeroes both after its ARMWritePC, whose cycles it drops
        self.core.cycles = 0;
        self.core.next_event = 0;
        self.fly = InFlight::default();
        self.run.pending = Pending::None;
        self.run.window_stale = false;
        self.run.bps.clear_resume();
        // the code pages (not state) drop whole (`crate::mgba::code`)
        self.drop_code();
    }

    /// The rest: `ARMReset`'s `ARMWritePC` at 0 (a window derived there, a sentinel counted if nothing executable
    /// decodes 0; its cycles dropped), then the binding's at the entry, whose cycles count.
    pub(crate) fn reset_refill(&mut self, bus: &mut B, entry: u32) {
        self.core.gprs[PC] = 0;
        let _ = self.arm_write_pc(bus);
        self.core.gprs[PC] = entry;
        let c = self.arm_write_pc(bus);
        self.add_cycles(c);
    }

    /// The entry mGBA's `ARMRaise*` functions share: mode `m`, LR, PC = `vec` in ARM state and the refill, then
    /// SPSR = the old CPSR and `mask` set.
    fn enter(&mut self, bus: &mut B, m: u32, vec: u32, lr: u32, mask: u32) {
        let cpsr = self.core.cpsr;
        self.set_privilege_mode(m);
        self.set_cpsr_mode(m);
        self.core.gprs[LR] = lr;
        self.core.gprs[PC] = vec;
        self.set_exec_mode(false);
        let c = self.arm_write_pc(bus);
        self.add_cycles(c);
        self.core.spsr = cpsr;
        self.core.cpsr |= mask;
    }

    /// `ARMRaiseIRQ`: taken unless CPSR.I is set; LR = the pending instruction + 4.
    pub fn raise_irq(&mut self, bus: &mut B) {
        if self.core.cpsr & psr::I != 0 {
            return;
        }
        let lr = self.core.gprs[PC].wrapping_sub(self.width()).wrapping_add(4);
        self.enter(bus, mode::IRQ, vector::IRQ, lr, psr::I);
        self.core.halted = 0;
    }

    /// The FIQ entry, which mGBA lacks (the GBA has no FIQ source): taken unless CPSR.F is set; masks both I and F.
    pub fn raise_fiq(&mut self, bus: &mut B) {
        if self.core.cpsr & psr::F != 0 {
            return;
        }
        let lr = self.core.gprs[PC].wrapping_sub(self.width()).wrapping_add(4);
        self.enter(bus, mode::FIQ, vector::FIQ, lr, psr::I | psr::F);
        self.core.halted = 0;
    }

    /// The runner's FIQ delivery: `ARMRaiseFIQ` and the tripwire's SPSR shadow.
    pub fn take_fiq(&mut self, bus: &mut B) {
        self.raise_fiq(bus);
        self.bind.trip.exception(mode::FIQ);
    }

    /// The runner's IRQ delivery: `ARMRaiseIRQ` and the tripwire's SPSR shadow.
    pub fn take_irq(&mut self, bus: &mut B) {
        self.raise_irq(bus);
        self.bind.trip.exception(mode::IRQ);
    }

    /// `ARMRaiseSWI`: LR = the next instruction (called while the SWI executes).
    pub(crate) fn raise_swi(&mut self, bus: &mut B) {
        let lr = self.core.gprs[PC].wrapping_sub(self.width());
        self.enter(bus, mode::SUPERVISOR, vector::SWI, lr, psr::I);
    }

    /// `ARMRaiseUndefined`: LR = the next instruction (called while the instruction executes).
    pub(crate) fn raise_undefined(&mut self, bus: &mut B) {
        let lr = self.core.gprs[PC].wrapping_sub(self.width());
        self.enter(bus, mode::UNDEFINED, vector::UNDEF, lr, psr::I);
    }

    /// The abort entry: Abort mode, SPSR = CPSR, I set, F kept, ARM state, LR = `lr`, PC = `vec`.
    fn take_abort(&mut self, bus: &mut B, lr: u32, vec: u32) {
        self.enter(bus, mode::ABORT, vec, lr, psr::I);
        self.core.halted = 0;
        self.bind.trip.exception(mode::ABORT);
    }

    fn count_abort(&mut self, a: &CpuAbort) {
        if a.prefetch {
            self.bind.n_pabt += 1;
        } else {
            self.bind.n_dabt += 1;
        }
        if self.bind.n_dabt + self.bind.n_pabt == 1 {
            self.bind.first_abort = *a;
        }
        self.bind.last_abort = *a;
    }

    /// The prefetch abort: the instruction about to run was fetched from a refused address, and the abort is taken in
    /// its place (LR = its address + 4).
    #[cold]
    #[inline(never)]
    fn take_pabt(&mut self, bus: &mut B, pc: u32, thumb: bool, steps: u64) -> StepResult {
        let mut a = CpuAbort {
            step: steps,
            pc,
            addr: pc,
            size: if thumb { 2 } else { 4 },
            prefetch: true,
            thumb,
            mode: (self.core.cpsr & 0x1F) as u8,
            ..CpuAbort::default()
        };
        if self.bind.pabt_injected {
            a.source.set(INJECT_SOURCE);
        } else {
            let ac = self.ctx();
            bus.fetch_fault_source(pc, a.size, &ac, &mut a.source);
        }
        self.bind.pabt_injected = false;
        self.bind.pending_pabt = false;
        self.take_abort(bus, pc.wrapping_add(4), vector::PABT);
        self.count_abort(&a);
        StepResult::PrefetchAbort
    }

    // ------------------------------------------------------------------------------------------------------------
    // the step

    /// One instruction with its aborts, at machine step `steps` (stamped on abort records and tripwire hits). Call at
    /// an instruction boundary after the interrupts due there were delivered: FIQ and IRQ outrank a prefetch abort; a
    /// data abort outranks both and is taken at once.
    #[inline]
    pub fn step(&mut self, bus: &mut B, steps: u64) -> StepResult {
        let thumb = self.core.thumb;
        let pc = self.exec_pc();
        if self.bind.inject_pabt_at != 0 && steps >= self.bind.inject_pabt_at {
            self.bind.inject_pabt_at = 0;
            self.bind.pending_pabt = true;
            self.bind.pabt_addr = pc;
            self.bind.pabt_injected = true;
        }
        if self.bind.pending_pabt {
            return self.take_pabt(bus, pc, thumb, steps);
        }
        self.fly.in_step = true;
        self.fly.step_pc = pc;
        self.fly.step_op = self.core.prefetch[0];
        self.fly.step_thumb = thumb;
        self.fly.step_cpsr = self.core.cpsr;
        self.fly.dabt = false;
        self.fly.steps = steps;
        // ARMRun with the binding's event hook called directly, before the instruction and after it
        self.events_before();
        let c = if thumb {
            self.thumb_step(bus)
        } else {
            self.arm_step(bus)
        };
        self.events_after(c);
        self.fly.in_step = false;
        if !self.fly.dabt {
            return StepResult::Ran;
        }
        self.finish_dabt(bus)
    }

    /// The data abort after the instruction (the base-updated model).
    #[cold]
    #[inline(never)]
    fn finish_dabt(&mut self, bus: &mut B) -> StepResult {
        self.fly.dabt = false;
        if matches!(self.fly.step_class, CpuInsn::Load1 | CpuInsn::Swp) {
            self.core.gprs[..15].copy_from_slice(&self.fly.dabt_regs[..15]);
        }
        if self.core.cpsr != self.fly.step_cpsr {
            let p = self.fly.step_cpsr;
            self.set_privilege_mode(p & psr::MODE);
            self.core.cpsr = p;
            self.set_exec_mode(p & psr::T != 0);
        }
        let info = self.fly.dabt_info;
        self.take_abort(bus, info.pc.wrapping_add(8), vector::DABT);
        self.count_abort(&info);
        StepResult::DataAbort
    }

    /// `ARMStep`: the instruction's `currentCycles`, which the step adds to `cycles` at its end (a failed condition
    /// costs the prefetch).
    #[inline(always)]
    fn arm_step(&mut self, bus: &mut B) -> i32 {
        let opcode = self.core.prefetch[0];
        self.core.prefetch[0] = self.core.prefetch[1];
        self.core.gprs[PC] = self.core.gprs[PC].wrapping_add(4);
        let off = self.core.gprs[PC] & self.win.mask;
        self.core.prefetch[1] = self.fetch32(bus, off);
        let cond = opcode >> 28;
        if cond != 0xE && !ngfxe_isa_arm::cond::passes(cond, self.core.cpsr) {
            return self.prefetch_cycles_32();
        }
        let f = self.arm_table[ngfxe_isa_arm::arm_index(opcode) as usize & 0xFFF];
        f(self, bus, opcode)
    }

    /// `ThumbStep`: the instruction's `currentCycles`.
    #[inline(always)]
    fn thumb_step(&mut self, bus: &mut B) -> i32 {
        let opcode = self.core.prefetch[0];
        self.core.prefetch[0] = self.core.prefetch[1];
        self.core.gprs[PC] = self.core.gprs[PC].wrapping_add(2);
        let off = self.core.gprs[PC] & self.win.mask;
        self.core.prefetch[1] = self.fetch16(bus, off);
        let f = self.thumb_table[(opcode >> 6) as usize & 0x3FF];
        f(self, bus, opcode)
    }

    /// The ARM handler of `opcode`.
    #[inline(always)]
    pub(crate) fn arm_handler(&self, opcode: u32) -> Handler<V, B> {
        self.arm_table[ngfxe_isa_arm::arm_index(opcode) as usize & 0xFFF]
    }

    /// The Thumb handler of `opcode`.
    #[inline(always)]
    pub(crate) fn thumb_handler(&self, opcode: u32) -> Handler<V, B> {
        self.thumb_table[(opcode >> 6) as usize & 0x3FF]
    }

    // ------------------------------------------------------------------------------------------------------------
    // the decoded block cache (`crate::mgba::blocks`)

    /// Turns the decoded block cache on or off at run time; the state is the same either way. Each change starts it
    /// empty; while on, it keeps the code pages on (`crate::mgba::code`).
    pub fn set_blocks(&mut self, on: bool) {
        self.blocks.set_on(on);
        self.code_users();
    }

    /// Whether it is on.
    #[must_use]
    pub fn blocks_on(&self) -> bool {
        self.blocks.on
    }

    /// Its counters (not state).
    #[must_use]
    pub fn block_stats(&self) -> crate::mgba::blocks::BlockStats {
        crate::mgba::blocks::BlockStats {
            steps: self.blocks.steps,
            ..self.blocks.cold.stats
        }
    }

    /// Drops every block when `generation`, the fetch view's (bumped by every region change), moved since they were
    /// made; the code pages stay. Call it after anything that may change the view, before the next
    /// [`Arm7tdmi::trip_step`].
    #[inline]
    pub fn follow_code_gen(&mut self, generation: u64) {
        let g = generation as u32;
        if self.blocks.on && g != self.blocks.cold.code_gen {
            self.blocks.cold.code_gen = g;
            if !self.blocks.cold.blocks.is_empty() {
                self.blocks.drop_all();
                self.blocks.cold.stats.regens += 1;
            }
        }
    }

    /// [`Arm7tdmi::trip_insn`] then [`Arm7tdmi::step`] at machine step `steps`, run from the decoded block cache
    /// (`crate::mgba::blocks`) with the same result. Call it with the cache on and no prefetch abort due
    /// ([`Arm7tdmi::pabt_due`]); a step with no block runs uncached.
    #[inline]
    pub fn trip_step(&mut self, bus: &mut B, steps: u64) -> StepResult {
        debug_assert!(self.blocks.on && !self.pabt_due(steps));
        let thumb = self.core.thumb;
        let pc = self.exec_pc();
        let c = self.blocks.cursor;
        let t = crate::mgba::blocks::tag(self.win.id, thumb);
        let at = if c.pc == pc && c.at < c.end && c.tag == t {
            c.at
        } else {
            match self.block_enter(bus, pc, t) {
                Some(at) => at,
                None => return self.trip_step_uncached(bus, steps),
            }
        };
        let e = self.blocks.arena[at as usize];
        let ahead = self.blocks.arena[at as usize + 2].word;
        // the instruction is the pipeline's word, as mGBA's; the block's decode only when it is that word
        let opcode = self.core.prefetch[0];
        let same = e.word == opcode;
        // the tripwire's look: `trip_insn`'s in-line answer from the block's, its full path otherwise
        if same && e.plain && !self.bind.trip.c_taint {
            if thumb {
                self.bind.trip.n_thumb += 1;
            } else {
                self.bind.trip.n_arm += 1;
            }
        } else {
            self.trip_insn(bus, steps);
        }
        // `step` with the fetch from the block: no prefetch abort is due (the caller's)
        self.fly.in_step = true;
        self.fly.step_pc = pc;
        self.fly.step_op = opcode;
        self.fly.step_thumb = thumb;
        self.fly.step_cpsr = self.core.cpsr;
        self.fly.dabt = false;
        self.fly.steps = steps;
        self.events_before();
        self.core.prefetch[0] = self.core.prefetch[1];
        self.core.prefetch[1] = ahead;
        let width = self.width();
        self.core.gprs[PC] = self.core.gprs[PC].wrapping_add(width);
        let f = if same {
            e.f
        } else if thumb {
            self.thumb_handler(opcode)
        } else {
            self.arm_handler(opcode)
        };
        let cond = opcode >> 28;
        let cy = if !thumb && cond != 0xE && !ngfxe_isa_arm::cond::passes(cond, self.core.cpsr) {
            self.prefetch_cycles_32()
        } else {
            f(self, bus, opcode)
        };
        self.events_after(cy);
        self.fly.in_step = false;
        self.blocks.steps += 1;
        // the next instruction of the block, unless the instruction wrote a code page (its store set `end` to 0) or
        // the PC (the next step stands elsewhere, or in another window)
        let c = &mut self.blocks.cursor;
        c.at = at + 1;
        c.pc = pc.wrapping_add(width);
        if !self.fly.dabt {
            return StepResult::Ran;
        }
        self.finish_dabt(bus)
    }

    /// [`Arm7tdmi::trip_step`] where the cursor does not go on: drops the blocks if code was written, then returns the
    /// first entry of the block at `pc`, found or made, with the cursor at its end; `None` where the window's code is
    /// not the cache's.
    #[inline(never)]
    fn block_enter(&mut self, bus: &mut B, pc: u32, t: u32) -> Option<u32> {
        if self.blocks.dirty {
            self.blocks.drop_all();
            self.blocks.cold.stats.drops += 1;
        }
        self.blocks.cold.stats.lookups += 1;
        let thumb = self.core.thumb;
        let blk = match self.blocks.find(pc, thumb, self.win.id) {
            Some(b) => b,
            None => self.make_block(bus, pc)?,
        };
        let b = self.blocks.cold.blocks[blk as usize];
        self.blocks.cursor.tag = t;
        self.blocks.cursor.end = b.at + b.n;
        Some(b.at)
    }

    /// [`Arm7tdmi::trip_step`] for a step the cache does not hold: the tripwire's look and the instruction as they run.
    #[cold]
    #[inline(never)]
    fn trip_step_uncached(&mut self, bus: &mut B, steps: u64) -> StepResult {
        self.blocks.cold.stats.declined += 1;
        self.blocks.cursor = crate::mgba::blocks::Cursor::NONE;
        self.trip_insn(bus, steps);
        self.step(bus, steps)
    }

    /// The tripwire's check of the instruction about to run, before [`Arm7tdmi::step`] unless a prefetch abort is due;
    /// first hits go to the bus. An instruction that can hit nothing is only counted, inline (`Tripwire::insn_plain`).
    #[inline(always)]
    pub fn trip_insn(&mut self, bus: &mut B, steps: u64) {
        if self.bind.trip.insn_plain(self.core.prefetch[0], self.core.thumb) {
            return;
        }
        self.trip_insn_full(bus, steps);
    }

    /// [`Arm7tdmi::trip_insn`] past its inline answer.
    #[inline(never)]
    fn trip_insn_full(&mut self, bus: &mut B, steps: u64) {
        self.trip_gen = self.trip_gen.wrapping_add(1);
        let pc = self.exec_pc();
        self.bind.trip.insn(
            self.core.prefetch[0],
            self.core.thumb,
            self.core.cpsr,
            &self.core.gprs,
            pc,
            steps,
        );
        self.announce(bus);
    }

    /// Hands the tripwire's first hits to the bus.
    #[inline(always)]
    pub(crate) fn announce(&mut self, bus: &mut B) {
        if self.bind.trip.has_pending() {
            for h in self.bind.trip.drain() {
                bus.trip_first_hit(&h);
            }
        }
    }

    // ------------------------------------------------------------------------------------------------------------
    // the binding's exception hooks

    /// The SWI, taken and recorded; `--swi-nop` skips the entry.
    pub(crate) fn swi_take(&mut self, bus: &mut B, imm: u32, thumb: bool) {
        let width: u32 = if thumb { 2 } else { 4 };
        let at = self.core.gprs[PC].wrapping_sub(2 * width);
        let b = &mut self.bind;
        b.n_swi += 1;
        b.last_swi = SwiEvent {
            seq: b.n_swi,
            pc: at,
            imm,
            r0: self.core.gprs[0],
            r1: self.core.gprs[1],
            ret: at.wrapping_add(width),
            mode: (self.core.cpsr & 0x1F) as u8,
            thumb,
        };
        let mut k = 0;
        while k < SWI_IMMS && b.swi_imm_n[k] != 0 && b.swi_imm[k] != imm {
            k += 1;
        }
        if k < SWI_IMMS {
            b.swi_imm[k] = imm;
            b.swi_imm_n[k] += 1;
        } else {
            b.n_swi_other += 1;
        }
        if b.swi_nop {
            return;
        }
        self.raise_swi(bus);
        self.bind.trip.exception(mode::SUPERVISOR);
    }

    /// `irqh.hitIllegal` (and `irqh.hitStub`): the undefined instruction exception, unless the CP15 no-op covers it.
    pub(crate) fn hit_illegal(&mut self, bus: &mut B, opcode: u32) {
        if self.bind.cp15_noop && (opcode == 0xEE07_0F1A || opcode == 0xEE07_0F9A) {
            self.bind.n_cp15_hits += 1;
            return;
        }
        self.bind.n_undef += 1;
        self.raise_undefined(bus);
        self.bind.trip.exception(mode::UNDEFINED);
    }

    /// BKPT is ARMv5: on the ARM7TDMI it is an undefined instruction, counted as one.
    pub(crate) fn bkpt_take(&mut self, bus: &mut B) {
        self.bind.n_undef += 1;
        self.raise_undefined(bus);
        self.bind.trip.exception(mode::UNDEFINED);
    }

    /// [`Arm7tdmi::land`]'s end: state `thumb` (the T bit and fetch mask as `_ARMSetMode` sets them) and a refill at
    /// `pc`, the next instruction, as a step leaves them. No cycles: the translated run counted them.
    pub(crate) fn xlat_land(&mut self, bus: &mut B, pc: u32, thumb: bool) {
        if thumb != self.core.thumb {
            self.flip_state(thumb);
        }
        self.refill_at(bus, pc, thumb);
    }

    /// Re-derives the fetch window from the PC after a state load, keeping the loaded latch and sentinel count.
    pub(crate) fn rederive_fetch_window(&mut self, bus: &mut B) {
        self.run.window_stale = false;
        let pabt = self.bind.pending_pabt;
        let pabt_addr = self.bind.pabt_addr;
        let n_sent = self.bind.n_fetch_sentinel;
        self.win.region = None;
        let pc = self.core.gprs[PC];
        self.set_active_region(bus, pc);
        self.bind.pending_pabt = pabt;
        self.bind.pabt_addr = pabt_addr;
        self.bind.n_fetch_sentinel = n_sent;
    }
}

/// The source of an injected abort.
pub(crate) const INJECT_SOURCE: &str = "injected by --abort-at [debug]";

/// Four bytes of the sentinel page at `off`, its word `word` (past the page: 0).
#[inline]
const fn sentinel4(off: u32, word: [u8; 4]) -> [u8; 4] {
    let mut out = [0u8; 4];
    let mut k = 0;
    while k < 4 {
        let i = off.wrapping_add(k as u32);
        if i < SENTINEL_SIZE {
            out[k] = word[(i & 3) as usize];
        }
        k += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_order_reads_its_branch_self_back_as_b_dot() {
        assert_eq!(branch_self(Endian::Big), [0xEA, 0xFF, 0xFF, 0xFE]);
        assert_eq!(branch_self(Endian::Little), [0xFE, 0xFF, 0xFF, 0xEA]);
        for e in [Endian::Big, Endian::Little] {
            assert_eq!(e.word(branch_self(e)), BRANCH_SELF, "{e:?}");
        }
    }
}
