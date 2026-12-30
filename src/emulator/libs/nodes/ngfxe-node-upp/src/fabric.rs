// SPDX-License-Identifier: MPL-2.0

//! The node's fabric: the view, the stores, the machine context and the models as one type without a borrowed
//! lifetime, so the core's dispatch tables can be typed by it (`ngfxe-cpu-arm`'s `ArmBus`). Each access builds the bus
//! as a split borrow of these parts (`ngfxe_emu_bus::Bus`).
//!
//! The bus observer ([`Observer`]) puts the poll detector's `POLL` line into the context's effects at the access, and
//! its DR4T records into the trace channel, which [`Fab::take_trace`] drains into the run's [`Dr4tWriter`] after every
//! step and device phase. Its probe slot ([`Probes`]) is empty when no probe is armed: one null test per MMIO access.
//!
//! Private modules: `phase` (the device phase, item 18), `reset`, `dma` (BRAIN's DMA port), `armbus` (`ArmBus`).

use alloc::boxed::Box;
use core::ops::ControlFlow;
use core::slice;

use ngfxe_cpu_arm::mgba::lst1::Lst1Writer;
use ngfxe_cpu_arm::mgba::{MgbaBus, TapKind, TripHit};
use ngfxe_cpu_arm::{Ack, ArmBus, Data, FetchRegion, SourceBuf, WaitStates};
use ngfxe_dsp::{DspPorts, MailboxModel};
use ngfxe_emu_bus::{Be32, Bus, DecodeGeometry, Device, MasterPort, Stores, View, kind};
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::{AccessAttrs, AccessCtx, Ctx, Diag, Origin, ResetKind, Stream, Time, Width};
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_emu_instruments::panic::{GuestPeek, Panic};
use ngfxe_emu_instruments::probe::Probes;
use ngfxe_emu_instruments::swilog::SwiLog;
use ngfxe_emu_instruments::trace::{Dr4tWriter, Header};
use ngfxe_ip_upp::brain::{Brain, BrainPort, DreqDue};
use ngfxe_ip_upp::ctsi;
use ngfxe_ip_upp::simif::SimifCx;
use ngfxe_ip_upp::uif::wave::UifWave;
use ngfxe_part_mem::nor::die::mode as nor_mode;
use ngfxe_subsys_lead3::beside::Beside;

use crate::bootrom::{self, BootRom};
use crate::devs::{CpuDevs, Devs, DmaDevs, Fabric};
use crate::ports::{
    Camera, Contacts, CtsiSleep, DspEvent, MdiRam, MicIn, ShadowLend, UemOnCbus, UppWiring, ViewPeek, Voices, uem_peers,
};
use crate::power::Power;
use crate::runner::RunnerPart;

/// Who makes an access through [`Fab::read`] and [`Fab::write`]. A fault the part aborts is the CPU's only on a CPU
/// access (`from_cpu`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum By {
    /// The CPU, executing at this pc.
    Cpu(u32),
    /// The runner, at this pc.
    Runner(u32),
}

/// The step's caches: not state; a load and the runner's actions reset them.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) struct StepCache {
    /// The quiet window's end: ticks before it are no-ops unless something touches a model.
    pub quiet_until: u64,
    /// The CTSI's IRQ line as last read.
    pub irq_line: bool,
    /// The CTSI's FIQ line as last read.
    pub fiq_line: bool,
    /// Whether the lines are fresh.
    pub lines_fresh: bool,
    /// LLE mode: the earliest due of every model but the CTSI, as the last device phase found it (`0`: unknown), for
    /// `Fab::ctsi_only_phase`.
    pub others_due: u64,
    /// ... and of every model but the CTSI, BRAIN and agent 1's wait, for `Fab::lcd_only_phase`; it holds where
    /// `others_due` is known.
    pub rest_due: u64,
}

/// The UPP's reset counters (the `upp` section).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) struct UppCounters {
    /// Resets of the UPP performed.
    pub n_resets: u32,
    /// Of these, the software resets.
    pub n_sw_resets: u32,
}

/// The memories' stores by role.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct StoreIds {
    /// PDRAM.
    pub pdram: ngfxe_emu_core::StoreId,
    /// The DSP window.
    pub dspwin: ngfxe_emu_core::StoreId,
    /// External SRAM, or an empty placeholder when the board has no external RAM so StoreId numbering stays stable.
    pub sram: ngfxe_emu_core::StoreId,
    /// The MDI API RAM (0x800 bytes).
    pub mdi: ngfxe_emu_core::StoreId,
    /// The `0x0510_0000` discovery window.
    pub w51: ngfxe_emu_core::StoreId,
    /// The `0x0700_0000` discovery window.
    pub w70: ngfxe_emu_core::StoreId,
    /// The NOR die.
    pub nor: ngfxe_emu_core::StoreId,
    /// The boot ROM.
    pub rom: ngfxe_emu_core::StoreId,
}

impl StoreIds {
    /// The volatile memories, in the order a power-up zeroes them (`Fab::zero_rams`).
    #[must_use]
    pub(crate) const fn volatile(&self) -> [ngfxe_emu_core::StoreId; crate::power::VOLATILE_RAMS as usize] {
        [self.pdram, self.sram, self.dspwin, self.mdi, self.w51, self.w70]
    }
}

