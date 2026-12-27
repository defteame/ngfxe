// SPDX-License-Identifier: MPL-2.0

//! The node's fabric ([`Fab`]) and what acts on it alone: the device phase, the quiet window, the core's interrupt
//! lines and the reset.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::slice;

use ngfxe_cpu_arm::{Ack, ArmBus, Data, FetchRegion, SourceBuf, WaitStates};
use ngfxe_emu_bus::{Bus, DevId, Device, Fidelity, Le, Rung, Stores, View};
use ngfxe_emu_core::{
    AccessAttrs, AccessCtx, BusChange, Ctx, MasterId, Origin, RegionId, ResetKind, StoreId, Time, Timed, Width,
};
use ngfxe_emu_instruments::flash_check::FlashSpace;
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_emu_instruments::polldet::PollRead;
use ngfxe_emu_instruments::probe::{Probe, Probes};
use ngfxe_emu_instruments::trace::{Dr4tWriter, Header};
use ngfxe_ip_wd2::brain::{Brain, Row};
use ngfxe_ip_wd2::icv::Icv;
use ngfxe_subsys_lead3::instance::{Lead3Instance, MEM};

use crate::devs::{Devs, Fabric};
use crate::dsp_views;
use crate::map;
use crate::ports::{Contacts, UemOnCbus, UemPeers};
use crate::rhea_latch::RheaLatch;
use crate::runner::Runner;
use crate::watch::{Access, Watch, WatchMode};
use crate::wiring;

/// Master ticks per node tick: 2.34 GHz over the 26 MHz step.
pub(crate) const TPS: u64 = crate::TIME_BASE.ticks_per_step();

/// `steps` node ticks in master ticks.
#[inline(always)]
#[must_use]
pub(crate) const fn ticks(steps: u64) -> u64 {
    steps.saturating_mul(TPS)
}

/// The volatile memories' stores (a power-up zeroes them).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct StoreIds {
    /// The SDRAM.
    pub sdram: StoreId,
    /// The on-chip RAM.
    pub iram: StoreId,
    /// The C-DSP's block, which the MCU's window shows whole.
    pub cdsp: StoreId,
    /// The A-DSP's block, which the MCU's two windows show the first 128 KiB of.
    pub adsp: StoreId,
    /// The C-DSP's internal RAM.
    pub cdsp_iram: StoreId,
    /// The A-DSP's internal RAM.
    pub adsp_iram: StoreId,
    /// The C-DSP's API RAM.
    pub api_c: StoreId,
    /// The A-DSP's API RAM.
    pub api_a: StoreId,
    /// The RAM the two DSPs share.
    pub dsp_shared: StoreId,
    /// The NOR die.
    pub nor: StoreId,
    /// The boot ROM.
    pub rom: StoreId,
}

/// The boot stage's known-limitations row: [`boot_stage`]'s bit is its only effect modelled.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the boot stage: one bit left in BRAIN, its other effects unread
    Fidelity {
        device: "boot-stage",
        rung: Rung::L0,
        target: Rung::L1,
    },
];

/// Sets `SCR` bit 2 in BRAIN, which the on-chip boot stage leaves and the firmware needs \[S\] (known-limitations row
/// `ngfxe-node-tiku::boot-stage`). The boot block's first clock service waits for `SSR1` bit 28, which follows bit 2
/// (the clock switch toggles bit 2 and waits for 28 to follow), and nothing in the image sets bit 2 before that
/// \[C:fw\].
pub(crate) fn boot_stage(brain: &mut Brain) {
    brain.out[Row::Scr as usize] |= 1 << 2;
}

/// The fetch window's backing as the core's last [`ArmBus::fetch_region`] found it: not state.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct FetchCache {
    id: u32,
    store: StoreId,
    offset: u32,
}

impl FetchCache {
    const NONE: FetchCache = FetchCache {
        id: u32::MAX,
        store: StoreId(0),
        offset: 0,
    };
}

