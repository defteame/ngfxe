// SPDX-License-Identifier: MPL-2.0

//! The MPU's fabric ([`Fab`]): its view of the bus, the stores, the context and the models, the core's dispatch
//! (`ArmBus`), and the device phase.
//!
//! **An access's time.** The core runs on past the node's time in a batch (`crate::node`), and tells the bus when the
//! instruction that makes an access makes it; the access carries that time, to which the model it reaches catches up.
//! The batch ends right after such an instruction, and the device phase runs at that same time.
//!
//! **The device phase** at a time ([`Fab::device_phase`]) carries out what the last access asked of the chip (a clock,
//! a reset), gives each model due its turn, answers what the models sent out to the board, and moves what the system
//! DMA has to move, until nothing is left to do at that time.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::slice;

use ngfxe_cpu_arm::{Ack, ArmBus, Cost, Data, FIQ_LINE, FetchRegion, IRQ_LINE, Outside, SourceBuf, WaitStates};
use ngfxe_emu_bus::{Bus, Fidelity, Le, Rung, Stores, View};
use ngfxe_emu_core::pins::i2c::I2cTarget;
use ngfxe_emu_core::{
    AccessAttrs, AccessCtx, ClockDomain, Ctx, IrqInputs, MasterId, Origin, StepCrossing, StoreId, Stream, Time, Width,
};
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_ip_omap::omap1::clocks::{Orders, status};
use ngfxe_ip_omap::omap1::dsp::rom::Rom;
use ngfxe_ip_omap::omap1::i2c::Op;
use ngfxe_ip_omap::omap1::intc::{FIQ, IRQ};
use ngfxe_ip_omap::omap1::latches::{MOD_CONF_CTRL_0, MPUI_CTRL};

use crate::ahead::Log;
use crate::beside::Out;
use crate::bluetooth;
use crate::boot::{self, Boot};
use crate::clocks::Tree;
use crate::code::CodePages;
use crate::config::Start;
use crate::console::Console;
use crate::devs::{Devs, Sink};
use crate::dsp_bus::Pages;
use crate::dsp_run::{self, Core, Turn};
use crate::dsp_xlat::DspXlat;
use crate::images;
use crate::infrared;
use crate::keys::pulled_down;
use crate::late_rows::LateRows;
use crate::late_words::Late;
use crate::links::{self, Links};
use crate::map::{CONFIG, DSP_CLKM, MPUI, TRAFFIC};
use crate::screens::Picture;
use crate::sdram::{Rows, Sdram};
use crate::sound;
use crate::static_bus::Selects;