/// Run-time switches the step reads (the run's options).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Switches {
    /// `--irq-deliver` (the default) / `--no-irq-deliver`.
    pub irq_deliver: bool,
    /// `--quiet`.
    pub quiet: bool,
    /// `--watch-pc` (0: none).
    pub watch_pc: u32,
    /// `--rewind`: the panic check and a CPU abort hand their failures to the runner as `Diag::Rewind`.
    pub rewind: bool,
}

/// Every view's capacities on this node: 64 regions below 256 MiB. The MCU's view fills 32; nothing the UPP's masters
/// reach lies at or above `0x10000000`.
pub const VIEW_GEOMETRY: DecodeGeometry = match DecodeGeometry::new(64, 0x1000_0000) {
    Some(g) => g,
    None => panic!("the UPP's view geometry is within the bus's ceilings"),
};

/// The node's fabric: everything the MCU runs on.
pub struct Fab {
    /// The MCU's view: its 32 regions, big-endian ([`Be32`]).
    pub(crate) view: View<Be32>,
    /// The stores.
    pub(crate) stores: Stores,
    /// The machine context.
    pub(crate) cx: Ctx,
    /// The models. Boxed: no build frame holds them by value (`clippy::large_stack_frames`).
    pub(crate) d: Box<Devs>,
    /// BRAIN, apart so its units can reach every other device.
    pub(crate) brain: Brain,
    /// The bus observer: the poll detector (the `polldet` section), the DR4T records and the probes (`--mmio-log`,
    /// `--mmio-hist`, `--uem-log`, `--watch`, `--pc-hist`).
    pub(crate) obs: Observer<Probes>,
    /// The DR4T trace (`--trace`).
    pub(crate) dr4t: Option<Dr4tWriter>,
    /// The step's caches.
    pub(crate) st: StepCache,
    /// The node's part of the `runner` section.
    pub(crate) run: RunnerPart,
    /// The machine's power.
    pub(crate) power: Power,
    /// The panic check at the landmarks (the `panic` section).
    pub(crate) panic: Panic,
    /// The boot ROM.
    pub(crate) rom: BootRom,
    /// The container's counters.
    pub(crate) upp: UppCounters,
    /// The stores by role.
    pub(crate) ids: StoreIds,
    /// The NOR's flash window (region index).
    pub(crate) flash_region: u8,
    /// The PDRAM's base (where the vectors are laid).
    pub(crate) pdram_base: u32,
    /// Run-time switches.
    pub(crate) sw: Switches,
    /// The part's description of the last bus abort the CPU took.
    pub(crate) abort_source: &'static str,
    /// The LST1 window (`--lstrace`), when armed.
    pub(crate) lst1: Option<Lst1Window>,
    /// `--swi-log`, when armed. Not state.
    pub(crate) swi: Option<SwiLog>,
    /// The fetch window's backing as the core's last [`ArmBus::fetch_region`] found it.
    pub(crate) fetch: FetchCache,
    /// The code pages' reach ([`CodeReach`]). Not state.
    pub(crate) code: CodeReach,
    /// The audit's negative control: steps the CTSI's due is reported late (`UppNode::audit_control_ctsi_due_late`).
    pub(crate) ctsi_due_late: u64,
    /// Device phases that did work, the deterministic work proxy. Not state.
    pub(crate) device_phases: u64,
    /// The DSP's quiet ports are on ([`crate::quiet`], [`crate::node::UppNode::set_quiet_ports`]). Not state.
    pub(crate) quiet_ports: bool,
    /// The MCU's loads and stores in a bank it holds are plain ones (`held`,
    /// [`crate::node::UppNode::set_held_banks`]). Not state.
    pub(crate) held_plain: bool,
    /// The DSP's accesses found quiet. Not state.
    pub(crate) quiet_accesses: u64,
    /// The MCU's further quiet accesses are on ([`crate::quiet`], [`crate::node::UppNode::set_mcu_quiet`]). Not state.
    pub(crate) mcu_quiet: bool,
    /// The MCU's reads found quiet (`crate::quiet::mcu_port`). Not state.
    pub(crate) mcu_quiet_reads: u64,
    /// The MCU's writes found quiet. Not state.
    pub(crate) mcu_quiet_writes: u64,
    /// The waiting loop's watch (`crate::mcu_wait`). Not state.
    pub(crate) watch: crate::mcu_wait::Watch,
    /// The MCU lead's watch (`crate::mcu_lead`). Not state.
    pub(crate) lead: crate::mcu_lead::LeadWatch,
    /// The one fabric's DSP side ([`crate::lle::one_fabric`]); `None` on `MemoryMap::Hle`.
    pub(crate) dsp: Option<LlePart<crate::lle::one_fabric::Lead3Instance>>,
    /// The MDI tap ([`crate::lle::TapState`]): always in LLE mode, in HLE mode only while a transcript is written. Not
    /// state.
    pub(crate) tap: Option<Box<crate::lle::TapState>>,
    /// The run census ([`crate::census`]). Not state.
    pub(crate) runs: crate::census::RunCensus,
    /// Quiet device phases inside a run ([`crate::phases`]). Not state.
    pub(crate) qp: crate::phases::QuietPhases,
    /// The MCU translator's lockstep (`crate::mcu_xlat`): while a check waits, the interpreter's writes (aligned
    /// address, width). Not state.
    pub(crate) xlat_ilog: Option<alloc::vec::Vec<(u32, u8)>>,
    /// The DSP on a processor core of its own ([`crate::beside`]); `None` in HLE mode and in the second node. Not state.
    pub(crate) beside: Option<Box<Beside<Fab>>>,
    /// The switch: the device phase takes the DSP's place in the step first ([`UppNode::step_phase`]). Not state.
    ///
    /// [`UppNode::step_phase`]: crate::node::UppNode::step_phase
    pub(crate) split: bool,
    /// The DSP is out. Not state.
    pub(crate) away: bool,
    /// Where the DSP's due ends the quiet window early: that due, and the window's end without it. Not state.
    pub(crate) cut: (u64, u64),
    /// The DSP's flash window changed since the second node was given its bytes. Not state.
    pub(crate) flash_stale: bool,
    /// This is the DSP's own node beside the machine's ([`crate::second`]): what it holds of that one. Not state.
    pub(crate) second: Option<Box<crate::second::Side>>,
}