/// What the MCU runs on, as one type without a borrowed lifetime so the core's dispatch (`ArmBus`) is typed by it. Each
/// access builds the bus as a split borrow of its parts.
///
/// The boot ROM runs only its declared entries ([`crate::bootrom`]), each through a one-word fetch window; any other
/// ROM fetch stops the run, naming the address and the caller. The ROM's bytes read as data.
pub struct Fab {
    /// The MCU's view: little-endian.
    pub view: View<Le>,
    /// The stores.
    pub stores: Stores,
    /// The machine context.
    pub cx: Ctx,
    /// The models (boxed: no build frame holds them by value).
    pub d: Box<Devs>,
    /// The bus observer: the poll detector, the DR4T records and the probes.
    pub obs: Observer<Probes>,
    /// The DR4T trace (`--trace`); `None` untraced.
    pub dr4t: Option<Dr4tWriter>,
    /// The stores by role.
    pub ids: StoreIds,
    /// The quiet window's end: before this tick a device phase does nothing unless a model was touched.
    pub quiet_until: u64,
    /// Where the A-DSP's due ([`crate::beside`]) ends the quiet window early: that due, and the window's end without it.
    /// Not state.
    pub(crate) cut: (u64, u64),
    /// The A-DSP on a processor core of its own ([`crate::beside`]). Not state.
    pub(crate) beside: Option<Box<crate::beside::Beside>>,
    /// It is out: its block here is as it was when it left. Not state.
    pub(crate) a_out: bool,
    /// On the A-DSP's second node, its record ([`crate::second`]). Not state.
    pub(crate) second: Option<Box<crate::second::Log>>,
    /// A device access since the core's lines were last worked out.
    pub(crate) lines_stale: bool,
    /// The speed switches, and whether a DSP's input may have moved since the DSPs were last sampled
    /// ([`crate::levers`]). Not state.
    pub levers: crate::levers::Levers,
    /// The MCU's step in its lead's part, the node's numbering (`cx.now`'s): set before each interpreted step there, the
    /// step a kept window write is stamped with (`crate::lead_window`).
    pub(crate) lead_now: u64,
    /// The lead keeps the MCU's writes into the window ([`crate::levers::MCU_LEAD_WINDOW_WRITES`], a lead beside one
    /// DSP): set at its start, down at its end.
    pub(crate) lead_window_on: bool,
    /// The writes it kept.
    pub(crate) lead_window: crate::lead_window::LeadWindow,
    /// The MCU's quiet device accesses it keeps (`crate::lead_device`).
    pub(crate) lead_devices: crate::lead_device::LeadDevices,
    /// What the cores last took in (`crate::marks`): the MCU's lines at its last look, the DSPs' inputs at their last
    /// sampling. Not state: a load marks both stale.
    pub seen: crate::marks::Seen,
    /// The runner ended the quiet window at a grid point of its cadences, for the next phase
    /// (`crate::levers::GRID_WINDOW`). Not state: a load ends the window.
    pub(crate) grid_point: bool,
    /// The MCU runs a stretch: past its steps' ends, the node's clock behind ([`crate::stretch`]). Not state.
    pub(crate) long: bool,
    /// Where the translated blocks' code lies and which of it was written ([`crate::code`]). Not state.
    pub code: crate::code::CodePages,
    /// The source the part names for the last bus abort the CPU took.
    pub abort_source: &'static str,
    /// What stops the run at the step's tail.
    pub stop: Option<String>,
    fetch: FetchCache,
    /// Calls per declared ROM entry in this process: not state.
    pub rom_calls: [u64; crate::bootrom::ENTRIES.len()],
    /// The run's instruments that look between instructions, and the folds: not state ([`crate::runner`]).
    pub run: Runner,
    /// The two DSPs' sides of the fabric, C-DSP first ([`crate::dsp_views`]).
    pub dsps: Box<[Lead3Instance; 2]>,
    /// Each DSP's RHEA latch: the ports of its I/O view no block declares (`crate::rhea_latch`).
    pub rhea_latch: [RheaLatch; 2],
    /// Each DSP's accesses past the shared RAM's reach (`crate::dsp_bus::PastReach`).
    pub shared_past: [crate::dsp_bus::PastReach; 2],
    /// The selector: the agent whose core runs on the fabric, 0 the MCU, 1 the C-DSP, 2 the A-DSP
    /// ([`crate::dsp_bus`]). Not state: set around each DSP's run.
    pub running: u8,
    /// The DSPs' runs by how they ended, the device phases and the samplings ([`crate::run_ends`]). Not state.
    pub ends: crate::run_ends::RunEnds,
    /// The blocks' dues kept between phases ([`crate::dues`]). Not state.
    pub dues: crate::dues::Dues,
    /// The DSPs' quiet port accesses so far (`crate::quiet`), for the wait-loop skip. Not state.
    pub(crate) quiet_accesses: u64,
    /// The watch of the MCU's accesses ([`crate::watch`]): off as built. Not state.
    pub watch: Watch,
    /// During the MCU's lead's DSP part (`crate::mcu_lead`), the running DSP's writes into its SDRAM window (which the
    /// MCU can read) are kept in `dsp_writes`: the SDRAM's offset, the bytes before, the bytes written. Not state.
    pub(crate) dsp_writes_kept: bool,
    pub(crate) dsp_writes: alloc::vec::Vec<(u32, [u8; 2], [u8; 2])>,
    /// The lead's DSP parts' data reads and fetches of the SDRAM window that met a kept MCU write of a later step
    /// (`crate::mcu_lead`, `mcu-lead.window-writes`). Not state.
    pub(crate) lead_meets: [u64; 2],
    /// The MCU's accesses its leads refused, by kind (`crate::mcu_lead::LeadRefusals`). Not state.
    pub(crate) lead_refusals: crate::mcu_lead::LeadRefusals,
    /// A write into the SDRAM window the plain path just refused in a lead, counted there: the full path it goes on to
    /// counts it no more. Not state.
    pub(crate) lead_refused_window: bool,
    /// Each DSP's decoded code owed for the other DSP's writes into the memory both reach, the RAM they share and the
    /// SDRAM window (`crate::dsp_bus`'s peer writes), handed to it before its next run as the MCU's API RAM stores are
    /// (`Fab::api_written`). Not state: a load drops all decoded code.
    pub(crate) peer_code: [ngfxe_subsys_lead3::code::CodeWrites; 2],
    /// A DSP's private run on the bus ([`crate::dsps_apart`]): off but in a window. Not state.
    pub(crate) apart: crate::dsps_apart::Private,
    /// The two DSPs' windows: their cap, their rest and their census ([`crate::dsps_apart`]). Not state.
    pub(crate) apart_w: crate::dsps_apart::DspsApart,
}

/// The MCU's address space as the flash check reads it: the little-endian bus (the shared bus type implements
/// `FlashSpace` for the big-endian one only).
pub struct Space<'b, 'a>(&'b mut Bus<'a, Devs, Observer<Probes>, Le>);

impl FlashSpace for Space<'_, '_> {
    fn region_span(&self, addr: u32) -> Option<(u32, u32)> {
        let v = self.0.cur();
        let r = v.region(v.region_at(addr)?)?;
        Some((r.base, r.size))
    }

    fn read8(&mut self, addr: u32) -> u8 {
        self.0.read8(&AccessCtx::harness(Time::ZERO), addr)
    }

    fn read_span(&mut self, addr: u32, out: &mut [u8]) -> bool {
        self.0.read_plain_span(addr, out)
    }

    fn backing(&self, addr: u32, len: u32) -> Option<&[u8]> {
        let v = self.0.cur();
        let r = v.region(v.region_at(addr)?)?;
        let b = r.backing?;
        let at = b.offset.wrapping_add(addr.wrapping_sub(r.base)) as usize;
        self.0.stores.bytes(b.store).get(at..at.checked_add(len as usize)?)
    }
}

/// The CTSI's outputs (its IRQ, its FIQ) into the two controllers, and the controllers' lines as the core's inputs.
fn cascade((irq, fiq): (bool, bool), icv: &mut Icv, ficv: &mut Icv) -> ngfxe_emu_core::IrqInputs {
    for (on, (bank, bit), c) in [
        (irq, wiring::CASCADE_IRQ, &mut *icv),
        (fiq, wiring::CASCADE_FIQ, &mut *ficv),
    ] {
        if on {
            let _ = c.raise(bank, bit);
        } else {
            c.lower(bank, bit);
        }
    }
    let mut lines = 0;
    if icv.line() {
        lines |= ngfxe_cpu_arm::IRQ_LINE.0;
    }
    if ficv.line() {
        lines |= ngfxe_cpu_arm::FIQ_LINE.0;
    }
    ngfxe_emu_core::IrqInputs(lines)
}

/// The ROM's one-word fetch window id, which no region has.
const ROM_WINDOW: u32 = 0x1_0000;