/// The fabric's known-limitations rows.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // a reset of the chip takes no time, and one of the MPU alone stops the run in words
    Fidelity {
        device: "chip-reset",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the system DMA moves a piece at one time, its transfer's end later
    Fidelity {
        device: "dma-move",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the SDRAM and the static memories' bus have waits, behind the MPU's caches; the on-chip memory's and a
    // peripheral's are none
    Fidelity {
        device: "memory-waits",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// Turns of the device phase at one time before it is called endless: more than any chain of the chip's blocks.
const TURNS: u32 = 256;

/// The last fetch region's store and offset.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct FetchCache {
    id: u32,
    store: StoreId,
    offset: u32,
}

/// What the MPU's last instruction left for a device phase, beside what [`Effects::touched`] says: that a whole one is
/// due.
///
/// [`Effects::touched`]: ngfxe_emu_core::Effects::touched
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub(crate) enum Needs {
    /// Nothing.
    #[default]
    Nothing,
    /// Nothing but the node's look at what is due next: the DSP came home ([`crate::beside`]).
    Look,
    /// The DSP is to be brought to the access's time, no more.
    Dsp,
    /// A near phase: the access reached a block that one looks at.
    Near,
}

/// The MPU's fabric.
pub struct Fab {
    /// The MPU's view, the DMA's too.
    pub view: View<Le>,
    /// The memories.
    pub stores: Stores,
    /// The context; its `now` is master ticks, the node's time.
    pub cx: Ctx,
    /// The models.
    pub d: Box<Devs>,
    /// The bus's observer.
    pub obs: Observer,
    /// The earliest time a model changes by itself, as the last device phase left it.
    pub due: Time,
    /// The same without the DSP and its own blocks.
    pub(crate) devs_due: Time,
    /// That without the codec's port, McBSP1, either.
    pub(crate) rest_due: Time,
    /// That without the blocks a near phase looks at.
    far_due: Time,
    /// What the last accesses left for the next phase.
    pub(crate) needs: Needs,
    /// The port's words that may be late ([`crate::late_words`]).
    pub(crate) late: Late,
    /// The rows of the DSP's DMA that may be late ([`crate::late_rows`]).
    pub(crate) late_rows: LateRows,
    /// The DSP did more than run its core on its memories since a phase last asked.
    pub(crate) dsp_moved: bool,
    /// The time the DSP's core ran here, awake, in ticks: never state.
    pub(crate) dsp_woke: u64,
    /// Whose steps [`StepCrossing`] is asked about.
    pub(crate) dsp_turn: Turn,
    /// The DSP's translator, where it is on ([`crate::dsp_xlat`]). Not state.
    pub(crate) dsp_xlat: Option<DspXlat>,
    /// The machine's side of a DSP that may run on a second fabric ([`crate::beside`]), where that is switched on. Not
    /// state.
    pub(crate) out: Option<Box<Out>>,
    /// The DSP is there now.
    pub(crate) dsp_out: bool,
    /// What the fabric notes, where it is the second one ([`crate::ahead`]).
    pub(crate) log: Option<Box<Log>>,
    /// What the DSP's own blocks do from then on while its core waits is not to be done: never but on a way back.
    pub(crate) holds: Time,
    /// The clocks the models have.
    pub tree: Tree,
    /// What the SDRAM takes, by those clocks.
    pub(crate) sdram: Sdram,
    /// The rows it has open.
    pub(crate) rows: Rows,
    /// What the static memories' bus takes, by those clocks and its registers. Not state.
    selects: Selects,
    /// The MPU's clock changed and the core has not been told.
    pub mpu_clock: Option<ClockDomain>,
    /// The clock manager gave the MPU its clock back, and the core has not been told.
    pub woken: bool,
    /// What each reset of the chip starts it with.
    pub(crate) boot: Boot,
    /// The chip was reset, and the core has not been told.
    pub(crate) restarted: bool,
    /// Why the run stops, in words, once it must.
    pub stop: Option<String>,
    /// The debug port's lines.
    pub console: Console,
    /// The DSP's core; out of here while it runs on the fabric.
    pub dsp: Option<Box<Core>>,
    /// The store of the DSP subsystem's RAM.
    pub(crate) dsp_ram: StoreId,
    /// The bytes of that RAM the DSP's own DMA wrote, `[from, to)` each, which its core has not been told of
    /// ([`Fab::dsp_sees_dma`]). Not state: a core that was loaded holds no code.
    pub(crate) dsp_dma_wrote: Vec<(u32, u32)>,
    /// What is known of the DSP's boot ROM.
    pub(crate) rom: Rom,
    /// Whether that ROM is in the DSP's map, as its core said last: looked up again before it goes on.
    pub(crate) dsp_has_rom: bool,
    /// The DSP's fetch its memory management unit refused last, and the cause.
    pub(crate) dsp_missed: Option<(u32, u16)>,
    /// Whether the DSP leaves out an instruction whose effect its core does not know, and goes on: no state, while the
    /// count of them is ([`State::left_out`](crate::dsp::State::left_out)).
    pub(crate) dsp_leaves_out: bool,
    /// The DSP stopped for good, which is why the run stops ([`Fab::stop`]): never saved, as the run is over.
    pub(crate) dsp_ended: bool,
    /// Where the DSP's pages lie.
    pub(crate) places: Pages,
    /// The pages of the MPU's translated code. Not state.
    pub(crate) code: CodePages,
    /// Whether the models' own lines are printed.
    pub prints: bool,
    /// Whether an access that moved nothing lets the run go on (`crate::quiet`): a run-time switch, never state.
    pub quiet: bool,
    /// The end of the MPU's batch, which such an access lies before.
    pub(crate) until: Time,
    /// The time of the last access that took the bus, never before the node's.
    at: Time,
    abort_source: &'static str,
    fetch: FetchCache,
}

impl Fab {
    /// A fabric over a view and its stores, its models at power-on.
    pub(crate) fn new(view: View<Le>, stores: Stores, cx: Ctx, d: Box<Devs>, boot: Boot, prints: bool) -> Fab {
        let tree = d.tree();
        let mut f = Fab {
            tree,
            sdram: tree.sdram(),
            rows: Rows::NONE,
            selects: Selects::default(),
            view,
            stores,
            cx,
            d,
            obs: Observer::new(),
            due: Time::ZERO,
            devs_due: Time::ZERO,
            rest_due: Time::ZERO,
            far_due: Time::ZERO,
            needs: Needs::Nothing,
            late: Late::default(),
            late_rows: LateRows::default(),
            dsp_moved: false,
            dsp_woke: 0,
            dsp_turn: Turn::None,
            dsp_xlat: None,
            out: None,
            dsp_out: false,
            log: None,
            holds: Time::NEVER,
            mpu_clock: None,
            woken: false,
            boot,
            restarted: false,
            stop: None,
            console: Console::default(),
            dsp: Some(dsp_run::core()),
            dsp_ram: StoreId(0),
            dsp_dma_wrote: Vec::new(),
            rom: Rom::new(),
            dsp_has_rom: true,
            dsp_missed: None,
            dsp_leaves_out: false,
            dsp_ended: false,
            places: Pages::default(),
            code: CodePages::default(),
            prints,
            quiet: true,
            until: Time::ZERO,
            at: Time::ZERO,
            abort_source: "",
            fetch: FetchCache {
                id: u32::MAX,
                store: StoreId(0),
                offset: 0,
            },
        };
        f.d.wire_clocks(&f.tree);
        let dsp = crate::map::MEMORIES[crate::map::DSP_MEMORY].base;
        if let Some(b) = f.view.region_at(dsp).and_then(|i| f.view.region(i)?.backing) {
            f.dsp_ram = b.store;
            // the MPU's writes there drop the code the DSP's core has decoded
            f.stores.track_dirty(b.store, 8);
        }
        f
    }

    /// [`Fab::new`] in a box, built out of the builder's frame.
    pub(crate) fn boxed(view: View<Le>, stores: Stores, cx: Ctx, d: Box<Devs>, boot: Boot, prints: bool) -> Box<Fab> {
        Box::new(Fab::new(view, stores, cx, d, boot, prints))
    }

    /// The node's time.
    #[must_use]
    pub const fn now(&self) -> Time {
        Time(self.cx.now)
    }

    /// The time of the last access outside the plain memories.
    #[must_use]
    pub const fn reached(&self) -> Time {
        self.at
    }

    /// The MPU's interrupt inputs: level 1's outputs.
    #[must_use]
    pub const fn lines(&self) -> IrqInputs {
        let irq = if self.d.level1.out(IRQ) { IRQ_LINE.0 } else { 0 };
        let fiq = if self.d.level1.out(FIQ) { FIQ_LINE.0 } else { 0 };
        IrqInputs(irq | fiq)
    }

    /// `len` bytes at the physical address `pa` as the memory holds them, if one holds them all.
    #[must_use]
    pub fn peek(&self, pa: u32, len: u32) -> Option<&[u8]> {
        memory(&self.view, &self.stores, pa, len)
    }

    /// The word at the physical address `pa` of a memory.
    #[cfg_attr(not(mpu_xlat), allow(dead_code, reason = "the translator reads the tables"))]
    #[must_use]
    pub(crate) fn word(&self, pa: u32) -> Option<u32> {
        self.peek(pa, 4)?.try_into().ok().map(u32::from_le_bytes)
    }

    /// Takes in the writes the stores saw in the pages of code.
    #[cfg_attr(not(mpu_xlat), allow(dead_code, reason = "the translator marks the pages"))]
    #[inline]
    pub(crate) fn note_code(&mut self) {
        if self.stores.has_hits() {
            self.code.note(&mut self.stores);
        }
    }

    /// The picture the LCD controller sends now.
    pub(crate) fn picture(&self) -> Option<Picture<'_>> {
        Picture::of(&self.d.lcd, &self.d.dma, |pa, len| self.peek(pa, len))
    }

    /// Lays `bytes` at the physical address `pa`; `false` where one memory does not hold them all.
    #[must_use]
    pub fn lay(&mut self, pa: u32, bytes: &[u8]) -> bool {
        let Some(r) = self.view.region_at(pa).and_then(|i| self.view.region(i)) else {
            return false;
        };
        let (Some(b), off) = (r.backing, pa.wrapping_sub(r.base)) else {
            return false;
        };
        if u64::from(off) + bytes.len() as u64 > u64::from(r.size) {
            return false;
        }
        let at = b.offset.wrapping_add(off) as usize;
        match self.stores.bytes_mut(b.store).get_mut(at..at + bytes.len()) {
            Some(to) => {
                to.copy_from_slice(bytes);
                self.code.changed();
                true
            }
            None => false,
        }
    }

    /// Applies the models' effects.
    pub(crate) fn drain(&mut self) {
        let mut sink = Sink {
            view: &mut self.view,
            nets: self.d.nets(),
        };
        self.cx.drain(&mut sink);
        if self.log.is_some() {
            self.drained();
        }
    }

    /// `f` on the bus.
    pub(crate) fn on_bus<R>(&mut self, f: impl FnOnce(&mut Bus<'_, Devs, Observer, Le>) -> R) -> R {
        f(&mut Bus {
            views: slice::from_mut(&mut self.view),
            view: 0,
            stores: &mut self.stores,
            devs: &mut *self.d,
            ctx: &mut self.cx,
            obs: &mut self.obs,
        })
    }

    #[inline]
    fn cpu_ac(&self, c: &Origin) -> AccessCtx {
        AccessCtx {
            master: MasterId::MCU,
            origin: *c,
            attrs: AccessAttrs::CPU,
            time: self.at,
        }
    }

    #[inline(never)]
    fn cpu_read(&mut self, pa: u32, w: Width, ctx: &Origin) -> Data {
        self.dsp_first(pa);
        if self.dsp_out
            && self.out_meets(pa, false)
            && let Some(value) = self.read_plain(pa, w.bytes())
        {
            return Data::ok(value);
        }
        let may = self.may_rest();
        let ac = self.cpu_ac(ctx);
        let value = self.on_bus(|bus| match w {
            Width::W8 => u32::from(bus.read8(&ac, pa)),
            Width::W16 => u32::from(bus.read16(&ac, pa)),
            Width::W32 => bus.read32(&ac, pa),
        });
        if may {
            self.rests();
        }
        Data {
            value,
            abort: self.aborted(),
        }
    }

    #[inline(never)]
    fn cpu_write(&mut self, pa: u32, w: Width, value: u32, ctx: &Origin) -> Ack {
        self.dsp_first(pa);
        if self.dsp_out && self.out_meets(pa, true) && self.write_plain(pa, w.bytes(), value) {
            return Ack::OK;
        }
        let may = self.may_rest();
        let ac = self.cpu_ac(ctx);
        self.on_bus(|bus| match w {
            Width::W8 => bus.write8(&ac, pa, value as u8),
            Width::W16 => bus.write16(&ac, pa, value as u16),
            Width::W32 => bus.write32(&ac, pa, value),
        });
        if may {
            self.rests();
        }
        Ack { abort: self.aborted() }
    }

    /// Whether the bus refused the access just made, its reason kept.
    fn aborted(&mut self) -> bool {
        if !self.cx.fx.pending_abort().is_some_and(|a| a.bus) {
            return false;
        }
        if let Some(a) = self.cx.fx.take_abort() {
            self.abort_source = a.region;
        }
        true
    }

    /// Whether an access may take the plain path: no abort waits, and no instrument wants to see it.
    #[inline(always)]
    pub(crate) fn plain(&self) -> bool {
        self.cx.fx.pending_abort().is_none() && !self.cx.fx.tracing()
    }

    const fn width(size: u8) -> Width {
        match size {
            1 => Width::W8,
            2 => Width::W16,
            _ => Width::W32,
        }
    }

    fn fetch_backing(&self, id: u32) -> Option<(StoreId, u32)> {
        if id == self.fetch.id {
            return Some((self.fetch.store, self.fetch.offset));
        }
        let b = self.view.region(id as u8)?.backing?;
        let (store, at) = self.stores.locate(b.store)?;
        Some((store, b.offset.wrapping_add(at as u32)))
    }

    /// The memories were laid elsewhere in the stores: whoever keeps their places finds them anew.
    #[cfg(mpu_xlat)]
    pub(crate) fn memories_moved(&mut self) {
        for i in 0..self.view.regions().len() as u8 {
            if self.view.region(i).is_some_and(|r| r.backing.is_some()) {
                let _ = self.view.region_mut(i);
            }
        }
        self.rows_forget();
        let id = core::mem::replace(&mut self.fetch.id, u32::MAX);
        if let Some((store, offset)) = self.fetch_backing(id) {
            self.fetch = FetchCache { id, store, offset };
        }
    }

    // --- the device phase ----------------------------------------------------------------------------------------

    /// The devices brought to `now`.
    ///
    /// Most phases of a phone that takes a picture, sends one to a display over the MicroWire or runs its DSP have to do
    /// with few blocks: the camera's interface, the MicroWire, the system DMA, the interrupt handlers, the timers, the
    /// mailboxes. **A near phase** looks at those alone. The others are what the last whole phase left, which found
    /// nothing more to do for them: none is due, and no access, no effect and nobody outside the chip has reached one
    /// (`Devs::stirred`). Where a turn reaches one, the next turn is whole; so is a turn with a transfer for the touch
    /// screen's controller, whose pen output a transfer may move.
    #[inline(never)]
    pub fn device_phase(&mut self, now: Time) {
        self.cx.now = now.0;
        self.cx.steps = now.0 / crate::TIME_BASE.ticks_per_step();
        let needs = match core::mem::take(&mut self.needs) {
            Needs::Look => Needs::Nothing,
            needs => needs,
        };
        if self.held() {
            // in reset nothing of the chip runs
            let _ = self.cx.fx.take_touched();
            self.due = Time::NEVER;
            return;
        }
        let touched = self.cx.fx.touched();
        let met = touched || needs != Needs::Nothing;
        if now < self.due && !met {
            return;
        }
        if self.dsp_out {
            self.out_begins(now, met);
        }
        if met || now >= self.dsp_due() {
            self.dsp_to_phase(now, met);
            let asked = touched || needs == Needs::Near;
            if !asked && now < self.devs_due && !core::mem::take(&mut self.dsp_moved) {
                // a beat of the DSP's alone, in which its core reached memory only: nothing else is due or was asked
                self.out_rests(now);
                self.due = self.devs_due.min(self.dsp_due());
                return;
            }
        }
        self.orders(now);
        self.idle_timers(now);
        if core::mem::take(&mut self.d.retimed) {
            self.far_due = self.d.next_due_far();
        }
        let mut whole = touched || !self.quiet || now >= self.d.next_due_from(self.far_due);
        let mut turns = 0;
        loop {
            whole |= core::mem::take(&mut self.d.stirred) || self.d.retimed || self.asks_the_touch();
            let sent = if whole {
                self.d.advance(now, &mut self.view, &mut self.cx);
                self.board_side()
            } else {
                self.d.advance_near(now, &mut self.view, &mut self.cx);
                let sent = self.wire_side() | self.camera_side();
                self.drain();
                sent
            };
            let more = sent | self.requests(now) | self.dma_moves(now) | self.dsp_dma_moves(now);
            let bitten = core::mem::take(&mut self.d.asked.bite);
            if bitten {
                self.restart(Some(status::ARM_WDRST), "the watchdog reset the chip");
            }
            let dsp_bitten = core::mem::take(&mut self.d.asked.dsp_bite);
            if dsp_bitten && !bitten {
                self.restart(Some(status::DSP_WDRST), "the DSP's watchdog reset the chip");
            }
            if !(more || bitten || dsp_bitten) {
                break;
            }
            turns += 1;
            if turns == TURNS {
                self.cx
                    .fx
                    .invariant("the device phase found work at one time without end (loop cut)");
                break;
            }
        }
        if self.d.clkm.sleeps() && self.d.level1.wakes() {
            self.d.clkm.wake();
            self.woken = true;
        }
        if self.lines() != IrqInputs(0) {
            self.d.waits = false;
        }
        self.idle_timers(now);
        self.dsp_after_phase(now);
        let _ = self.cx.fx.take_touched();
        self.dsp_moved = false;
        if whole | core::mem::take(&mut self.d.retimed) {
            self.far_due = self.d.next_due_far();
        }
        debug_assert!(
            self.far_due == self.d.next_due_far(),
            "a near phase left a model's due behind"
        );
        self.rest_due = self.d.next_due_beside(self.far_due);
        self.devs_due = self.d.next_due_from(self.rest_due);
        self.out_goes(now);
        self.due = self.devs_due.min(self.dsp_due());
    }

    /// The MPU waits for an interrupt from `at` on, where `ARM_IDLECT1` has the timers' clock stand with the MPU's: the
    /// devices brought there.
    pub(crate) fn wait(&mut self, at: Time) {
        self.d.waits = true;
        self.cx.fx.touch();
        self.device_phase(at);
    }

    /// The timers' clock at `now`, where the MPU's idling moves it \[C:doc: SPRU678A table 10, `IDLTIM_ARM`\]. A timer that
    /// counts when the MPU goes to sleep has the rest of its count left after the wake \[C:fw: the 7710's `Meddoc.pdd` waits
    /// by timer 1 for the DiskOnChip, across the deep sleep "Switch off!" ends in; the kernel's wake-up, from `0x50015A5C`,
    /// clears every request the handler holds\].
    fn idle_timers(&mut self, now: Time) {
        if !self.d.clkm.timers_idle() {
            return;
        }
        let timers = self.d.tree().timers;
        if timers != self.tree.timers {
            self.tree.timers = timers;
            self.d.set_timers(&self.tree, now, &mut self.cx.fx);
            self.d.retimed = true;
            self.drain();
        }
    }

    /// Whether the board's other node holds the chip in reset.
    #[must_use]
    pub fn held(&self) -> bool {
        self.d.links.as_deref().is_some_and(Links::held)
    }

    fn stops(&mut self, what: &str, why: &str) {
        if self.stop.is_none() {
            self.stop = Some(format!("{what}: {why}, so the run stops there"));
        }
    }

    /// A reset of the chip that has run, at the context's time, `warm` as [`Devs::start`] takes it: the blocks start
    /// again and the memories keep what they hold, the SDRAM by its self-refresh \[C:doc: SPRU678A §3.9.4\]. The start
    /// in the boot device's place is laid again ([`Boot`]); where none is at hand the run stops in words, after `what`.
    /// The reset takes no time.
    pub(crate) fn restart(&mut self, warm: Option<u16>, what: &str) {
        self.out_leaves(self.now());
        let found;
        let boot = core::mem::replace(&mut self.boot, Boot::Unknown);
        let start = match &boot {
            Boot::Unknown => {
                self.stops(what, "what the boot device runs is not at hand");
                return;
            }
            Boot::Known(s) => s,
            Boot::Chip { ready } => {
                found = self.chip_start(*ready);
                &found
            }
        };
        for (at, bytes) in &start.pieces {
            // the build laid them there, or a loader as it once was
            let _ = self.lay(*at, bytes);
        }
        self.boot = boot;
        self.d.stirred = true;
        self.rows = Rows::NONE;
        self.d.start(warm, &mut self.cx);
        self.drain();
        self.dsp_port_order(self.d.kept[MPUI].get(MPUI_CTRL));
        self.retune(self.now());
        // its registers are at their reset too, whatever the chip's own clocks were
        self.dsp_clocks(self.now());
        self.restarted = true;
    }

    /// The start with what the DiskOnChip holds now, `ready` as [`boot::start`] takes it; a line says why where that is no
    /// loader.
    pub(crate) fn chip_start(&mut self, ready: bool) -> Start {
        let chip = self.d.doc.as_ref().map(|d| &d.array);
        let (found, versions) = (chip.map(images::loader), chip.map(images::versions));
        if self.prints
            && let Some(Err(why)) = found
        {
            self.cx.fx.print(
                Stream::Stderr,
                format_args!("the DiskOnChip starts nothing: {why}; the application processor waits"),
            );
        }
        boot::from_chip(found.and_then(Result::ok), &versions.unwrap_or_default(), ready)
    }

    /// The clocks the registers give now, to every block and the core, where they differ.
    fn retune(&mut self, now: Time) {
        let tree = self.d.tree();
        if tree != self.tree {
            self.out_leaves(now);
            self.tree = tree;
            self.sdram = tree.sdram();
            self.selects = Selects::default();
            self.d.set_clocks(&tree, now, &mut self.cx.fx);
            self.drain();
            self.mpu_clock = Some(tree.mpu);
            self.dsp_clocks(now);
        }
    }

    /// What the last access asked of the clock manager and the configuration module.
    #[inline(never)]
    fn orders(&mut self, now: Time) {
        let o = self.d.clkm.take_orders();
        self.d.stirred |= o != Orders::NONE;
        if o.has(Orders::RESET_CHIP) {
            self.restart(Some(status::GLOB_SWRST), "the software reset the chip (ARM_RSTCT1)");
            return;
        }
        if o.has(Orders::RESET_MPU) {
            self.stops(
                "the software reset the MPU (ARM_RSTCT1)",
                "no reset of the MPU alone is modelled",
            );
        }
        if o.has(Orders::DSP) {
            self.dsp_released(now);
        }
        if o.has(Orders::PERIPHERALS) && self.d.clkm.rstct2 == 0 {
            self.out_leaves(now);
            self.d.reset_peripherals(&mut self.cx);
            self.drain();
        }
        if self.d.kept[MPUI].take_written(MPUI_CTRL) {
            self.dsp_port_order(self.d.kept[MPUI].get(MPUI_CTRL));
        }
        if self.d.kept[DSP_CLKM].take_any_written() {
            self.d.stirred = true;
            self.dsp_clocks(now);
        }
        let moved = self.d.dpll.take_moved() || o.has(Orders::CLOCKS);
        if moved || self.d.kept[CONFIG].take_written(MOD_CONF_CTRL_0) {
            self.d.stirred = true;
            self.retune(now);
        }
    }

    /// What the models sent to the board, answered by its parts, and where there is none as open pins do. Whether
    /// anything was sent.
    #[inline(never)]
    fn board_side(&mut self) -> bool {
        let mut sent = self.infrared_side();
        for n in 0..self.d.uarts.len() {
            if n == links::UART && self.d.links.is_some() || n == bluetooth::UART && self.d.bluetooth.is_some() {
                // its characters are the link's, or the Bluetooth chip's
                continue;
            }
            let light = self.d.uarts[n].in_sir();
            while let Some(item) = self.d.uarts[n].take_out() {
                sent = true;
                // in the infrared's mode nobody sees them: a transceiver took its own before
                if let ngfxe_emu_core::LinkItem::Char { data, .. } = item
                    && n == infrared::UART
                    && !light
                {
                    self.debug_port(data as u8);
                }
            }
        }
        sent |= self.serial_side();
        sent |= self.camera_side();
        while let Some(op) = self.d.i2c.take_op() {
            sent = true;
            self.i2c_board(op);
        }
        sent |= self.serial_ports();
        let d = &mut *self.d;
        sent |= d.slot.turn(&mut d.mmc, &d.gpio, &mut self.cx.fx);
        sent |= self.doc_line();
        sent |= self.key_lines();
        sent |= self.pull_ups();
        sent |= self.pen_line();
        sent |= self.bluetooth_side();
        sent |= self.wlan_lines();
        self.d.usb_turn(Time(self.cx.now));
        for _ in 0..self.d.lcd.take_frames().ended {
            sent = true;
            self.d.dma.lcd_frame_end(0, &mut self.cx.fx);
        }
        self.drain();
        sent
    }

    /// The displays' reset lines, then the MicroWire's side of the board. Whether there was a transfer.
    fn serial_side(&mut self) -> bool {
        let d = &mut *self.d;
        d.screens.resets(&d.gpio);
        self.wire_side()
    }

    /// Whether the MicroWire's next transfer may be the touch screen's controller's.
    fn asks_the_touch(&self) -> bool {
        let d = &*self.d;
        d.touch.as_ref().is_some_and(|t| d.uwire.starts_at(t.cs))
    }

    /// The transfer on the MicroWire, answered by the device whose chip select it is under. Whether there was one.
    fn wire_side(&mut self) -> bool {
        let d = &mut *self.d;
        let Some(f) = d.uwire.take_frame() else { return false };
        let answer = match &mut d.touch {
            Some(t) if t.cs == f.select => Some(t.chip.transfer(f.data, f.sent, f.wanted)),
            _ => {
                let first = || {
                    let at = |pa, len| memory(&self.view, &self.stores, pa, len);
                    Picture::of(&d.lcd, &d.dma, at).map_or(0, |p| p.first())
                };
                d.screens.transfer(f, first)
            }
        };
        if let Some(v) = answer {
            d.uwire.answer(v);
        }
        true
    }

    /// The touch controller's pen output at its MPUIO line. Whether it moved.
    fn pen_line(&mut self) -> bool {
        let now = self.now();
        let d = &mut *self.d;
        let Some(t) = &d.touch else { return false };
        let level = t.chip.pen_line();
        let moved = (d.mpuio.input >> t.pen_line & 1 != 0) != level;
        d.mpuio.drive(t.pen_line, level, now, &mut self.cx.fx);
        moved
    }

    /// The Bluetooth chip, its characters and its lines ([`mod@crate::bluetooth`]). Whether anything passed.
    fn bluetooth_side(&mut self) -> bool {
        let now = self.now();
        let d = &mut *self.d;
        match d.bluetooth.as_deref_mut() {
            Some(b) => b.turn(
                &mut d.uarts[bluetooth::UART],
                &d.gpio,
                &mut d.mpuio,
                now,
                &mut self.cx.fx,
            ),
            None => false,
        }
    }

    /// The infrared transceiver and its UART ([`mod@crate::infrared`]). Whether anything passed.
    fn infrared_side(&mut self) -> bool {
        let now = self.now();
        let d = &mut *self.d;
        match d.infrared.as_deref_mut() {
            Some(i) => i.turn(&mut d.uarts[infrared::UART], now, &mut self.cx.fx),
            None => false,
        }
    }

    /// The network controller's supply, reset and interrupt lines ([`mod@crate::wlan`]). Whether one moved.
    fn wlan_lines(&mut self) -> bool {
        let now = self.now();
        let d = &mut *self.d;
        match d.wlan.as_deref_mut() {
            Some(w) => w.turn(&d.gpio, &mut d.mpuio, now, &mut self.cx.fx),
            None => false,
        }
    }

    /// The serial ports' side of the board: the codec on McBSP1, whose clocks move that port, takes the words sent to
    /// it, the amplifier those of its port, and nobody the others'. Whether anything went out or a frame began.
    fn serial_ports(&mut self) -> bool {
        let now = self.now();
        let mut moved = false;
        if let Some(far) = self.d.codec_clocks()
            && far != self.d.mcbsps[0].far
        {
            moved = true;
            self.out_leaves(now);
            let d = &mut *self.d;
            d.mcbsps[0].set_far(far, now, &mut self.cx.fx);
            if let Some(sound) = &mut d.sound {
                sound.end();
            }
        }
        moved |= self.codec_words();
        let d = &mut *self.d;
        if d.mcbsps[0].take_frame() {
            // nothing records
            moved = true;
            d.mcbsps[0].line(0);
        }
        for (n, m) in (1u8..).zip(&mut d.mcbsps[1..]) {
            while let Some(w) = m.take_out() {
                moved = true;
                if let Some((port, chip)) = &mut d.amplifier
                    && *port == n
                {
                    chip.framed(w.data, w.bits);
                }
            }
        }
        self.d.line_way(now);
        moved
    }

    /// The words that started on the codec's port, to the codec. Whether there was one.
    pub(crate) fn codec_words(&mut self) -> bool {
        let d = &mut *self.d;
        let mut moved = false;
        while let Some(w) = d.mcbsps[0].take_out() {
            moved = true;
            if let (Some(codec), Some(sound), Some(period)) = (&mut d.codec, &mut d.sound, d.mcbsps[0].far.tx)
                && let Some(frame) = codec.take_in(w.data, w.bits, w.first)
            {
                let amp = d.amplifier.as_ref().map(|(_, chip)| chip);
                sound.frame(w.at, period, sound::heard(codec, amp, codec.lines(frame)));
            }
        }
        moved
    }

    /// The camera module's pins and the next piece of its picture ([`mod@crate::camera`]). Whether anything happened.
    fn camera_side(&mut self) -> bool {
        let now = self.now();
        let d = &mut *self.d;
        if d.camera_port.fell() {
            d.dma.withdraw(u16::from(crate::wiring::dma::CAMERA));
        }
        match d.camera.as_deref_mut() {
            Some(c) => c.turn(&mut d.camera_port, &d.gpio, now, &mut self.cx.fx),
            None => false,
        }
    }

    /// What the devices on the I²C answer: the codec, the keyboard's controller, the camera module, and nobody at
    /// another address. A byte follows only a start that was acknowledged, and is the camera's after its own; of the
    /// others the codec takes writes alone, the controller reads.
    fn i2c_board(&mut self, op: Op) {
        let fx = &mut self.cx.fx;
        let d = &mut *self.d;
        let (ack, data) = match op {
            Op::Stop => return,
            Op::Start { address, read } => {
                let codec = d.codec.as_mut().is_some_and(|c| c.addressed(address, read, fx));
                let keyboard = d.keyboard.as_mut().is_some_and(|k| k.addressed(address, read, fx));
                let camera = d.camera.as_mut().is_some_and(|c| c.addressed(address, read, fx));
                (codec || keyboard || camera, 0xFF)
            }
            Op::Write(byte) => match d.camera.as_deref_mut().filter(|c| c.heard()) {
                Some(camera) => (camera.written(byte, fx), 0xFF),
                None => (d.codec.as_mut().is_some_and(|c| c.written(byte, fx)), 0xFF),
            },
            Op::Read { .. } => match d.camera.as_deref_mut().filter(|c| c.heard()) {
                Some(camera) => (true, camera.read()),
                None => (true, d.keyboard.as_mut().map_or(0xFF, I2cTarget::read)),
            },
        };
        d.i2c.answer(ack, data);
    }

    /// The keyboard's lines ([`crate::keys`]): the matrix's rows under the columns the chip drives, the controller's
    /// reset and its interrupt. Whether one of the controller's moved.
    #[inline(never)]
    fn key_lines(&mut self) -> bool {
        let now = self.now();
        let d = &mut *self.d;
        let fx = &mut self.cx.fx;
        if d.mpuio.take_columns_moved()
            && let Some(m) = &d.matrix
        {
            d.mpuio.drive_rows(m.rows(d.mpuio.columns), now, fx);
        }
        let (Some(k), Some(lines)) = (&mut d.keyboard, d.keyboard_lines) else {
            return false;
        };
        let pulled = pulled_down(&d.kept[CONFIG], lines.reset_gpio);
        let released = d.gpio.driven(u32::from(lines.reset_gpio)).unwrap_or(!pulled);
        let moved = k.reset(released, now);
        let pin = u32::from(lines.irq_mpuio);
        let asked = d.mpuio.input >> pin & 1 != 0;
        d.mpuio.drive(pin, k.asks(), now, fx);
        moved || asked != k.asks()
    }

    /// The GPIO lines the board pulls up, each high while the chip's own pull on it is off. Whether one moved.
    fn pull_ups(&mut self) -> bool {
        let d = &mut *self.d;
        let (mut left, mut moved) = (d.pulled_up, false);
        while left != 0 {
            let line = left.trailing_zeros();
            left &= left - 1;
            let high = !pulled_down(&d.kept[CONFIG], line as u8);
            moved |= d.gpio.held(line) != high;
            d.gpio.drive(line, high, &mut self.cx.fx);
        }
        moved
    }

    /// The DiskOnChip's interrupt output, low while it asks, at its GPIO line. Whether it moved.
    fn doc_line(&mut self) -> bool {
        let d = &mut *self.d;
        let Some(doc) = &mut d.doc else { return false };
        let pulsed = doc.take_pulse();
        let Some(pin) = d.doc_line else { return false };
        if pulsed {
            d.gpio.drive(pin, false, &mut self.cx.fx);
        }
        let high = !doc.asks();
        let moved = d.gpio.held(pin) != high;
        d.gpio.drive(pin, high, &mut self.cx.fx);
        pulsed || moved
    }

    fn debug_port(&mut self, c: u8) {
        if let Some(line) = self.console.put(c)
            && self.prints
        {
            self.cx.fx.print(Stream::Stdout, format_args!("uart3     {line}"));
        }
    }

    /// The DMA requests that rose. Whether any did.
    #[inline(never)]
    pub(crate) fn requests(&mut self, now: Time) -> bool {
        let lines = core::mem::take(&mut self.d.asked.requests);
        for line in &lines {
            self.d.dma.request(*line, now, &mut self.cx.fx);
        }
        self.drain();
        !lines.is_empty()
    }

    /// The pieces the DMA has to move. Whether it moved one.
    #[inline(never)]
    fn dma_moves(&mut self, now: Time) -> bool {
        let mut moved = false;
        while let Some(mut b) = self.d.dma.next_burst() {
            moved = true;
            if self.dsp_out {
                let (from, to, _) = b.element();
                if matches!(from >> 24, 0xE0 | 0xE1) || matches!(to >> 24, 0xE0 | 0xE1) {
                    self.out_leaves(now);
                }
            }
            if self.camera_words(&mut b, now) {
                continue;
            }
            let ac = AccessCtx {
                master: crate::masters::DMA,
                origin: Origin::default(),
                attrs: AccessAttrs::DMA,
                time: now,
            };
            self.on_bus(|bus| b.run(bus, &ac));
            let failed = self.cx.fx.pending_abort().is_some() && self.cx.fx.take_abort().is_some();
            self.d.dma.done(&b, failed, now, &mut self.cx.fx);
            self.drain();
        }
        moved
    }

    /// After a load: the clocks are the registers', and the next device phase looks at every model.
    pub(crate) fn loaded(&mut self) {
        self.tree = self.d.tree();
        self.sdram = self.tree.sdram();
        self.selects = Selects::default();
        self.d.wire_clocks(&self.tree);
        self.mpu_clock = None;
        self.woken = false;
        self.restarted = false;
        self.dsp_missed = None;
        self.places = Pages::default();
        self.dsp_window();
        if core::mem::take(&mut self.d.side.s.given) {
            for [a, b] in self.stores.bytes_mut(self.dsp_ram).as_chunks_mut::<2>().0 {
                core::mem::swap(a, b);
            }
        }
        (self.due, self.devs_due, self.far_due) = (Time::ZERO, Time::ZERO, Time::ZERO);
        self.needs = Needs::Nothing;
        self.d.stirred = true;
        self.late.unwatched();
        self.rows_forget();
        self.fetch.id = u32::MAX;
        if let Some(o) = self.out.as_deref_mut() {
            o.loaded();
        }
    }
}

/// `len` bytes at the physical address `pa`, if one memory of `view` holds them all.
pub(crate) fn memory<'a>(view: &View<Le>, stores: &'a Stores, pa: u32, len: u32) -> Option<&'a [u8]> {
    let r = view.region(view.region_at(pa)?)?;
    let b = r.backing?;
    let off = pa.wrapping_sub(r.base);
    if off.checked_add(len)? > r.size {
        return None;
    }
    let at = b.offset.wrapping_add(off) as usize;
    stores.bytes(b.store).get(at..at.checked_add(len as usize)?)
}