/// The fetch window's backing as the core's last `fetch_region` found it (mGBA's `activeRegion`), so a fetch from that
/// window needs no region lookup. Not state: every window change comes through `fetch_region`.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct FetchCache {
    /// The region id the core was given (`u32::MAX`: none).
    pub(crate) id: u32,
    /// The store whose box holds the backing (the store, or an arena member's owner: `Stores::locate`). The region
    /// lies within it, so a fetch never reaches past it.
    pub(crate) store: ngfxe_emu_core::StoreId,
    /// The offset in that box of the region's base.
    pub(crate) offset: u32,
    /// Code read through it may be kept ([`CodeReach::ok`] for its store).
    pub(crate) reported: bool,
}

impl FetchCache {
    /// No window yet.
    pub(crate) const NONE: FetchCache = FetchCache {
        id: u32::MAX,
        store: ngfxe_emu_core::StoreId(0),
        offset: 0,
        reported: false,
    };
}

/// The most ranges [`CodeReach::written`] keeps apart.
const MAX_WRITTEN: usize = 16;

/// The code pages' reach (`ngfxe_cpu_arm::mgba::code`) and the writes gathered for them ([`Fab::code_wrote`],
/// [`Fab::hand_code_writes`]). Not state.
#[derive(Clone, Debug, Default)]
pub(crate) struct CodeReach {
    /// By store index, whether every write that can change the store reaches the core's code pages (directly, by the
    /// watch route, [`Fab::hand_arm_code`], or [`Fab::code_wrote`]), so code read from it may be kept
    /// ([`MgbaBus::code_writes_reported`]). Empty on `MemoryMap::Hle` (HLE mode).
    pub(crate) ok: alloc::vec::Vec<bool>,
    /// MCU addresses written by BRAIN's DMA, the runner ([`Fab::write`]) and the waiting loop since the core was last
    /// told, as ranges `[lo, hi)`: one a stretch, since code between two of them is not written.
    pub(crate) written: alloc::vec::Vec<(u64, u64)>,
    /// A write the fabric could not place (an instrument's bus, [`Fab::space`]): the code pages drop whole.
    pub(crate) flush: bool,
}

/// The LST1 window (`--lstrace`): opened at the top of its first step with every region's bytes and the registers,
/// then fed the core's records and the node's `Q` until it closes `steps` steps later (0: never). Not state.
#[derive(Clone, Debug)]
pub(crate) struct Lst1Window {
    /// The first step (`--lstrace-from`).
    pub from: u64,
    /// How many steps (`--lstrace-steps`; 0: to the run's end).
    pub steps: u64,
    /// The step it closes at, once open.
    until: u64,
    /// The trace, once open.
    w: Option<Lst1Writer>,
    /// Whether records flow.
    on: bool,
}

impl Lst1Window {
    /// A window armed at `from` for `steps` steps.
    #[must_use]
    pub(crate) const fn new(from: u64, steps: u64) -> Lst1Window {
        Lst1Window {
            from,
            steps,
            until: u64::MAX,
            w: None,
            on: false,
        }
    }

    /// Opens it at step `n` with `w` (the header written).
    pub(crate) fn open(&mut self, w: Lst1Writer, n: u64) {
        self.w = Some(w);
        self.on = true;
        self.until = if self.steps == 0 {
            u64::MAX
        } else {
            n.saturating_add(self.steps)
        };
    }

    /// Whether it waits to open at step `n`.
    #[must_use]
    pub(crate) const fn opens_at(&self, n: u64) -> bool {
        self.w.is_none() && n >= self.from
    }

    /// Closes it at the top of step `n` when its length has run.
    pub(crate) fn close_at(&mut self, n: u64) {
        if self.on && n >= self.until {
            self.on = false;
        }
    }

    /// The trace while records flow.
    #[inline]
    pub(crate) fn writer(&mut self) -> Option<&mut Lst1Writer> {
        if self.on { self.w.as_mut() } else { None }
    }