impl Fab {
    /// The fabric of these parts.
    #[expect(
        clippy::too_many_arguments,
        reason = "the fabric's parts, each built apart, once a build"
    )]
    pub(crate) fn new(
        view: View<Le>,
        stores: Stores,
        cx: Ctx,
        d: Box<Devs>,
        obs: Observer<Probes>,
        ids: StoreIds,
        run: Runner,
        dsps: Box<[Lead3Instance; 2]>,
    ) -> Fab {
        Fab {
            view,
            stores,
            cx,
            d,
            obs,
            dr4t: None,
            ids,
            quiet_until: 0,
            cut: (u64::MAX, u64::MAX),
            beside: None,
            a_out: false,
            second: None,
            lines_stale: true,
            levers: crate::levers::Levers::default(),
            lead_now: 0,
            lead_window_on: false,
            lead_window: crate::lead_window::LeadWindow::default(),
            lead_devices: crate::lead_device::LeadDevices::default(),
            seen: crate::marks::Seen::default(),
            grid_point: false,
            long: false,
            code: crate::code::CodePages::default(),
            abort_source: "",
            stop: None,
            fetch: FetchCache::NONE,
            rom_calls: [0; crate::bootrom::ENTRIES.len()],
            run,
            dsps,
            rhea_latch: Default::default(),
            shared_past: Default::default(),
            running: 0,
            ends: crate::run_ends::RunEnds::default(),
            dues: crate::dues::Dues::default(),
            quiet_accesses: 0,
            watch: Watch::default(),
            dsp_writes_kept: false,
            dsp_writes: alloc::vec::Vec::new(),
            lead_meets: [0; 2],
            lead_refusals: crate::mcu_lead::LeadRefusals::default(),
            lead_refused_window: false,
            peer_code: Default::default(),
            apart: crate::dsps_apart::Private::default(),
            apart_w: crate::dsps_apart::DspsApart::default(),
        }
    }

    /// `len` bytes of the store behind physical address `pa`, read without a bus access; `None` for a device, a hole,
    /// or a span past its region.
    #[must_use]
    pub fn peek(&self, pa: u32, len: u32) -> Option<&[u8]> {
        let r = self.view.region(self.view.region_at(pa)?)?;
        let b = r.backing?;
        let off = pa.wrapping_sub(r.base);
        if off.checked_add(len)? > r.size {
            return None;
        }
        let at = b.offset.wrapping_add(off) as usize;
        self.stores.bytes(b.store).get(at..at.checked_add(len as usize)?)
    }

    /// A CPU access's context, with the core's origin.
    #[inline]
    fn cpu_ac(&self, c: &Origin) -> AccessCtx {
        AccessCtx {
            master: MasterId::MCU,
            origin: *c,
            attrs: AccessAttrs::CPU,
            time: Time(ticks(self.cx.now)),
        }
    }

    /// Applies what is queued outside any callback to the fabric.
    pub(crate) fn drain(&mut self) {
        let d = &mut *self.d;
        let mut sink = Fabric {
            ctsi: &mut d.ctsi,
            icv: &mut d.icv,
            ficv: &mut d.ficv,
            view: &mut self.view,
            lines: &mut d.lines,
        };
        self.cx.drain(&mut sink);
        self.flush_lines();
    }

    /// Whether nothing waits for the step's end: no effect to apply, no line, record or abort, no store's watch hit, no
    /// block refused, no stop, no reset latched (a quiet port's access, `crate::quiet`).
    pub(crate) fn nothing_pending(&self) -> bool {
        let fx = &self.cx.fx;
        !fx.is_live()
            && !fx.has_diags()
            && !fx.has_trace()
            && fx.pending_abort().is_none()
            && self.d.lines.is_empty()
            && !self.stores.has_hits()
            && self.d.refused.is_none()
            && self.stop.is_none()
            && !self.d.latch.pending
    }

    /// A grid point's phase made light (`crate::levers::GRID_WINDOW`): where no block is due by now, nothing waits to be
    /// applied, no model was touched, no infrared half-word would move and no probe looks, the blocks' ticks would
    /// change nothing, so they are left. What the runner moved for a core is marked stale as a phase marks it, and the
    /// window is weighed again from the blocks' dues, which show what the runner gave them. Whether it was.
    fn grid_is_light(&mut self) -> bool {
        let due = self.tick_due();
        if due <= self.cx.now
            || self.cx.fx.touched()
            || !self.nothing_pending()
            || self.ir_would_move()
            || self.obs.probe.get().is_some()
        {
            self.ends.grids[1] += 1;
            return false;
        }
        let (mcu, dsps) = if self.levers.phase_marks {
            crate::marks::moved(&self.seen, &self.d, self.levers.phase_rows)
        } else {
            (true, true)
        };
        self.lines_stale |= mcu;
        self.levers.dsp_stale |= dsps;
        self.quiet_until = due;
        self.ends.grids[0] += 1;
        true
    }

    /// The CTSI's input edges by now that the quiet window passed over, taken as their own ticks would have taken them
    /// (`crate::levers::CTSI_EDGES`): before a save, at a power-off, and before the switch goes off. None of them acts,
    /// so nothing is raised to drain. The node calls it, and only while the phone is on (`TikuNode::settle_ctsi`).
    pub(crate) fn settle_ctsi(&mut self) {
        self.dues.stale |= crate::dues::block::CTSI;
        let mut ports = ngfxe_ip_upp::ctsi::Ports {
            ack: (),
            sim_clock: (),
            regevent: (),
            resetpath: (),
        };
        self.d.ctsi.ctsi.settle(self.cx.now, &mut self.cx.fx, &mut ports);
    }

    /// Moves lines printed with no `Effects` at hand into the context's stream.
    pub(crate) fn flush_lines(&mut self) {
        if !self.d.lines.is_empty() {
            for l in self.d.lines.drain(..) {
                self.cx.fx.diag(l);
            }
        }
    }

    /// Moves the context's DR4T records into the run's trace.
    pub fn take_trace(&mut self) {
        if let Some(w) = self.dr4t.as_mut() {
            self.cx.fx.drain_trace(|r| w.record(r));
        }
    }

    /// Opens the DR4T trace with `header`.
    pub fn open_trace(&mut self, header: &Header) {
        self.cx.fx.drain_trace(|_| {});
        self.dr4t = Some(Dr4tWriter::new(header));
        self.cx.fx.set_tracing(true);
    }

    /// A CPU load through the bus's full path.
    #[inline(never)]
    fn cpu_read(&mut self, pa: u32, w: Width, ctx: &Origin) -> Data {
        if self.watch.mode != WatchMode::Off {
            if let Some(v) = self.lead_device_read(pa, w, ctx) {
                return Data::ok(v);
            }
            if self.watch.mode == WatchMode::Pass && self.polls(pa) {
                return self.poll_read(pa, w, ctx);
            }
            if !self.watched_full(pa, false) {
                return Data::ok(0);
            }
        }
        self.meets_block(pa, u32::from(w.bytes()));
        let ac = self.cpu_ac(ctx);
        let load = self.quiet_load();
        let v = {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            match w {
                Width::W8 => u32::from(bus.read8(&ac, pa)),
                Width::W16 => u32::from(bus.read16(&ac, pa)),
                Width::W32 => bus.read32(&ac, pa),
            }
        };
        let abort = self.after_cpu_access(load);
        Data { value: v, abort }
    }

    /// A CPU store through the bus's full path.
    #[inline(never)]
    fn cpu_write(&mut self, pa: u32, w: Width, value: u32, ctx: &Origin) -> Ack {
        if self.watch.mode != WatchMode::Off
            && (self.lead_device_write(pa, w, value, ctx) || !self.watched_full(pa, true))
        {
            return Ack::OK;
        }
        self.meets_block(pa, u32::from(w.bytes()));
        let ac = self.cpu_ac(ctx);
        let load = self.quiet_load();
        {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            match w {
                Width::W8 => bus.write8(&ac, pa, value as u8),
                Width::W16 => bus.write16(&ac, pa, value as u16),
                Width::W32 => bus.write32(&ac, pa, value),
            }
        }
        self.api_written(pa, w);
        self.sdma_started(ctx.pc);
        Ack {
            abort: self.after_cpu_access(load),
        }
    }

    /// Runs the SDMA channels the MCU's store started: one that BRAIN's `DRSR` routes to the display port moves at once
    /// ([`Fab::sdma_move`]), one on the camera port at a picture's end ([`Fab::camera_tick`]), infrared's as its rings ask
    /// (`crate::infrared`), the memory card port's as its blocks ask (`crate::card`); others stay register stores.
    fn sdma_started(&mut self, pc: u32) {
        while let Some(ch) = self.d.sdma.take_started() {
            let drsr = self.d.brain.out[Row::Drsr as usize];
            match (drsr >> (4 * ch)) & 0xF {
                wiring::SDMA_DIF_REQUEST => self.sdma_move(ch, pc),
                wiring::SDMA_RING_REQUEST => self.ir_transfers(),
                // a block of the card's, where the port waits for one (`crate::card`)
                _ if self.d.slot.is_some() => self.card_moves(),
                _ => {}
            }
        }
    }

    /// Runs a memory-to-display transfer on channel `ch` at once (`ngfxe_ip_wd2::sdma`'s `Transfer`): `COUNT` + 1
    /// elements of `SRCS`/`DSTS` bits from `SRCP` (step `SRCI`) to `DSTP` (step `DSTI`) through the bus, then the
    /// pointers as left, `COMMAND` 0 and the channel's line raised. A size the driver never writes moves nothing. \[S:
    /// the port passes each word on as it comes (`ngfxe_ip_wd2::dif`); the transfer's time is not modelled
    /// (known-limitations row `ngfxe-ip-wd2::sdma`). C:run: 05.50's display driver starts channel 1 (the frame, 8,192
    /// words from the SDRAM to the port's FIFO) and enables its interrupt id `0x47C`, the IRQ controller's bank 0 bit 9;
    /// C:fw: the driver's table gives channel *n* the id `0x47D` − *n*\].
    fn sdma_move(&mut self, ch: usize, pc: u32) {
        self.channel_meets(ch);
        let Some(mut t) = self.d.sdma.transfer(ch) else {
            return;
        };
        let ac = AccessCtx {
            master: crate::masters::SDMA,
            origin: Origin { pc, lr: 0, mode: 0 },
            attrs: AccessAttrs::DMA,
            time: Time(ticks(self.cx.now)),
        };
        {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            t.run(&mut bus, &ac);
        }
        self.d.sdma.finish(ch, &t);
        self.d.raise(wiring::sdma_line(ch));
        self.drain();
    }

    /// The camera's pictures at `now` (`crate::camera`): each picture's end gives its words to the channel running on
    /// the port's FIFO, then raises the port's event.
    fn camera_tick(&mut self, now: u64) {
        let hz = crate::TIME_BASE.step_hz();
        loop {
            let d = &mut *self.d;
            let Some(c) = d.camera.as_deref_mut() else { return };
            let (edge, more) = c.advance(&mut d.ccp, now, hz);
            if edge == crate::camera::Edge::End {
                self.camera_copy();
                let d = &mut *self.d;
                if let Some(c) = d.camera.as_deref_mut() {
                    c.sensor.pass_frame();
                }
                d.ccp.frame_end();
                d.camera_line();
            }
            if !more {
                return;
            }
        }
    }

    /// The picture that just ended, word by word from the port's FIFO to the memory of the channel running on it: as
    /// many as it still asks for. A channel that has all its words is done, as [`Fab::sdma_move`] leaves one.
    fn camera_copy(&mut self) {
        use ngfxe_ip_wd2::sdma::{CHANNELS, START, Sdma, reg};
        let drsr = self.d.brain.out[Row::Drsr as usize];
        let s = &self.d.sdma;
        let Some(ch) = (0..CHANNELS).find(|&ch| {
            (drsr >> (4 * ch)) & 0xF == wiring::SDMA_CCP_REQUEST
                && s.word(ch, reg::COMMAND) & START != 0
                && Sdma::mcu_address(s.word(ch, reg::SRCP)) == ngfxe_ip_wd2::ccp::BASE + ngfxe_ip_wd2::ccp::FIFODATAR
        }) else {
            return;
        };
        self.channel_meets(ch);
        let s = &self.d.sdma;
        let (mut dst, step) = (s.word(ch, reg::DSTP), s.word(ch, reg::DSTI));
        let asked = s.word(ch, reg::COUNT) as usize + 1;
        let Some(words) = self.d.camera.as_deref_mut().map(crate::camera::CameraPins::words) else {
            return;
        };
        let ac = AccessCtx {
            master: crate::masters::SDMA,
            origin: Origin { pc: 0, lr: 0, mode: 0 },
            attrs: AccessAttrs::DMA,
            time: Time(ticks(self.cx.now)),
        };
        let n = words.len().min(asked);
        {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            for &w in &words[..n] {
                bus.write32(&ac, Sdma::mcu_address(dst), w);
                dst = dst.wrapping_add(step);
            }
        }
        let s = &mut self.d.sdma;
        s.set_word(ch, reg::DSTP, dst);
        if n < asked {
            s.set_word(ch, reg::COUNT, (asked - n - 1) as u32);
            return;
        }
        s.set_word(ch, reg::COMMAND, 0);
        self.d.raise(wiring::sdma_line(ch));
        self.drain();
    }

    /// After an MCU store into an API RAM, queues the DSP's pre-decoded code over the halfwords touched for dropping,
    /// since the A-DSP executes there (`Fab::api_fetch`). MCU byte `x` is store byte `x ^ 1`
    /// ([`crate::devs::ApiWindow`]).
    fn api_written(&mut self, pa: u32, w: Width) {
        for (k, base) in [map::API_CDSP, map::API_ADSP].into_iter().enumerate() {
            if let Some(off) = pa.checked_sub(base).filter(|o| *o < map::API_BYTES) {
                let lo = dsp_views::API_RAM + (off & !1);
                let hi = dsp_views::API_RAM + ((off + u32::from(w.bytes()) + 1) & !1);
                self.dsps[k].dsp_code.push(lo, hi);
            }
        }
    }

    /// After a CPU access that found `load` before it: the lines and the DSPs' inputs marked stale unless it was quiet
    /// (`crate::mcu_quiet`), a refused block's stop, and whether the CPU takes a bus abort.
    #[inline]
    fn after_cpu_access(&mut self, load: crate::mcu_quiet::Load) -> bool {
        if !self.quiet_since(load) {
            self.lines_stale = true;
            self.levers.dsp_stale = true;
        }
        self.flush_lines();
        if let Some(r) = self.d.refused.take() {
            self.stop = Some(format!(
                "{} at pc 0x{:08X}, {} +0x{:03X}: {}; no firmware driver reaches it",
                r.name,
                r.pc,
                if r.write { "a write of" } else { "a read of" },
                r.off,
                r.what
            ));
        }
        if self.cx.fx.pending_abort().is_some_and(|a| a.bus) {
            if let Some(a) = self.cx.fx.take_abort() {
                self.abort_source = a.region;
            }
            return true;
        }
        false
    }

    /// Lends `f` the MCU's address space as the runner's instruments reach it (the flash check at reset), then applies
    /// what the accesses queued and takes their lines and records.
    pub fn space<R>(&mut self, f: impl FnOnce(&mut Space<'_, '_>) -> R) -> R {
        let r = {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            f(&mut Space(&mut bus))
        };
        self.drain();
        self.take_trace();
        r
    }

    /// The word the die's entry is read from ([`crate::ENTRY_WORD_AT`]), as laid.
    #[must_use]
    pub fn entry_word(&self) -> u32 {
        let b = self.stores.bytes(self.ids.nor);
        let at = crate::ENTRY_WORD_AT as usize;
        b.get(at..at + 4)
            .map_or(0, |w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
    }

    /// Whether a CPU access may take the view's plain-memory shortcut.
    #[inline(always)]
    fn plain_access(&self) -> bool {
        self.d.lines.is_empty() && self.cx.fx.pending_abort().is_none()
    }

    /// Whether `pa` lies in the A-DSP's block while the A-DSP is out: the full path has it home first.
    #[inline(always)]
    fn block_away(&self, pa: u32) -> bool {
        self.a_out && crate::beside::in_block(pa, 1)
    }

    /// Whether a CPU store may take the shortcut: as `plain_access`, with no trace running.
    #[inline(always)]
    fn plain_store(&self) -> bool {
        self.plain_access() && !self.cx.fx.tracing()
    }

    /// A plain load while the watch is on ([`crate::watch`]): read, then logged for a recorded pass. A load the view
    /// declines takes the full path, where the watch sees it.
    #[cold]
    #[inline(never)]
    fn watched_read(&mut self, pa: u32, w: Width) -> Option<u32> {
        let v = self.view.read_plain(&self.stores, pa, w)?;
        match self.watch.mode {
            WatchMode::Pass => self.watch.log.push(Access::new(false, pa, w, v)),
            WatchMode::Off | WatchMode::Lead => {}
        }
        Some(v)
    }

    /// A plain store while the watch is on: written, then logged for a recorded pass. One the view declines takes the
    /// full path.
    #[cold]
    #[inline(never)]
    fn watched_write(&mut self, pa: u32, w: Width, value: u32) -> bool {
        // the lead: a place the DSPs can read refused before the write, the bytes it replaces journaled
        if self.watch.mode == WatchMode::Lead && !self.lead_write(pa, w.bytes()) {
            self.lead_refusals.note(0, pa);
            self.lead_refused_window = true;
            self.watch.foul = true;
            return false;
        }
        if !(self.plain_store() && self.view.write_plain(&mut self.stores, pa, w, value)) {
            return false;
        }
        match self.watch.mode {
            WatchMode::Pass => self.watch.log.push(Access::new(true, pa, w, value)),
            WatchMode::Off | WatchMode::Lead => {}
        }
        true
    }

    /// Whether a read at `pa` in a recorded pass is one that the waiting loops' rule takes
    /// ([`crate::levers::MCU_WAIT_POLLS`]): the NOR die's or an interrupt controller's, where no probe looks at each.
    fn polls(&self, pa: u32) -> bool {
        use crate::mcu_quiet::Row;
        self.levers.mcu_wait_polls
            && self
                .polled_at(pa)
                .and_then(|(dev, off)| crate::mcu_quiet::row(dev, off, false))
                .is_some_and(|r| matches!(r, Row::Nor | Row::Icv))
            && !self.obs.probe.get().is_some_and(Probe::wants_mmio)
    }

    /// The device a read at `pa` reaches, and its byte offset there.
    pub(crate) fn polled_at(&self, pa: u32) -> Option<(DevId, u32)> {
        let r = self.view.region(self.view.region_at(pa)?)?;
        Some((r.dev?, pa.wrapping_sub(r.base)))
    }

    /// A recorded pass's read of such a device: made as ever, then logged as the poll detector was told of it.
    #[cold]
    #[inline(never)]
    fn poll_read(&mut self, pa: u32, w: Width, ctx: &Origin) -> Data {
        let mode = core::mem::take(&mut self.watch.mode);
        let d = self.cpu_read(pa, w, ctx);
        self.watch.mode = mode;
        self.watch.polls.push(PollRead {
            pc: ctx.pc,
            addr: pa,
            value: d.value,
            size: w.bytes(),
        });
        d
    }

    /// Before a full access at `pa` (a `write` or a read) while the watch is on: whether it acts. A recorded pass is
    /// fouled by it, and it acts; the lead is fouled by it, and it does not (counted by kind).
    #[cold]
    #[inline(never)]
    fn watched_full(&mut self, pa: u32, write: bool) -> bool {
        match self.watch.mode {
            WatchMode::Pass => {
                self.watch.foul = true;
                true
            }
            WatchMode::Lead => {
                // a window write the plain path refused comes here next, counted there already
                if !core::mem::take(&mut self.lead_refused_window) {
                    self.lead_refusals.note(1 + usize::from(write), pa);
                }
                self.watch.foul = true;
                false
            }
            WatchMode::Off => true,
        }
    }

    /// Stops the run on a fetch from the boot ROM outside its declared entries, naming the address and the caller.
    #[cold]
    fn rom_fetch(&mut self, pa: u32, ctx: &Origin) {
        if self.stop.is_none() {
            self.stop = Some(format!(
                "the boot ROM at 0x{pa:08X}, called from lr 0x{:08X}: no stand-in is declared there, and what it does is \
                 unread",
                ctx.lr
            ));
        }
    }

    /// The fetch window of a declared ROM entry, counting the call: the aligned word its body lies in. `None`
    /// elsewhere, so the core takes a prefetch abort and its source stops the run ([`Fab::rom_fetch`]).
    #[cold]
    fn rom_window(&mut self, pa: u32) -> Option<FetchRegion> {
        let off = pa.wrapping_sub(map::ROM_BASE);
        let k = crate::bootrom::entry_at(off)?;
        if let Some(n) = self.rom_calls.get_mut(k) {
            *n = n.wrapping_add(1);
        }
        let (store, at) = self.stores.locate(self.ids.rom)?;
        self.fetch = FetchCache {
            id: ROM_WINDOW,
            store,
            offset: (off & !3).wrapping_add(at as u32),
        };
        Some(FetchRegion {
            base: pa & !3,
            mask: 3,
            id: ROM_WINDOW,
            waits: WaitStates::ZERO,
        })
    }

    /// The fetch window of region `id` as its backing's box and offset.
    #[inline(always)]
    fn fetch_backing(&self, id: u32) -> Option<(StoreId, u32)> {
        if id == self.fetch.id {
            return Some((self.fetch.store, self.fetch.offset));
        }
        let b = self.view.region(id as u8)?.backing?;
        let (store, at) = self.stores.locate(b.store)?;
        Some((store, b.offset.wrapping_add(at as u32)))
    }

    /// The CTSI's two outputs into the controllers, then the controllers' two lines as the core's inputs.
    pub(crate) fn lines(&mut self) -> ngfxe_emu_core::IrqInputs {
        let d = &mut *self.d;
        let active = (d.ctsi.irq_active(), d.ctsi.ctsi.fiq_active());
        let lines = cascade(active, &mut d.icv, &mut d.ficv);
        self.lines_stale = false;
        self.seen.mcu = Some(crate::marks::mcu_of(d));
        lines
    }

    /// Whether [`Fab::lines`] would show the core a line up, with nothing worked into the controllers: for a batch that
    /// ends before the step in which they are.
    pub(crate) fn lines_would_wake(&self) -> bool {
        self.lines_peek().0 != 0
    }

    /// The lines [`Fab::lines`] would give the core, with nothing worked into the controllers.
    pub(crate) fn lines_peek(&self) -> ngfxe_emu_core::IrqInputs {
        let d = &*self.d;
        let active = (d.ctsi.irq_active(), d.ctsi.ctsi.fiq_active());
        cascade(active, &mut d.icv.clone(), &mut d.ficv.clone())
    }

    /// The device phase at the context's `now`, skipped inside the quiet window unless forced or a model was touched:
    /// the blocks tick in order, each raise applied before the next, then the scheduler's due events, then the next
    /// quiet window, then the stale marks of what moved since the cores took their inputs in (`crate::marks`; all of
    /// them without the switch).
    pub(crate) fn device_phase(&mut self, forced: bool) {
        let now = self.cx.now;
        if !forced && now < self.quiet_until && !self.cx.fx.touched() {
            return;
        }
        if core::mem::take(&mut self.grid_point) && !forced && self.grid_is_light() {
            return;
        }
        // something falls due, or the phase is forced: its ticks act, and every due is worked out again (`crate::dues`)
        if forced || now >= self.quiet_until || self.cx.sched.next() <= now || self.moved_falls_due(now) {
            self.dues.all_stale();
        }
        self.ends.phase(forced, now >= self.quiet_until);
        for p in &mut self.d.pll {
            p.tick(now);
        }
        {
            let mut ports = ngfxe_ip_upp::ctsi::Ports {
                ack: (),
                sim_clock: (),
                regevent: (),
                resetpath: (),
            };
            let edges = self.d.ctsi.ctsi.edges_done;
            // the input edges the quiet window passed over, as their own ticks would have taken them (`crate::levers`)
            if self.levers.ctsi_edges {
                self.d.ctsi.ctsi.settle(now, &mut self.cx.fx, &mut ports);
            }
            self.d.ctsi.ctsi.tick(now, &mut self.cx.fx, &mut ports);
            // an input edge taken may have started the timing engine, whose events its next acting tick then counts
            // (`crate::dues`)
            if self.d.ctsi.ctsi.edges_done != edges {
                self.dues.stale |= crate::dues::block::CTSI;
            }
        }
        self.drain();
        self.d.uem.tick_rtc(&mut self.cx);
        self.drain();
        self.d.uem.tick_charger(&mut self.cx);
        self.drain();
        self.d.uem.tick_adc(&mut self.cx);
        self.drain();
        let line_taken = self.d.line_taken();
        {
            let d = &mut *self.d;
            let mut target = UemOnCbus {
                uem: &mut d.uem,
                ports: UemPeers {
                    simif: &mut d.simif,
                    card: d.card.as_deref_mut(),
                    pack: &mut d.pack,
                    vibra: &mut d.vibra,
                    accline: d.accline.as_deref_mut(),
                    probe: self.obs.probe.get_mut(),
                },
                gauge: d.zocus.as_mut(),
            };
            let mut sink = Fabric {
                ctsi: &mut d.ctsi,
                icv: &mut d.icv,
                ficv: &mut d.ficv,
                view: &mut self.view,
                lines: &mut d.lines,
            };
            d.uif.cbus.tick(&mut self.cx, &mut sink, now, &mut target);
        }
        self.line_given_back(line_taken);
        // a retired read's `--uem-log` line; nothing prints between the UEM's observer and here
        self.obs.probe.flush(&mut self.cx.fx);
        self.drain();
        self.d
            .uif
            .tick(&mut self.cx.fx, now, None::<&mut ngfxe_ip_upp::uif::NoCamera>);
        self.drain();
        self.d.accif.tick(&mut self.cx.fx, now);
        self.drain();
        self.ir_transfers();
        // the accessory line's engine, where an accessory is fitted
        if let Some(a) = self.d.accline.as_deref_mut() {
            a.tick(now, &mut self.cx.fx);
            self.drain();
        }
        self.bt_tick(now);
        self.radio_tick(now);
        // the radio's paths hear and send up to now in every phase, which moves its due (`crate::dues`)
        self.dues.stale |= crate::dues::block::RADIO;
        self.codec_tick(now);
        self.voice_tick(now);
        let t = Time(ticks(now));
        for k in 0..self.d.counters.len() {
            let c = &mut self.d.counters[k];
            if c.next_due() <= t {
                c.advance(t, &mut self.cx);
                self.drain();
            }
        }
        self.camera_tick(now);
        let waited = self.d.waits_for_tearing();
        if self.d.tearing.advance(waited, now, crate::TIME_BASE.step_hz()) {
            let (bank, bit) = wiring::TEARING_LINE;
            self.d.raise(wiring::icv(bank as u16, bit as u16));
        }
        if self.d.slot.is_some() {
            self.card_tick(now);
        }
        self.usb_tick(now);
        self.run_due();
        let _ = self.cx.fx.take_touched();
        self.quiet_until = self.tick_due();
        let (mcu, dsps) = if self.levers.phase_marks {
            crate::marks::moved(&self.seen, &self.d, self.levers.phase_rows)
        } else {
            (true, true)
        };
        self.lines_stale |= mcu;
        self.levers.dsp_stale |= dsps;
        self.ends.marked(mcu, dsps);
        self.take_trace();
    }

    /// The radio's paths at `now` (`crate::radio`), after the CTSI's tick: the timing engine's TX line to the TX FSM,
    /// the receive path (the RX window, its strobes, the FSMs' due entries, the cell's frames), the transmit path, and
    /// the TX window into the power chip's burst sample. Without LLE mode the timing engine has no outputs and nothing
    /// moves but the FSMs' and the network's dues.
    fn radio_tick(&mut self, now: u64) {
        use ngfxe_ip_upp::ctsi::{dsp, tdma};
        let c = &self.d.ctsi.ctsi;
        let half = c.dsp_half();
        let enabled = half.is_some_and(|h| h.rtc & dsp::RTC_RX != 0);
        let tx_enabled = half.is_some_and(|h| h.rtc & dsp::RTC_TX != 0);
        let (lines, pulses) = c.tdma_outputs().unwrap_or((0, [0; 2]));
        let strobes = pulses[usize::from(tdma::PULSE_RX)];
        let tx = lines & (1 << tdma::LINE_TX) != 0;
        let d = &mut *self.d;
        d.radio_tx_line(now, tx);
        d.radio_rx(now, enabled, strobes, &mut self.cx.fx);
        d.radio_tx(now, tx, tx_enabled, &mut self.cx.fx);
        d.radio.tx_window(tx, now, &mut d.uem);
        self.drain();
    }

    /// Ends the codec interface's frames due by `now`: each frame's words go to the mixer in clips (`crate::codec`), a
    /// pair's lone word is dropped, the microphone's next sample goes in through the power chip's microphone path
    /// (`ngfxe_ip_upp::uif::codec::mic_word`, silence while the path is off), and `HW_AudioInt` is raised.
    ///
    /// The interface runs while started (`UIFCRCR`'s run bits, set by the A-DSP), whatever the power chip's converters
    /// do, unlike the UPP's (`ngfxe_ip_upp::uif::codec`, \[S\]). The paths, as `Devs::codec_control` has them, only
    /// start a sound given to the microphone: where its path comes on, and again where the phone's own sound ends (a
    /// voice tag's prompt powers the path, and its tone comes when Start is pressed). \[D: TIKU drives the UEME's audio
    /// clock from its GENIO0 (the board's pin table). C:run: 05.50's A-DSP answers the MCU's audio set-up (`F3/01`)
    /// only on a frame; gated by the converter, key tones started after the MCU had ended them and were not heard;
    /// free-running, they sound for ~120 ms from ~2.1 M steps after the press.\]
    fn codec_tick(&mut self, now: u64) {
        let audio = self.d.codec_control();
        // the volume the phone's writes set, against its defaults
        let out = self.d.uem.sound_out();
        let gain = self.d.volume.gain(out);
        let two = self.d.uem.stereo_out();
        while self.d.codec.due() <= now {
            let at = self.d.codec.due();
            let slot = self.d.codec.clip_frames;
            let side = self.d.stereo.end_frame(slot);
            let d = &*self.d;
            let mut heard = [0i16];
            if d.mic.is_live() {
                d.mic.read_heard(at, 0, &mut heard);
            } else {
                d.mic
                    .read(u32::try_from(d.codec.mic_sample()).unwrap_or(u32::MAX), &mut heard);
            }
            let word = ngfxe_ip_upp::uif::codec::mic_word(heard[0], audio);
            if let Some(mut clip) = self.d.codec.end_frame(word) {
                ngfxe_pmic_uem::level::scale(&mut clip, gain);
                // a full queue refuses the clip and counts it
                let _ = self
                    .d
                    .audio
                    .pcm(crate::codec::SOURCE, at, ngfxe_ip_upp::uif::codec::OUT_RATE_HZ, &clip);
            }
            if let Some(mut clip) = side.filter(|_| two) {
                ngfxe_pmic_uem::level::scale(&mut clip, gain);
                let _ = self
                    .d
                    .side
                    .pcm(crate::codec::SOURCE, at, ngfxe_ip_upp::uif::codec::OUT_RATE_HZ, &clip);
            }
            self.d.raise(wiring::UIF_CODEC);
        }
        let (sound, mic) = ngfxe_pmic_uem::audio::paths(audio);
        self.d.codec.set_paths_beside(now, sound, mic);
        self.drain();
        self.beside_hears_on();
    }

    /// The scheduler's due events.
    fn run_due(&mut self) {
        let d = &mut self.d;
        let _ = self.cx.run_due(|cx, e| {
            if e.cb == wiring::cb::UEM_WDOG {
                if e.ctx_id == 0 {
                    let mut peers = UemPeers {
                        simif: &mut d.simif,
                        card: d.card.as_deref_mut(),
                        pack: &mut d.pack,
                        vibra: &mut d.vibra,
                        accline: d.accline.as_deref_mut(),
                        probe: None,
                    };
                    d.uem.wdog_service(cx, &mut peers);
                }
            } else if e.cb == wiring::cb::SIMIF {
                let mut k = d.card.as_deref_mut().map(Contacts);
                d.simif.event(cx, e.ctx_id, k.as_mut());
            }
        });
        self.drain();
    }

    /// The earliest due of the models and the scheduler, in node ticks: each block's worked out again where it may have
    /// moved since the last time, else as kept (`crate::dues`); every one with the switch off.
    pub(crate) fn tick_due(&mut self) -> u64 {
        use crate::dues::{BLOCKS_N, block};
        let moved = core::mem::take(&mut self.d.due_moved);
        let kept = core::mem::take(&mut self.dues.stale) | moved;
        let stale = if self.dues.on { kept } else { block::ALL };
        self.dues.n_weighed[usize::from(stale != block::ALL)] += 1;
        let mut due = u64::MAX;
        for k in 0..BLOCKS_N {
            let moved = stale & (1 << k) != 0;
            let worked = (moved || self.dues.check).then(|| self.block_due(k));
            due = due.min(self.dues.take(k, worked, moved));
        }
        due.min(self.cx.sched.next())
    }

    /// The due of block `k`, by its index in `crate::dues::block`, in node ticks.
    fn block_due(&self, k: usize) -> u64 {
        let d = &self.d;
        match k {
            0 => d.pll.iter().map(|p| p.tick_due()).min().unwrap_or(u64::MAX),
            // the CTSI's next acting tick, or every input edge of its sleep clock (`crate::levers::CTSI_EDGES`)
            1 if self.levers.ctsi_edges => d.ctsi.ctsi.acting_due(),
            1 => d.ctsi.ctsi.tick_due(),
            2 => d.uem.tick_due(),
            3 => d.uif.cbus.tick_due(self.cx.fx.in_callback()),
            4 => d.uif.tick_due(None::<&ngfxe_ip_upp::uif::NoCamera>),
            5 => d.accif.tick_due(),
            6 => d.codec.due(),
            7 => d.radio_due(),
            8 => d.tearing.due(),
            9 => d.camera.as_deref().map_or(u64::MAX, crate::camera::CameraPins::due),
            10 => d.bt.as_deref().map_or(u64::MAX, |bt| {
                let p = bt.pins;
                bt.due((d.pup.out(p.reset), d.pup.out(p.wake), d.pup.out(p.rts)))
            }),
            11 => d.slot.as_deref().map_or(u64::MAX, |s| s.run.due()),
            12 => d
                .counters
                .iter()
                .map(|c| c.next_due())
                .filter(|t| !t.is_never())
                .map(|t| t.0.div_ceil(TPS))
                .min()
                .unwrap_or(u64::MAX),
            13 => d.accline.as_deref().map_or(u64::MAX, crate::accline::AccLineFit::due),
            14 => d.pcm.due(),
            15 => self.usb_due(),
            _ => u64::MAX,
        }
    }

    /// Whether a block an access since the last phase reached falls due by `now`: its tick acts in this phase, and what
    /// it moves may move any other block's due (`crate::dues`). True where every due is to be worked out anyway.
    fn moved_falls_due(&self, now: u64) -> bool {
        let moved = self.d.due_moved | self.dues.stale;
        if !self.dues.on || moved == crate::dues::block::ALL {
            return true;
        }
        (0..crate::dues::BLOCKS_N).any(|k| moved & (1 << k) != 0 && self.block_due(k) <= now)
    }

    /// The die's reset: every block to its reset, the latch blocks forgotten, the trace window left alone.
    pub(crate) fn soc_reset(&mut self) {
        let kind = ResetKind::PowerOn;
        Device::reset(&mut self.d.ctsi.ctsi, kind, &mut self.cx);
        self.d.ctsi.part.reset();
        self.drain();
        for k in 0..3 {
            Device::reset(&mut self.d.pll[k], kind, &mut self.cx);
            self.drain();
        }
        self.d.uif.reset_with(&mut self.cx);
        self.drain();
        let d = &mut *self.d;
        Device::reset(&mut d.pup, kind, &mut self.cx);
        Device::reset(&mut d.simif, kind, &mut self.cx);
        Device::reset(&mut d.accif, kind, &mut self.cx);
        if let Some(bt) = d.bt.as_deref_mut() {
            bt.reset_state();
        }
        Device::reset(&mut d.sti, kind, &mut self.cx);
        d.latch.reset_state();
        for k in 0..2 {
            Device::reset(&mut d.dspmif[k], kind, &mut self.cx);
            Device::reset(&mut d.mmi[k], kind, &mut self.cx);
            Device::reset(&mut d.api[k], kind, &mut self.cx);
            Device::reset(&mut d.rhea[k], kind, &mut self.cx);
        }
        Device::reset(&mut d.xfer, kind, &mut self.cx);
        d.hwe.reset_state();
        Device::reset(&mut d.dsptimer, kind, &mut self.cx);
        Device::reset(&mut d.dspsio, kind, &mut self.cx);
        Device::reset(&mut d.pcm, kind, &mut self.cx);
        Device::reset(&mut d.funcif, kind, &mut self.cx);
        Device::reset(&mut d.tc, kind, &mut self.cx);
        Device::reset(&mut *d.c349, kind, &mut self.cx);
        Device::reset(&mut d.gprscip, kind, &mut self.cx);
        Device::reset(&mut d.brain, kind, &mut self.cx);
        boot_stage(&mut d.brain);
        Device::reset(&mut d.icv, kind, &mut self.cx);
        Device::reset(&mut d.ficv, kind, &mut self.cx);
        Device::reset(&mut d.sdma, kind, &mut self.cx);
        for c in &mut d.counters {
            Device::reset(c, kind, &mut self.cx);
        }
        for g in &mut d.gpio {
            Device::reset(g, kind, &mut self.cx);
        }
        Device::reset(&mut d.mmc, kind, &mut self.cx);
        if let Some(s) = d.slot.as_deref_mut() {
            s.run.reset();
        }
        d.card_supply();
        Device::reset(&mut d.ccp, kind, &mut self.cx);
        Device::reset(&mut d.dif, kind, &mut self.cx);
        d.codec.reset();
        d.stereo.reset();
        d.audio.stop_all(self.cx.now);
        d.side.stop_all(self.cx.now);
        Device::reset(&mut *d.mfi, kind, &mut self.cx);
        Device::reset(&mut d.scu, kind, &mut self.cx);
        Device::reset(&mut d.coder, kind, &mut self.cx);
        // the staged receive block goes with the MFI's window; the network does not reset with the phone, and the die's
        // reset line is PUP's again
        if let Some(c) = d.radio.cell.as_deref_mut() {
            c.rx.n_staged = 0;
        }
        if let Some(l) = d.radio.delay.as_deref_mut() {
            l.drop_all();
        }
        d.radio.resample(&d.pup);
        // as is the camera's shutdown line: low
        if let Some(c) = d.camera.as_deref_mut() {
            c.follow(&mut d.pup, &mut self.cx.fx);
        }
        for l in &mut d.latches {
            Device::reset(l, kind, &mut self.cx);
        }
        d.nand.reset();
        // no power chip's business: the cable's voltage stays where it is
        d.usb.chip.reset_state();
        d.usb_follow();
        self.rhea_latch = Default::default();
        self.shared_past = Default::default();
        self.d.mail = Default::default();
        self.d.dsps_mail = Default::default();
        self.drain();
        self.d.nor.reset(&mut self.cx.fx);
        self.drain();
        self.quiet_until = 0;
        self.dues.all_stale();
        self.grid_point = false;
        self.lines_stale = true;
        self.levers.dsp_stale = true;
    }

    /// Zeroes the volatile memories when PURX is released.
    pub(crate) fn zero_rams(&mut self) {
        let i = self.ids;
        for id in [
            i.sdram,
            i.iram,
            i.cdsp,
            i.adsp,
            i.cdsp_iram,
            i.adsp_iram,
            i.api_c,
            i.api_a,
            i.dsp_shared,
        ] {
            self.stores.bytes_mut(id).fill(0);
        }
        self.code.changed();
    }

    /// Takes the writes into the marked code pages ([`crate::code`]); one test where nothing was written.
    #[inline]
    pub(crate) fn note_code(&mut self) {
        if self.stores.has_hits() {
            self.code.note(&mut self.stores);
        }
    }

    /// Re-points each DSP's flash window where `SCR`'s nibble puts it ([`dsp_views::flash_offset`]) when the nibble
    /// moved. Called before each DSP runs and after a load: the region's backing is wiring, not section state. A nibble
    /// past the NOR leaves the window faulting.
    pub(crate) fn sync_flash(&mut self) {
        let scr = self.d.brain.out[Row::Scr as usize];
        let nor = self.ids.nor;
        for (k, d) in self.dsps.iter_mut().enumerate() {
            let off = dsp_views::flash_offset(scr, k);
            if d.flash.1 == off {
                continue;
            }
            let v = &mut d.views[MEM];
            if let Some(i) = v.region_at(dsp_views::FLASH_BASE) {
                let change = BusChange::Remap {
                    view: v.id(),
                    region: RegionId(i),
                    store: nor,
                    offset: off,
                };
                v.apply(&change);
            }
            d.flash.1 = off;
        }
    }
}