impl StepCrossing for Fab {
    /// The core returns after an instruction that reached a model, and once the run must stop.
    #[inline(always)]
    fn yield_after_step(&mut self) -> bool {
        self.cx.fx.touched() || self.needs != Needs::Nothing || self.stop.is_some()
    }

    /// Each of the DSP's bundles is a step of one tick, so the fabric knows when it starts. The MPU has no steps.
    #[inline]
    fn cross_step(&mut self, local: u64) -> Option<u64> {
        if self.dsp_turn == Turn::None {
            return None;
        }
        self.dsp_starts(local);
        Some(local + 1)
    }

    #[inline]
    fn may_cross(&mut self) -> bool {
        self.dsp_turn != Turn::None
    }
}

impl ArmBus for Fab {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        let i = self.view.fetch_region(pa)?;
        let r = self.view.region(i)?;
        if let Some(b) = r.backing
            && let Some((store, at)) = self.stores.locate(b.store)
        {
            self.fetch = FetchCache {
                id: u32::from(i),
                store,
                offset: b.offset.wrapping_add(at as u32),
            };
        }
        Some(FetchRegion {
            base: r.base,
            mask: r.size.wrapping_sub(1),
            id: u32::from(i),
            waits: WaitStates::from_ws(r.ws),
        })
    }

    #[inline(always)]
    fn fetch32(&mut self, id: u32, off: u32) -> [u8; 4] {
        let Some((store, base)) = self.fetch_backing(id) else {
            return [0; 4];
        };
        let bytes = self.stores.boxed_bytes(store);
        let at = base.wrapping_add(off) as usize;
        match bytes.get(at..at.wrapping_add(4)) {
            Some(&[a, b, c, d]) => [a, b, c, d],
            _ => core::array::from_fn(|k| bytes.get(at.wrapping_add(k)).copied().unwrap_or(0)),
        }
    }

    #[inline(always)]
    fn fetch16(&mut self, id: u32, off: u32) -> [u8; 2] {
        let Some((store, base)) = self.fetch_backing(id) else {
            return [0; 2];
        };
        let bytes = self.stores.boxed_bytes(store);
        let at = base.wrapping_add(off) as usize;
        match bytes.get(at..at.wrapping_add(2)) {
            Some(&[a, b]) => [a, b],
            _ => core::array::from_fn(|k| bytes.get(at.wrapping_add(k)).copied().unwrap_or(0)),
        }
    }

    #[inline(always)]
    fn read_plain(&mut self, pa: u32, size: u8) -> Option<u32> {
        if !self.plain() {
            return None;
        }
        self.view.read_plain(&self.stores, pa, Self::width(size))
    }

    #[inline(always)]
    fn write_plain(&mut self, pa: u32, size: u8, value: u32) -> bool {
        self.plain() && self.view.write_plain(&mut self.stores, pa, Self::width(size), value)
    }

    /// The SDRAM and the static memories' bus have waits; the rest has none here.
    #[inline]
    fn outside(&mut self, pa: u32, access: Outside) -> Cost {
        if pa.wrapping_sub(crate::SDRAM_BASE) < crate::SDRAM_MOST {
            self.sdram.takes(access, self.rows.opens(pa))
        } else if pa < crate::SDRAM_BASE {
            let (kept, tree) = (&self.d.kept[TRAFFIC], &self.tree);
            self.selects
                .takes(pa, access, |off| kept.get(off), |n| tree.traffic_eighths(8 * n))
        } else {
            Cost::NONE
        }
    }

    #[inline(always)]
    fn instruction_ends(&mut self, end: impl FnOnce() -> Time) {
        self.at = end().max(self.now());
    }

    /// A translation table's word, not counted among the MPU's reads.
    fn table_read(&mut self, pa: u32) -> Data {
        let reads = self.view.counters().n_reads;
        let d = match self.read_plain(pa, 4) {
            Some(v) => Data::ok(v),
            None => self.read32(pa, &Origin::default()),
        };
        self.view.counters_mut().n_reads = reads;
        d
    }

    fn read32(&mut self, pa: u32, ctx: &Origin) -> Data {
        self.cpu_read(pa, Width::W32, ctx)
    }

    fn read16(&mut self, pa: u32, ctx: &Origin) -> Data {
        self.cpu_read(pa, Width::W16, ctx)
    }

    fn read8(&mut self, pa: u32, ctx: &Origin) -> Data {
        self.cpu_read(pa, Width::W8, ctx)
    }

    fn write32(&mut self, pa: u32, value: u32, ctx: &Origin) -> Ack {
        self.cpu_write(pa, Width::W32, value, ctx)
    }

    fn write16(&mut self, pa: u32, value: u16, ctx: &Origin) -> Ack {
        self.cpu_write(pa, Width::W16, u32::from(value), ctx)
    }

    fn write8(&mut self, pa: u32, value: u8, ctx: &Origin) -> Ack {
        self.cpu_write(pa, Width::W8, u32::from(value), ctx)
    }

    fn abort_source(&mut self, out: &mut SourceBuf) {
        out.set(self.abort_source);
    }

    fn fetch_fault_source(&mut self, pa: u32, size: u8, ctx: &Origin, out: &mut SourceBuf) {
        let ac = self.cpu_ac(ctx);
        out.set(self.on_bus(|bus| bus.fetch_fault(&ac, pa, size)).source);
    }
}