    /// Whether records flow: [`Lst1Window::writer`] has the trace.
    #[inline]
    pub(crate) const fn flowing(&self) -> bool {
        self.on && self.w.is_some()
    }

    /// The bytes written since the last call (the header first), and the counts so far (`S` steps, data records,
    /// events).
    pub(crate) fn take(&mut self) -> (alloc::vec::Vec<u8>, [u64; 3]) {
        match self.w.as_mut() {
            Some(w) => (w.drain(), [w.n_steps, w.n_data, w.n_events]),
            None => (alloc::vec::Vec::new(), [0; 3]),
        }
    }
}

/// A borrow of the fabric's parts as the processor's bus.
macro_rules! cpu_bus {
    ($f:expr, $devs:ident, $bus:ident) => {
        let mut $devs = CpuDevs {
            d: &mut $f.d,
            brain: &mut $f.brain,
        };
        #[allow(unused_mut)]
        let mut $bus = Bus {
            views: slice::from_mut(&mut $f.view),
            view: 0,
            stores: &mut $f.stores,
            devs: &mut $devs,
            ctx: &mut $f.cx,
            obs: &mut $f.obs,
        };
    };
}

// declared after `cpu_bus!`, which `armbus` uses: a macro is in scope only after its definition
mod armbus;
mod dma;
mod held;
mod phase;
pub(crate) use phase::Moved;
mod reset;

impl Fab {
    /// The access context of the CPU's own access.
    #[inline]
    pub(crate) fn cpu_ac(&self, c: &Origin) -> AccessCtx {
        AccessCtx {
            master: crate::masters::MCU,
            origin: *c,
            attrs: AccessAttrs::CPU,
            time: Time(crate::node::ticks(self.cx.now)),
        }
    }

    /// The LST1 trace while its window is open.
    #[inline]
    pub(crate) fn lst1_writer(&mut self) -> Option<&mut Lst1Writer> {
        self.lst1.as_mut().and_then(Lst1Window::writer)
    }

    /// The runner's own access context: pc 0, not the CPU's.
    #[inline]
    pub(crate) fn harness_ac(&self) -> AccessCtx {
        AccessCtx::harness(Time(crate::node::ticks(self.cx.now)))
    }

    /// Applies what is queued (a tick's raises, "at once") to the fabric. With nothing queued and no callback running
    /// (inside one, the context counts the refused drain), only the lines are flushed.
    #[inline]
    pub(crate) fn drain(&mut self) {
        if !self.cx.fx.is_live() && !self.cx.fx.in_callback() {
            self.flush_lines();
            return;
        }
        let mut sink = Fabric {
            ctsi: &mut self.d.ctsi,
            view: &mut self.view,
            lines: &mut self.d.lines,
        };
        self.cx.drain(&mut sink);
        self.flush_lines();
    }

    /// Moves the lines a sink printed without an `Effects` at hand (an unknown source's raise) into the context's
    /// stream.
    #[inline]
    pub(crate) fn flush_lines(&mut self) {
        if !self.d.lines.is_empty() {
            for l in self.d.lines.drain(..) {
                self.cx.fx.diag(l);
            }
        }
    }

    /// Moves the DR4T records from the context's trace channel into the run's trace; nothing when untraced.
    #[inline]
    pub fn take_trace(&mut self) {
        if let Some(w) = self.dr4t.as_mut() {
            self.cx.fx.drain_trace(|r| w.record(r));
        }
    }

    /// Opens the DR4T trace with `header`. A trace already open is replaced and its untaken bytes dropped.
    pub fn open_trace(&mut self, header: &Header) {
        self.cx.fx.drain_trace(|_| {});
        self.dr4t = Some(Dr4tWriter::new(header));
        self.cx.fx.set_tracing(true);
    }

    /// A CPU load through the bus's full path (the core asks [`ArmBus::read_plain`] first).
    #[inline(never)]
    fn cpu_read(&mut self, pa: u32, w: Width, ctx: &Origin) -> Data {
        // the MCU lead: a full-path access is refused, not made, but for a read of the busy NOR die
        if self.lead.on {
            if let Some(v) = self.lead_chip(pa, w, ctx) {
                return Data::ok(v);
            }
            self.lead.foul = true;
            return Data::ok(0);
        }
        // the DSP on a processor core of its own: what it did comes first, and the API RAM is read here
        if self.away
            && let Some(v) = self.beside_read(pa, w)
        {
            return Data::ok(v);
        }
        let ac = self.cpu_ac(ctx);
        // a register whose read may be quiet (`crate::quiet`): its marks before it
        let quiet = self.mcu_quiet_before(pa, w, false);
        let port = quiet.map(|q| q.0);
        // a bank the MCU holds is its memory: no poll of a register (`held`)
        self.obs.held = self.own_bank(ac.master, pa);
        let v = {
            cpu_bus!(self, devs, bus);
            match w {
                Width::W8 => u32::from(bus.read8(&ac, pa)),
                Width::W16 => u32::from(bus.read16(&ac, pa)),
                Width::W32 => bus.read32(&ac, pa),
            }
        };
        self.obs.held = false;
        let abort = self.after_cpu_access();
        let found = quiet.is_some_and(|q| self.mcu_quiet_after(q, false, abort));
        self.mcu_quiet_reads += u64::from(found);
        // a waiting loop's recording: a full-path access fouls it, except the quiet reads it logs
        if self.watch.on {
            self.watch_device(port.filter(|_| found), pa, w, v, ctx.pc);
        }
        Data { value: v, abort }
    }