impl ArmBus for Fab {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        if pa.wrapping_sub(map::ROM_BASE) < crate::build::ROM_BYTES {
            return self.rom_window(pa);
        }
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
        // one bounds check for the word (every fetch); at the store's end byte by byte, 0 beyond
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
        if !self.plain_access() || self.block_away(pa) {
            return None;
        }
        let w = match size {
            1 => Width::W8,
            2 => Width::W16,
            _ => Width::W32,
        };
        if self.watch.mode != WatchMode::Off {
            return self.watched_read(pa, w);
        }
        self.view.read_plain(&self.stores, pa, w)
    }

    #[inline(always)]
    fn write_plain(&mut self, pa: u32, size: u8, value: u32) -> bool {
        if self.block_away(pa) {
            return false;
        }
        let w = match size {
            1 => Width::W8,
            2 => Width::W16,
            _ => Width::W32,
        };
        if self.watch.mode != WatchMode::Off {
            return self.watched_write(pa, w, value);
        }
        self.plain_store() && self.view.write_plain(&mut self.stores, pa, w, value)
    }

    /// In a stretch, the node's clock goes to the instruction's step (the stretch module).
    #[inline(always)]
    fn instruction_ends(&mut self, end: impl FnOnce() -> Time) {
        if self.long {
            self.step_of(end());
        }
    }

    /// A translation table word for the MMU's walk, read as the shared default reads it but not counted among the
    /// MCU's reads: the walk is the MMU's, and how often it walks follows its TLB, which a load empties (the TLB is not
    /// state), so a count of walks would part a loaded machine's saved counters from the unbroken run's \[C:run: one
    /// walk more after a load moved `n_reads`, the only byte that differed 4 M steps on\].
    fn table_read(&mut self, pa: u32) -> Data {
        let reads = self.view.counters().n_reads;
        // the walk is the MMU's, never watched; in a lead it may not leave the plain path
        let mode = core::mem::take(&mut self.watch.mode);
        let d = match self.read_plain(pa, 4) {
            Some(v) => Data::ok(v),
            None if mode == WatchMode::Lead => {
                self.lead_refusals.note(3, pa);
                self.watch.foul = true;
                Data::ok(0)
            }
            None => self.read32(pa, &Origin::default()),
        };
        self.watch.mode = mode;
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
        // a lead's fetch that faults is not kept: nothing is asked of the devices, and no stop is raised
        if self.watch.mode == WatchMode::Lead {
            self.lead_refusals.note(4, pa);
            self.watch.foul = true;
            out.set("a fetch in the MCU's lead");
            return;
        }
        let ac = self.cpu_ac(ctx);
        if pa.wrapping_sub(map::ROM_BASE) < crate::build::ROM_BYTES {
            self.rom_fetch(pa, ctx);
            out.set("the boot ROM: no stand-in is declared at this address");
            return;
        }
        let f = {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            bus.fetch_fault(&ac, pa, size)
        };
        out.set(f.source);
    }
}