    /// A waiting loop's recording (`crate::mcu_wait`) of a full-path read of `w` at `pa` (`v` its value, `pc` the
    /// instruction, `port` the register when the read was quiet). A quiet halfword read of an `IIDR` or `CTSIMCUIMCR`,
    /// or of the die in array or status mode, is logged, unless the probes or the DR4T trace see MMIO reads (a skipped
    /// pass would hide them). Any other read fouls the recording.
    #[cold]
    #[inline(never)]
    fn watch_device(&mut self, port: Option<crate::quiet::Port>, pa: u32, w: Width, v: u32, pc: u32) {
        let seen = self.obs.probe.get().is_some() || self.cx.fx.tracing();
        // the die in array or status mode, not its identifier or CFI planes
        let die = &self.d.nor.nor;
        let nor = match port {
            Some(crate::quiet::Port::Nor) if matches!(die.mode, nor_mode::ARRAY | nor_mode::STATUS) => true,
            Some(crate::quiet::Port::Ctsi { sync: false }) if w == Width::W16 => false,
            _ => {
                self.watch.foul = true;
                return;
            }
        };
        if seen {
            self.watch.foul = true;
            return;
        }
        self.watch
            .dev_log
            .push(crate::mcu_wait::DevRead { pc, a: pa, w, v, nor });
    }

    /// The marks an MCU access of `w` at `pa`, a write where `write`, must keep to be quiet
    /// ([`crate::quiet::mcu_port`]), and whether the step was already touched; `None` outside LLE mode, without quiet
    /// ports or under `Shadow`.
    #[inline]
    fn mcu_quiet_before(
        &self,
        pa: u32,
        w: Width,
        write: bool,
    ) -> Option<(crate::quiet::Port, crate::quiet::Marks, bool)> {
        if !self.quiet_ports || self.d.lle.is_none() || matches!(self.d.dsp, crate::slot::DspSlot::Shadow(_)) {
            return None;
        }
        let r = self.view.region(self.view.region_at(pa)?)?;
        let p = crate::quiet::mcu_port(r.dev?, pa.wrapping_sub(r.base), w, write, self.mcu_quiet)?;
        Some((p, crate::quiet::marks(p, write, &self.d)?, self.cx.fx.touched()))
    }

    /// Whether the access was quiet (`crate::quiet`): every mark kept, no abort, nothing raised, printed, traced or
    /// owed. A quiet access leaves the step untouched, so it alone causes no device phase.
    #[inline(never)]
    fn mcu_quiet_after(
        &mut self,
        (p, before, touched): (crate::quiet::Port, crate::quiet::Marks, bool),
        write: bool,
        abort: bool,
    ) -> bool {
        if !abort
            && let Some(after) = crate::quiet::marks(p, write, &self.d)
            && crate::quiet::kept(p, &before, &after)
            && self.nothing_pending()
            && self.phases_hold(p.synced(), false)
        {
            if !touched {
                let _ = self.cx.fx.take_touched();
            }
            return true;
        }
        false
    }

    /// A CPU store through the bus's full path (as [`Fab::cpu_read`]).
    #[inline(never)]
    fn cpu_write(&mut self, pa: u32, w: Width, value: u32, ctx: &Origin) -> Ack {
        if self.lead.on {
            self.lead.foul = true;
            return Ack::OK;
        }
        let away = self.away;
        let reset = if away { self.beside_writes(pa, w) } else { None };
        self.watch.foul |= self.watch.on;
        if self.xlat_ilog.is_some() {
            self.xlat_logged(pa, w.bytes());
        }
        let ac = self.cpu_ac(ctx);
        // a register whose write may be quiet (`crate::quiet`): its marks before it
        let quiet = self.mcu_quiet_before(pa, w, true);
        {
            cpu_bus!(self, devs, bus);
            match w {
                Width::W8 => bus.write8(&ac, pa, value as u8),
                Width::W16 => bus.write16(&ac, pa, value as u16),
                Width::W32 => bus.write32(&ac, pa, value),
            }
        }
        if away {
            self.beside_wrote(pa, reset);
        }
        let abort = self.after_cpu_access();
        let found = quiet.is_some_and(|q| self.mcu_quiet_after(q, true, abort));
        self.mcu_quiet_writes += u64::from(found);
        Ack { abort }
    }

    /// The box and offset a fetch from window `id` reads: the cached window ([`FetchCache`]), else the region table's.
    #[inline(always)]
    fn fetch_backing(&self, id: u32) -> Option<(ngfxe_emu_core::StoreId, u32)> {
        if id == self.fetch.id {
            return Some((self.fetch.store, self.fetch.offset));
        }
        let b = self.view.region(id as u8)?.backing?;
        self.boxed_backing(b)
    }

    /// A backing as the box that holds its bytes and its offset there (`Stores::locate`).
    #[inline]
    pub(crate) fn boxed_backing(&self, b: ngfxe_emu_bus::Backing) -> Option<(ngfxe_emu_core::StoreId, u32)> {
        let (store, at) = self.stores.locate(b.store)?;
        Some((store, b.offset.wrapping_add(at as u32)))
    }

    /// Whether a CPU access may take the plain-memory shortcut ([`View::read_plain`]): no line to flush and no abort
    /// pending (a runner's access in the CPU's name can leave one).
    #[inline(always)]
    fn plain_access(&self) -> bool {
        self.d.lines.is_empty() && self.cx.fx.pending_abort().is_none()
    }

    /// Whether a CPU store may take the shortcut ([`View::write_plain`]): also no DR4T trace.
    #[inline(always)]
    pub(crate) fn plain_store(&self) -> bool {
        self.plain_access() && !self.cx.fx.tracing()
    }

    /// After a CPU access: flushes the lines and takes a pending bus abort for the CPU (an ABORT-policy abort stays
    /// pending as the model's stop).
    #[inline]
    fn after_cpu_access(&mut self) -> bool {
        self.flush_lines();
        if self.cx.fx.pending_abort().is_some_and(|a| a.bus) {
            if let Some(a) = self.cx.fx.take_abort() {
                self.abort_source = a.region;
            }
            return true;
        }
        false
    }

    /// A waiting loop's recording of the MCU's plain read of `w` at `pa`: logged, or fouling the recording in a
    /// device's region or a store another master shares (`notify`). A declined read (`None`) goes the full path
    /// ([`Fab::watch_device`]).
    #[cold]
    #[inline(never)]
    fn watch_read(&mut self, pa: u32, w: Width, v: Option<u32>) {
        let Some(v) = v else { return };
        let own = self
            .view
            .region_at(pa)
            .and_then(|i| self.view.region(i))
            .is_some_and(|r| !r.notify && r.kind != kind::MMIO);
        self.watch.foul |= !own;
        if own {
            self.watch.log.push(crate::mcu_wait::Access::new(false, pa, w, v));
        }
    }

    /// The same for a plain write: logged, or fouling the recording outside the MCU's own plain memory. A pass must
    /// restore every byte it changes; it is checked whole at its head.
    #[cold]
    #[inline(never)]
    fn watch_write(&mut self, pa: u32, w: Width, value: u32) {
        let own = self
            .view
            .region_at(pa)
            .and_then(|i| self.view.region(i))
            .is_some_and(|r| {
                !r.notify && r.kind != kind::MMIO && r.dev.is_none() && r.alias_delta == 0 && r.backing.is_some()
            });
        self.watch.foul |= !own;
        if own {
            self.watch.log.push(crate::mcu_wait::Access::new(true, pa, w, value));
        }
    }

    /// A byte read through the space by the runner: counted, never aborted onto the CPU.
    pub(crate) fn harness_read8(&mut self, addr: u32) -> u8 {
        self.beside_whole();
        let ac = self.harness_ac();
        let v = {
            cpu_bus!(self, devs, bus);
            bus.read8(&ac, addr)
        };
        self.flush_lines();
        v
    }

    /// The access context `by` makes (the pc, `from_cpu`).
    fn by_ac(&self, by: By) -> AccessCtx {
        let mut ac = self.harness_ac();
        match by {
            By::Cpu(pc) => {
                ac.master = crate::masters::MCU;
                ac.attrs = AccessAttrs::CPU;
                ac.origin.pc = pc;
            }
            By::Runner(pc) => ac.origin.pc = pc,
        }
        ac
    }

    /// A read of `width` bytes (1, 2 or 4) at `addr` through the space, outside the CPU's own path. A fault the part
    /// aborts on a [`By::Cpu`] access is left pending on the context; the lines it prints are flushed.
    pub fn read(&mut self, by: By, width: u8, addr: u32) -> u32 {
        self.beside_whole();
        let ac = self.by_ac(by);
        self.obs.held = self.own_bank(ac.master, addr);
        let v = {
            cpu_bus!(self, devs, bus);
            match width {
                1 => u32::from(bus.read8(&ac, addr)),
                2 => u32::from(bus.read16(&ac, addr)),
                _ => bus.read32(&ac, addr),
            }
        };
        self.obs.held = false;
        self.drain();
        self.take_trace();
        v
    }

    /// A write of `width` bytes (1, 2 or 4) at `addr` through the space, outside the CPU's own path; as [`Fab::read`].
    pub fn write(&mut self, by: By, width: u8, addr: u32, value: u32) {
        self.beside_whole();
        let a = u64::from(addr);
        self.code_wrote(a, a + u64::from(width));
        let ac = self.by_ac(by);
        {
            cpu_bus!(self, devs, bus);
            match width {
                1 => bus.write8(&ac, addr, value as u8),
                2 => bus.write16(&ac, addr, value as u16),
                _ => bus.write32(&ac, addr, value),
            }
        }
        self.drain();
        self.take_trace();
    }

    /// Lends `f` the bus over the fabric for the runner's instruments, then applies what the accesses queued.
    pub fn space<R>(&mut self, f: impl FnOnce(&mut Bus<'_, CpuDevs<'_>, Observer<Probes>>) -> R) -> R {
        self.beside_whole();
        // what the instrument writes is not placed: the MCU's code pages drop whole
        self.code.flush = true;
        let r = {
            cpu_bus!(self, devs, bus);
            f(&mut bus)
        };
        self.drain();
        self.take_trace();
        r
    }

    /// Gathers MCU addresses `[lo, hi)` written outside the core's own stores and the watch route, for
    /// [`Fab::hand_code_writes`]: joined to a range it meets, or to the last one when there are [`MAX_WRITTEN`].
    #[inline]
    pub(crate) fn code_wrote(&mut self, lo: u64, hi: u64) {
        if self.code.ok.is_empty() || hi <= lo {
            return;
        }
        let written = &mut self.code.written;
        let full = written.len() >= MAX_WRITTEN;
        let i = written.iter().position(|w| lo <= w.1 && w.0 <= hi);
        match i.or(full.then_some(MAX_WRITTEN - 1)).and_then(|i| written.get_mut(i)) {
            Some(w) => *w = (w.0.min(lo), w.1.max(hi)),
            None => written.push((lo, hi)),
        }
    }

    /// Tells the core's code pages what [`Fab::code_wrote`] and the flush flag gathered and what the DSP wrote into ARM
    /// code, before anything reads the pages. With the pages off it does nothing: turning them on drops them whole.
    #[inline(always)]
    pub(crate) fn hand_code_writes(
        &mut self,
        cpu: &mut ngfxe_cpu_arm::mgba::Arm7tdmi<ngfxe_cpu_arm::Arm7tdmiBe32, Fab>,
    ) {
        if cpu.code_pages_on() {
            self.hand_code_writes_on(cpu);
        }
    }

    /// [`Fab::hand_code_writes`] with the pages on, out of the plain batch's line.
    #[inline(never)]
    fn hand_code_writes_on(&mut self, cpu: &mut ngfxe_cpu_arm::mgba::Arm7tdmi<ngfxe_cpu_arm::Arm7tdmiBe32, Fab>) {
        let flush = core::mem::take(&mut self.code.flush);
        // the block cache follows the view; the code pages see only writes
        cpu.follow_code_gen(self.view.generation());
        if flush {
            cpu.drop_code();
        }
        // what the DSP wrote where the ARM executes since agent 1's last run
        self.hand_owed_arm_code(cpu);
        for (start, end) in self.code.written.drain(..) {
            ngfxe_emu_core::Processor::invalidate_code(cpu, ngfxe_emu_core::AddrRange { start, end });
        }
    }

    /// Logs the MCU's write of `n` bytes at `pa` for the MCU translator's lockstep.
    #[cold]
    #[inline(never)]
    pub(crate) fn xlat_logged(&mut self, pa: u32, n: u8) {
        if let Some(l) = &mut self.xlat_ilog {
            l.push((pa & !(u32::from(n) - 1), n));
        }
    }

    /// The part's answer for a fetch from `addr` that nothing executable backs.
    pub fn fetch_fault(&mut self, by: By, addr: u32, size: u8) -> ngfxe_emu_bus::BusFault {
        let ac = self.by_ac(by);
        cpu_bus!(self, devs, bus);
        bus.fetch_fault(&ac, addr, size)
    }

    /// The bytes at `addr` as a debugger reads them: never a device, never counted (`SpacePeek`).
    #[must_use]
    pub fn peek(&self, addr: u32, out: &mut [u8]) -> bool {
        SpacePeek {
            view: &self.view,
            stores: &self.stores,
        }
        .peek(addr, out)
    }

    /// Whether nothing waits at the step's end that a run of the MCU on its own would pass over (the lead, the waiting
    /// loop's virtual steps, a translated run).
    #[inline(always)]
    pub(crate) fn nothing_waits(&self) -> bool {
        let fx = &self.cx.fx;
        !(fx.touched()
            || fx.has_diags()
            || fx.has_trace()
            || fx.tracing()
            || fx.is_live()
            || fx.pending_abort().is_some()
            || !self.d.lines.is_empty()
            || self.stores.has_hits()
            || self.dr4t.is_some())
    }

    /// Whether nothing is pending after an access or a tick for the step's end to take (the quiet ports' and the
    /// CTSI-only phase's test, `crate::quiet`).
    #[inline(always)]
    pub(crate) fn nothing_pending(&self) -> bool {
        let fx = &self.cx.fx;
        !fx.is_live() && !fx.has_diags() && !fx.has_trace() && self.d.lines.is_empty() && !self.stores.has_hits()
    }

    /// Whether the step's end needs the tail (item 20): a model's stop pending or, after a step that `moved` a model, a
    /// watchdog starvation since `wd0`, the supervisor off, a reset latched, (with `clock`) the MCU's clock stopped, or
    /// something to tell the node's links, which the machine takes at the next top.
    #[inline(always)]
    pub(crate) fn tail_due(&self, moved: bool, wd0: u64, clock: bool) -> bool {
        self.cx.fx.pending_abort().is_some()
            || (moved
                && (self.d.uem.n_wd_starvations != wd0
                    || self.d.uem.power_mode() != ngfxe_pmic_uem::mode::PWR_ON
                    || self.d.resetpath.latch.pending
                    || (clock && !self.d.ctsi.mcu_clock_on())
                    || crate::xbus::pending(&self.d)))
    }

    /// Whether a step that leaves the MCU at `pc` is the boot ROM's to observe ([`bootrom::BootRom::observe`]): in the
    /// ROM, but not in the loop that counts its time after a reset.
    #[inline]
    pub(crate) fn rom_due(&self, pc: u32) -> bool {
        in_rom(pc) && !self.rom.counting(pc)
    }

    /// Whether the plain steps may run (`docs/architecture/machine.md#the-fast-variants`): no per-step instrument is
    /// armed. The MMIO and register probes do not count.
    #[inline]
    #[must_use]
    pub fn plain_ok(&self) -> bool {
        self.lst1.is_none() && self.swi.is_none() && self.sw.watch_pc == 0 && !self.obs.probe.per_step()
    }

    /// Whether the NOR's flash window is in MMIO kind (the die not answering its array).
    #[inline]
    #[must_use]
    pub fn nor_busy(&self) -> bool {
        self.view
            .region(self.flash_region)
            .is_some_and(|r| r.kind == kind::MMIO)
    }

    /// The MCU's IRQ and FIQ lines for the interrupt delivery, re-read only when stale or touched.
    #[inline]
    pub(crate) fn lines(&mut self) -> (bool, bool) {
        if !self.st.lines_fresh || self.cx.fx.touched() {
            self.st.irq_line = self.d.ctsi.irq_active();
            self.st.fiq_line = self.d.ctsi.fiq_active();
            self.st.lines_fresh = true;
        }
        (self.st.irq_line, self.st.fiq_line)
    }

    /// The lines as [`Fab::lines`] gives them, its cache untouched.
    #[cfg(mcu_xlat)]
    pub(crate) fn lines_now(&self) -> (bool, bool) {
        if !self.st.lines_fresh || self.cx.fx.touched() {
            (self.d.ctsi.irq_active(), self.d.ctsi.fiq_active())
        } else {
            (self.st.irq_line, self.st.fiq_line)
        }
    }
}

/// The camera as the UIF's due asks it (a shared view of [`Camera`]).
struct CamDue<'a>(&'a ngfxe_part_camera::CamHwa);

/// The DMA request lines as BRAIN's due asks them.
struct Lines<'a> {
    d: &'a Devs,
}

/// The request lines' addresses (`hw_dma`'s peripherals 6, 5, 1 and 4, and the third port's 10).
pub(crate) const LCDTDR: u32 = ngfxe_ip_upp::uif::BASE + ngfxe_ip_upp::uif::LCDTDR;
const CAMRDR: u32 = ngfxe_ip_upp::uif::BASE + ngfxe_ip_upp::uif::CAMRDR;
const RBTXR: u32 = ngfxe_ip_upp::accif::BASE + ngfxe_ip_upp::accif::RBTXR;
const RBRXR: u32 = ngfxe_ip_upp::accif::BASE + ngfxe_ip_upp::accif::RBRXR;
const LRBTXR: u32 = ngfxe_ip_upp::accif::BASE + ngfxe_ip_upp::accif::LRBTXR;
const LRBRXR: u32 = ngfxe_ip_upp::accif::BASE + ngfxe_ip_upp::accif::LRBRXR;
/// The earpiece's words: only a die whose main processor sends sound asks for them (`ngfxe_ip_upp::uif::wave`).
const CRDB: u32 = ngfxe_ip_upp::uif::BASE + ngfxe_ip_upp::uif::CRDB;

/// BRAIN's port: the bus without BRAIN, with the engine as the requester (pc 0, DMA), and the request lines.
struct DmaPort<'p, 'a> {
    port: MasterPort<'p, 'a, DmaDevs<'a>, Observer<Probes>>,
    now: u64,
    /// The MCU addresses its writes reached, for [`Fab::code_wrote`] (`[lo, hi)`; `lo >= hi`: none).
    wrote: (u64, u64),
}

/// The space as a debugger reads it: the view and the stores, never a device, never counted. The panic check reads
/// the guest's strings through it.
pub(crate) struct SpacePeek<'a> {
    /// The MCU's view.
    pub view: &'a View,
    /// The stores.
    pub stores: &'a Stores,
}

impl SpacePeek<'_> {
    /// `out.len()` bytes from `addr`, through aliases; `false` when a byte has no backing.
    #[must_use]
    pub(crate) fn peek(&self, addr: u32, out: &mut [u8]) -> bool {
        crate::ports::peek(self.view, |s| self.stores.bytes(s), addr, out)
    }
}

impl GuestPeek for SpacePeek<'_> {
    fn peek8(&self, addr: u32) -> Option<u8> {
        let mut b = [0u8];
        self.peek(addr, &mut b).then_some(b[0])
    }
}

/// Whether `pc` is inside the boot ROM.
#[inline]
#[must_use]
pub const fn in_rom(pc: u32) -> bool {
    bootrom::covers(pc)
}
