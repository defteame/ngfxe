// SPDX-License-Identifier: MPL-2.0

//! The MCU's fabric: its view of the bus, the stores, the context and the models ([`Fab`]), the core's dispatch
//! (`ArmBus`), the DMA's display transfer, the device phase, and the NOR banks read end to end as the node's medium.
//!
//! The DMA moves the display transfer and the memory card's blocks, as TIKU's node does: a channel started by a `COMMAND`
//! store whose request select names the display port ([`wiring::SDMA_DIF_REQUEST`]) moves at once, inside the store,
//! through the MCU's view (`ngfxe_ip_wd2::sdma`'s `Transfer`), and its completion's line rises; the channel's next
//! `COMMAND` store lowers it ([`wiring::sdma_line`]). One that names the card port ([`wiring::SDMA_MMC_REQUEST`]) moves a
//! block when the port waits for it (`crate::card`), one that names the camera port ([`wiring::SDMA_CCP_REQUEST`]) a
//! picture at its end (`crate::camera`). Any other channel stays a register store.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::slice;

use ngfxe_cpu_arm::{Ack, ArmBus, Data, FetchRegion, SourceBuf, WaitStates};
use ngfxe_emu_bus::{Bus, DeviceSet, Fidelity, Le, Rung, Stores, View};
use ngfxe_emu_core::surface::{IoError, ReadAt};
use ngfxe_emu_core::{AccessAttrs, AccessCtx, Ctx, IrqInputs, MasterId, Origin, StoreId, Time, Timed, Width};
use ngfxe_emu_instruments::flash_check::FlashSpace;
use ngfxe_emu_instruments::isa::IsaTap;
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_subsys_lead3::beside::Beside;
use ngfxe_subsys_lead3::instance::Lead3Instance;

use crate::battery::power_peers;
use crate::devs::{Devs, Sink, UemOnCbus};
use crate::wiring;

pub(crate) mod quiet;
mod reset;

/// The fabric's known limitation in DMA completion.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // a channel's completion: a level from the transfer's end to the channel's next COMMAND store, a rule chosen to
    // fit the kernel's handler
    Fidelity {
        device: "dma-completion",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// Master ticks per node tick: 2.34 GHz over the 26 MHz step.
pub(crate) const TPS: u64 = crate::TIME_BASE.ticks_per_step();

/// `steps` node ticks in master ticks.
#[inline(always)]
#[must_use]
pub(crate) const fn ticks(steps: u64) -> u64 {
    steps.saturating_mul(TPS)
}

/// The first node tick at or after master time `t`; `u64::MAX` for never.
#[must_use]
const fn tick_at(t: Time) -> u64 {
    if t.0 == Time::NEVER.0 {
        u64::MAX
    } else {
        t.0.div_ceil(TPS)
    }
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

/// The fetch window's id for a declared entry of the on-chip ROM: past the view's region ids.
const ROM_WINDOW: u32 = 0x1_0000;

/// Where the software leaves the reason of a reset it asks: a byte of on-chip RAM \[C:fw: 4.0421.4's reset routine
/// `0x528AF210` stores its reason there (`0x528AF21C`), the kernel's fault path `0x5031BB34` stores `0x1A` there, and the
/// cellular software reads it back after a warm reset (`0x528AF290`)\].
pub const RESET_REASON: u32 = 0x0C00_428E;

/// The board's and the chip's memories. The node's medium is read from it alone ([`ReadAt`]), so nothing beside the bytes
/// has to be shared with the medium's reader.
pub struct Memory {
    /// The stores.
    pub stores: Stores,
    /// The NOR dies' stores and sizes, in base order: the node's medium end to end.
    pub banks: Vec<(StoreId, u32)>,
    /// The SDRAM's store and the on-chip RAM's.
    pub rams: [StoreId; 2],
}

impl Memory {
    /// The store whose arena holds every plain memory of the MCU's: the first NOR die's.
    #[must_use]
    pub fn owner(&self) -> StoreId {
        self.banks.first().map_or(StoreId(0), |b| b.0)
    }
}

/// What the MCU runs on, as one type without a borrowed lifetime so the core's dispatch (`ArmBus`) is typed by it. Each
/// access builds the bus as a split borrow of its parts.
pub struct Fab {
    /// The MCU's view: little-endian.
    pub view: View<Le>,
    /// The memories.
    pub mem: Memory,
    /// The machine context.
    pub cx: Ctx,
    /// The models (boxed: no build frame holds them by value).
    pub d: Box<Devs>,
    /// The bus observer: the poll detector and, with the context's tracing on, the access records.
    pub obs: Observer,
    /// The quiet window's end: before this tick a device phase does nothing unless a model was touched.
    pub quiet_until: u64,
    /// Where the DSP's due ([`crate::beside`]) ends the quiet window early: that due, and the window's end without it.
    /// Not state.
    pub(crate) cut: (u64, u64),
    /// The DSP on a processor core of its own ([`crate::beside`]). Not state.
    pub(crate) beside: Option<Box<Beside<Fab>>>,
    /// ... and it is out there.
    pub(crate) away: bool,
    /// On the DSP's own node, its record ([`crate::second`]). Not state.
    pub(crate) second: Option<Box<crate::second::Side>>,
    pub(crate) levers: crate::levers::Levers,
    /// The DSP's accesses to quiet ports (`crate::quiet`), and whether its last port access was one. Not state.
    pub(crate) ports: (u64, bool),
    /// The DSP's clock in its run, master ticks a cycle as a ratio (`crate::dsp_bus`). Not state.
    pub(crate) dsp_rate: (u64, u64),
    pub(crate) poll: crate::node::wait::Log,
    /// The MCU's stretch (`crate::node`'s `stretch`). Not state.
    pub(crate) long: crate::node::stretch::Long,
    /// The MCU's leads ahead of the DSP and the devices ([`crate::lead`]). Not state.
    pub(crate) lead: Box<crate::lead::McuLead>,
    /// The MCU's code pages, for its translator ([`crate::code`]). Not state.
    pub(crate) code: crate::code::CodePages,
    /// The source the part names for the last bus abort the CPU took.
    pub abort_source: &'static str,
    /// What stops the run at the step's tail.
    pub stop: Option<String>,
    /// `--rewind`: a reset the software does not plan goes to the runner as `Diag::Rewind`. Not state.
    pub(crate) rewind: bool,
    /// The phone has power: false from the power chip's switch-off to the end of its power-up sequence, read again from
    /// the power chip at a restore.
    pub on: bool,
    /// The ISA tap, armed at the two entries the image's tables name (`ngfxe-emu-instruments`'s `isa`): its counts
    /// and frames the run's, not state.
    pub isa: Option<IsaTap>,
    /// The tap's lines printed (stdout; `--dsp-log`).
    pub isa_print: bool,
    fetch: FetchCache,
    /// The on-chip ROM's code: the declared entries' Thumb, which only their fetches reach ([`crate::rom`]).
    rom_code: StoreId,
    /// The DSP's large RAM, in its order: the MCU's `DSP.MEM` window shows its top ([`crate::dsp_views`]).
    pub dsp_ram: StoreId,
    /// The DSP's views over the stores ([`crate::dsp_views`]): built in every build, run in LLE mode alone.
    pub dsp: Option<Box<Lead3Instance>>,
    /// The DSP runs: the bus serves its accesses (`crate::dsp_bus`). Not state.
    pub running: bool,
    /// The MDI's tap, where the DSP runs (`crate::mdi`). Not state.
    pub tap: Option<Box<crate::mdi::TapState>>,
    /// Calls per declared ROM entry in this process: not state.
    pub rom_calls: [u64; crate::rom::ENTRIES.len()],
    /// The display transfers moved per DMA channel in this process, each a completion raised: not state.
    pub sdma_moved: [u64; ngfxe_ip_wd2::sdma::CHANNELS],
}

/// The MCU's address space as the flash check reads it: the little-endian bus (the shared bus type implements
/// `FlashSpace` for the big-endian one only).
pub struct Space<'b, 'a>(&'b mut Bus<'a, Devs, Observer, Le>);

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

impl Fab {
    /// The fabric of these parts, `rom_code` the on-chip ROM's declared entries' code, `dsp_ram` the DSP's large RAM.
    pub(crate) fn new(view: View<Le>, mem: Memory, cx: Ctx, d: Box<Devs>, rom_code: StoreId, dsp_ram: StoreId) -> Fab {
        Fab {
            view,
            mem,
            cx,
            d,
            obs: Observer::new(),
            quiet_until: 0,
            cut: (u64::MAX, u64::MAX),
            beside: None,
            away: false,
            second: None,
            levers: crate::levers::Levers::default(),
            ports: (0, false),
            dsp_rate: (0, 1),
            poll: crate::node::wait::Log::default(),
            long: crate::node::stretch::Long::default(),
            lead: Box::default(),
            code: crate::code::CodePages::default(),
            abort_source: "",
            stop: None,
            rewind: false,
            on: true,
            isa: None,
            isa_print: false,
            fetch: FetchCache::NONE,
            rom_code,
            dsp_ram,
            dsp: None,
            running: false,
            tap: None,
            rom_calls: [0; crate::rom::ENTRIES.len()],
            sdma_moved: [0; ngfxe_ip_wd2::sdma::CHANNELS],
        }
    }

    /// The fetch window of a declared entry's code in the on-chip ROM, a call counted when it is the entry itself: the
    /// aligned word the halfword lies in. `None` elsewhere, so the core takes a prefetch abort and its source stops the
    /// run ([`crate::rom::fetch_stop`]).
    #[cold]
    fn rom_window(&mut self, pa: u32, base: u32) -> Option<FetchRegion> {
        let off = pa.wrapping_sub(base);
        let (k, call) = crate::rom::code_at(off)?;
        if call && let Some(n) = self.rom_calls.get_mut(k) {
            *n = n.wrapping_add(1);
        }
        let (store, at) = self.mem.stores.locate(self.rom_code)?;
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

    /// The models.
    #[must_use]
    pub fn devs(&self) -> &Devs {
        &self.d
    }

    /// The node's time, in master ticks: the start of its current tick.
    #[must_use]
    pub fn now_time(&self) -> Time {
        Time(ticks(self.cx.now))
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
        self.mem.stores.bytes(b.store).get(at..at.checked_add(len as usize)?)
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
        let mut sink = Sink {
            view: &mut self.view,
            ctsi: &mut d.ctsi,
            icv: &mut d.icv,
            ficv: &mut d.ficv,
        };
        self.cx.drain(&mut sink);
    }

    /// Whether nothing waits for the step's end: no effect to apply, no line, record or abort, no store's watch hit, no
    /// stop (a quiet port's access, `crate::quiet`).
    pub(crate) fn nothing_pending(&self) -> bool {
        let fx = &self.cx.fx;
        !fx.is_live()
            && !fx.has_diags()
            && !fx.has_trace()
            && fx.pending_abort().is_none()
            && !self.mem.stores.has_hits()
            && self.stop.is_none()
    }

    /// The core's interrupt inputs: the IRQ controller's line and the FIQ controller's.
    #[must_use]
    pub fn lines(&self) -> IrqInputs {
        let mut lines = 0;
        if self.d.icv.line() {
            lines |= ngfxe_cpu_arm::IRQ_LINE.0;
        }
        if self.d.ficv.line() {
            lines |= ngfxe_cpu_arm::FIQ_LINE.0;
        }
        IrqInputs(lines)
    }

    /// The word at physical address `pa` of a memory, read without a bus access; `None` off them.
    #[must_use]
    pub fn word(&self, pa: u32) -> Option<u32> {
        self.peek(pa, 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes)
    }

    /// A CPU load through the bus's full path.
    #[inline(never)]
    fn cpu_read(&mut self, pa: u32, w: Width, ctx: &Origin) -> Data {
        if self.away {
            self.beside_meets(pa, w.bytes().into(), false);
        }
        // ahead of the DSP an empty source answers, any other access waits for the steps before it ([`crate::lead`])
        if self.lead.busy
            && let Some(d) = self.lead_read(pa, w, ctx)
        {
            return d;
        }
        let poll = self.levers.quiet_source && self.quiet_poll(pa, w);
        let ac = self.cpu_ac(ctx);
        let v = {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.mem.stores,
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
        let abort = self.after_cpu_access();
        if poll && !self.halted() && !self.mem.stores.has_hits() {
            quiet::finish(&mut self.cx.fx, v, abort);
        }
        if poll && !abort && v == 0 && !self.cx.fx.touched() {
            self.empty_source(ctx.pc, pa);
        } else if self.long.on {
            #[cfg(mcu_xlat)]
            if w == Width::W32 && quiet::timer(&self.view, pa).is_some() {
                self.long.plain += 1;
            }
            self.long_access(ctx.pc, None);
        } else if self.levers.mcu_wait {
            self.poll.reject();
        }
        Data { value: v, abort }
    }

    /// The MCU's empty read of a controller's source by `pc` at `pa`, which left the quiet window standing: for the
    /// stretch, or for the pass being looked for.
    pub(crate) fn empty_source(&mut self, pc: u32, pa: u32) {
        if self.long.on {
            self.long_access(pc, Some(pa));
        } else if self.levers.mcu_wait {
            self.poll.source(pc, pa);
        }
    }

    /// A CPU store through the bus's full path.
    #[inline(never)]
    fn cpu_write(&mut self, pa: u32, w: Width, value: u32, ctx: &Origin) -> Ack {
        if self.away {
            self.beside_meets(pa, w.bytes().into(), true);
        }
        if self.lead.busy && !self.lead_access() {
            return Ack { abort: false };
        }
        let timers = (self.levers.quiet_timers && self.quiet_store(pa)).then(|| self.d.timers.asks());
        if timers.is_none() {
            self.loud_access(ctx.pc);
        }
        let ac = self.cpu_ac(ctx);
        {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.mem.stores,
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
        self.sdma_store(pa, ctx.pc);
        let abort = self.after_cpu_access();
        if let Some(asks) = timers {
            debug_assert!(!abort, "the timers refuse no store");
            self.timers_stored(ctx.pc, asks);
        }
        Ack { abort }
    }

    /// The MCU's access by `pc` that a stretch ends at, and a pass being looked for.
    #[inline]
    fn loud_access(&mut self, pc: u32) {
        if self.long.on {
            self.long_access(pc, None);
        } else if self.levers.mcu_wait {
            self.poll.reject();
        }
    }

    /// After an MCU store: a store to a DMA channel's `COMMAND` ends that channel's completion request; then each
    /// channel the store started whose request select names the display port moves at once ([`Fab::sdma_move`]), one
    /// that names the card port as the port asks for its block (`crate::card`). A channel routed elsewhere stays a
    /// register store.
    fn sdma_store(&mut self, pa: u32, pc: u32) {
        if let Some(ch) = sdma_command(pa) {
            self.d.lower(wiring::sdma_line(ch));
        }
        while let Some(ch) = self.d.sdma.take_started() {
            match self.d.sysctl.dma_request(ch) {
                wiring::SDMA_DIF_REQUEST => self.sdma_move(ch, pc),
                // a block of the card's, where the port waits for one
                wiring::SDMA_MMC_REQUEST => self.card_moves(),
                _ => {}
            }
        }
    }

    /// Runs channel `ch`'s memory-to-display transfer at once (`ngfxe_ip_wd2::sdma`'s `Transfer`): its elements from
    /// the source through the MCU's view into the display port's FIFO, then the channel left with its pointers past the
    /// last element and `COMMAND` 0, and its completion's line raised. A size no driver writes moves nothing. The
    /// transfer's time is not modelled (known-limitations row `ngfxe-ip-wd2::sdma`) \[C:run: `lcd.ldd` starts channel 1
    /// with words from its screen buffer's copy in the SDRAM to the port's FIFO, `0x10121208` in the DMA's view, the
    /// FIFO's pointer held\].
    fn sdma_move(&mut self, ch: usize, pc: u32) {
        let Some(mut t) = self.d.sdma.transfer(ch) else {
            return;
        };
        if self.away {
            use ngfxe_ip_wd2::sdma::Sdma;
            self.beside_dma(Sdma::mcu_address(t.src), t.src_step, t.count);
            self.beside_dma(Sdma::mcu_address(t.dst), t.dst_step, t.count);
        }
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
                stores: &mut self.mem.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            t.run(&mut bus, &ac);
        }
        self.d.sdma.finish(ch, &t);
        self.d.raise(wiring::sdma_line(ch));
        if let Some(n) = self.sdma_moved.get_mut(ch) {
            *n = n.wrapping_add(1);
        }
        self.drain();
    }

    /// After a CPU access: what it queued applied, and whether the CPU takes a bus abort.
    #[inline]
    fn after_cpu_access(&mut self) -> bool {
        if self.cx.fx.pending_abort().is_some_and(|a| a.bus) {
            if let Some(a) = self.cx.fx.take_abort() {
                self.abort_source = a.region;
            }
            return true;
        }
        false
    }

    /// Lends `f` the MCU's address space as the runner's instruments reach it (the flash check at reset), then applies
    /// what the accesses queued.
    pub fn space<R>(&mut self, f: impl FnOnce(&mut Space<'_, '_>) -> R) -> R {
        let r = {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.mem.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            f(&mut Space(&mut bus))
        };
        self.drain();
        r
    }

    /// The word at the reset vector, as laid.
    #[must_use]
    pub fn entry_word(&self) -> u32 {
        let Some(&(store, _)) = self.mem.banks.first() else {
            return 0;
        };
        let b = self.mem.stores.bytes(store);
        let at = crate::ENTRY as usize;
        b.get(at..at + 4)
            .map_or(0, |w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
    }

    /// Whether a CPU access may take the view's plain-memory shortcut.
    #[inline(always)]
    fn plain_access(&self) -> bool {
        self.cx.fx.pending_abort().is_none()
    }

    /// Whether a CPU store may take the shortcut: as `plain_access`, with no trace running.
    #[inline(always)]
    fn plain_store(&self) -> bool {
        self.plain_access() && !self.cx.fx.tracing()
    }

    fn fetch_backing(&self, id: u32) -> Option<(StoreId, u32)> {
        if id == self.fetch.id {
            return Some((self.fetch.store, self.fetch.offset));
        }
        let b = self.view.region(id as u8)?.backing?;
        let (store, at) = self.mem.stores.locate(b.store)?;
        Some((store, b.offset.wrapping_add(at as u32)))
    }

    /// The models due by the node's tick (`cx.now`): the PLLs' locks, the timers' zeros, the CTSI's timer, sleep clock
    /// and timing engine, the power chip's clocks and watchdog, the CBUS master's transfer, UIF's scan, ACCIF's UART,
    /// the radio on the timing engine's windows, the codec interface's frames, the MDI's state machines; then the
    /// scheduler's due events. Public for a trial that drives a core over the fabric itself and keeps the node's time.
    pub fn device_phase(&mut self, forced: bool) {
        let now = self.cx.now;
        if !forced && now < self.quiet_until && !self.cx.fx.touched() {
            return;
        }
        self.d.pll.tick(now);
        self.d.dsppll.tick(now);
        self.d.accpll.tick(now);
        self.drain();
        Timed::advance(&mut self.d.timers, Time(ticks(now)), &mut self.cx);
        self.drain();
        {
            let d = &mut *self.d;
            if self.levers.ctsi_edges {
                d.ctsi.settle(now, &mut self.cx.fx, &mut d.chip_reset);
            }
            d.ctsi.tick(now, &mut self.cx.fx, &mut d.chip_reset);
        }
        self.drain();
        self.d.uem.tick_rtc(&mut self.cx);
        self.drain();
        self.d.uem.tick_charger(&mut self.cx);
        self.drain();
        self.d.uem.tick_adc(&mut self.cx);
        self.drain();
        {
            let d = &mut *self.d;
            let absent = d.uif.cbus.n_no_target;
            let mut target = UemOnCbus {
                uem: &mut d.uem,
                peers: power_peers!(d),
                gauge: d.zocus.as_mut(),
                bluetooth: d.bluetooth.as_deref_mut(),
            };
            let mut sink = Sink {
                view: &mut self.view,
                ctsi: &mut d.ctsi,
                icv: &mut d.icv,
                ficv: &mut d.ficv,
            };
            d.uif.cbus.tick(&mut self.cx, &mut sink, now, &mut target);
            if d.uif.cbus.n_no_target != absent && self.stop.is_none() {
                self.stop = Some(absent_device(&d.uif.cbus.last));
            }
        }
        self.drain();
        // the current gauge's periods and its interrupt line, where the board wires it (crate::gauge)
        if self.d.gauge_irq.is_some() {
            self.gauge_tick(now);
        }
        // the Bluetooth module, where the board has one on the CBUS (crate::bluetooth)
        if self.d.bluetooth.is_some() {
            self.bluetooth_tick(now);
        }
        // the Bluetooth chip, where the board has one on the accessory interface's third port (crate::bluetooth::uart)
        if self.d.bluetooth_uart.is_some() {
            self.bluetooth_uart_tick(now);
        }
        // the USB controller and its bus, where the board has one (crate::usb)
        if self.d.usb.is_some() {
            self.usb_tick(now);
        }
        self.d
            .uif
            .tick(&mut self.cx.fx, now, None::<&mut ngfxe_ip_upp::uif::NoCamera>);
        self.drain();
        self.d.accif.tick(&mut self.cx.fx, now);
        self.drain();
        // the radio, as the CTSI's windows stand after its tick (LLE mode; crate::radio)
        {
            let d = &mut *self.d;
            if let Some(l) = d.lle.as_deref_mut()
                && l.radio_tick(&mut d.ctsi, now, Some(&mut *d.net), &mut self.cx.fx)
            {
                d.uem.tx_burst(now);
            }
        }
        self.drain();
        // the codec interface's frames, as its clock and the power chip stand, the microphone's words through its path
        // (LLE mode starts it; crate::codec)
        {
            let d = &mut *self.d;
            let control = d.codec_control();
            d.sound.tick(now, control, d.sound_out(), &d.mic, &mut self.cx.fx);
        }
        self.drain();
        // a Bluetooth headset's voice, by the serial port or the accessory interface's third (LLE mode; crate::voice)
        self.voice_tick(now);
        // the DSP's own DMA: the transfers that ended (LLE mode; crate::dma)
        self.dma_tick(now);
        self.drain();
        // the MDI's state machines over the API RAM (LLE mode; crate::mdi::sm)
        let api = self.d.api_ram;
        if let Some(sm) = self.d.lle.as_deref_mut().and_then(|l| l.sm.as_mut()) {
            sm.look(self.mem.stores.bytes(api), &mut self.cx.fx);
        }
        self.drain();
        // the card port's commands and blocks (crate::card)
        self.card_tick(now);
        // the camera's pictures, where one is fitted (crate::camera)
        if self.d.camera.is_some() {
            self.camera_tick(now);
        }
        self.run_due();
        let _ = self.cx.fx.take_touched();
        self.quiet_until = self.tick_due();
    }

    /// The CTSI's input edges by now that the quiet window passed over, taken as their own ticks would have taken them
    /// ([`crate::levers::CTSI_EDGES`]): before a save, before the switch goes off, and as the phone goes off. None of them
    /// acts. A phone that is off ticks no CTSI: it stands as the power-off left it, however long ago that was.
    pub(crate) fn settle_ctsi(&mut self) {
        if !self.on {
            return;
        }
        let d = &mut *self.d;
        d.ctsi.settle(self.cx.now, &mut self.cx.fx, &mut d.chip_reset);
    }

    /// The scheduler's due events: the power chip's watchdog, the SIM UART's characters and kicks; the CBUS master's
    /// barrier needs nothing but its phase.
    fn run_due(&mut self) {
        let d = &mut *self.d;
        let _ = self.cx.run_due(|cx, e| {
            let mut peers = power_peers!(d);
            if e.cb == wiring::cb::UEM_WDOG && e.ctx_id == 0 {
                d.uem.wdog_service(cx, &mut peers);
            } else if e.cb == wiring::cb::SIMIF {
                peers.sim.event(cx, e.ctx_id);
            }
        });
        self.drain();
    }

    /// The earliest due of the models and the scheduler, in node ticks.
    pub(crate) fn tick_due(&self) -> u64 {
        let d = &self.d;
        let mut due = d.pll.tick_due().min(d.dsppll.tick_due()).min(d.accpll.tick_due());
        due = due.min(tick_at(d.timers.next_due()));
        due = due.min(if self.levers.ctsi_edges {
            d.ctsi.acting_due()
        } else {
            d.ctsi.tick_due()
        });
        due = due.min(d.uem.tick_due());
        due = due.min(d.uif.cbus.tick_due(self.cx.fx.in_callback()));
        due = due.min(d.uif.tick_due(None::<&ngfxe_ip_upp::uif::NoCamera>));
        due = due.min(d.accif.tick_due());
        if let Some(l) = d.lle.as_deref() {
            due = due.min(l.radio_due()).min(l.dma.due()).min(l.pcm.due());
        }
        due = due.min(d.sound.due());
        due = due.min(d.slot.run.due());
        if let Some(c) = d.camera.as_deref() {
            due = due.min(c.due());
        }
        if let Some(g) = d.gauge_irq.as_ref() {
            due = due.min(g.period.due());
        }
        if let Some(b) = d.bluetooth.as_deref() {
            due = due.min(b.due());
        }
        if let Some(b) = d.bluetooth_uart.as_deref() {
            due = due.min(b.due());
        }
        if let Some(u) = d.usb.as_deref() {
            due = due.min(u.due());
        }
        due.min(self.cx.sched.next())
    }
}

/// The DMA channel whose `COMMAND` register `pa` is, if it is one.
const fn sdma_command(pa: u32) -> Option<usize> {
    use ngfxe_ip_wd2::sdma::{CHANNEL, CHANNELS, reg};
    let off = pa.wrapping_sub(crate::map::SDMA_BASE);
    if off < CHANNELS as u32 * CHANNEL && (off % CHANNEL) & !3 == reg::COMMAND {
        Some((off / CHANNEL) as usize)
    } else {
        None
    }
}

/// The stop when the CBUS master has retired transfer `t` to a device no model answers, in words: the board names no
/// part at that device, so its answer would be invented.
fn absent_device(t: &ngfxe_ip_upp::uif::cbus::CbusTxn) -> String {
    alloc::format!(
        "a CBUS transfer to device {} (register 0x{:02X}, {} bits, a {}) started by the store at pc 0x{:08X}: no model \
         answers that device on the node, so the run stops before its answer is used",
        t.device,
        t.reg,
        t.bits,
        if t.is_write { "write" } else { "read" },
        t.origin_pc,
    )
}

/// The NOR banks end to end, in base order: the node's medium ([`crate::NOR_SLOT`]) as the session lays it.
impl ReadAt for Memory {
    fn len(&self) -> u64 {
        self.banks.iter().map(|&(_, n)| u64::from(n)).sum()
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let mut at = 0u64;
        for &(store, n) in &self.banks {
            let end = at + u64::from(n);
            if off < end {
                let bytes = self.stores.bytes(store);
                let from = (off - at) as usize;
                let rest = bytes.get(from..).unwrap_or_default();
                let k = rest.len().min(buf.len());
                if let (Some(dst), Some(src)) = (buf.get_mut(..k), rest.get(..k)) {
                    dst.copy_from_slice(src);
                }
                return Ok(k);
            }
            at = end;
        }
        Ok(0)
    }

    /// The banks lie one behind another in the MCU's arena, from its start: the medium whole with nothing copied. The
    /// apps look through it every few seconds for what changed.
    fn as_slice(&self) -> Option<&[u8]> {
        let owner = self.owner();
        let mut end = 0;
        for &(store, n) in &self.banks {
            if self.stores.locate(store)? != (owner, end) {
                return None;
            }
            end += n as usize;
        }
        self.stores.arena(owner).get(..end)
    }
}

impl ArmBus for Fab {
    /// In a stretch, the node's clock goes to the instruction's step (`crate::node`'s `stretch`).
    #[inline(always)]
    fn instruction_ends(&mut self, end: impl FnOnce() -> Time) {
        if self.long.on {
            self.step_of(end());
        }
    }

    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        if let Some(s) = crate::rom::span()
            && s.holds(pa)
        {
            return self.rom_window(pa, s.base);
        }
        let i = self.view.fetch_region(pa)?;
        let r = self.view.region(i)?;
        if let Some(b) = r.backing
            && let Some((store, at)) = self.mem.stores.locate(b.store)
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
        if self.levers.mcu_wait && id == ROM_WINDOW {
            self.poll.reject();
        }
        let Some((store, base)) = self.fetch_backing(id) else {
            return [0; 4];
        };
        let bytes = self.mem.stores.boxed_bytes(store);
        let at = base.wrapping_add(off) as usize;
        match bytes.get(at..at.wrapping_add(4)) {
            Some(&[a, b, c, d]) => [a, b, c, d],
            _ => core::array::from_fn(|k| bytes.get(at.wrapping_add(k)).copied().unwrap_or(0)),
        }
    }

    #[inline(always)]
    fn fetch16(&mut self, id: u32, off: u32) -> [u8; 2] {
        if self.levers.mcu_wait && id == ROM_WINDOW {
            self.poll.reject();
        }
        let Some((store, base)) = self.fetch_backing(id) else {
            return [0; 2];
        };
        let bytes = self.mem.stores.boxed_bytes(store);
        let at = base.wrapping_add(off) as usize;
        match bytes.get(at..at.wrapping_add(2)) {
            Some(&[a, b]) => [a, b],
            _ => core::array::from_fn(|k| bytes.get(at.wrapping_add(k)).copied().unwrap_or(0)),
        }
    }

    #[inline(always)]
    fn read_plain(&mut self, pa: u32, size: u8) -> Option<u32> {
        if !self.plain_access() || self.window_away(pa) {
            return None;
        }
        let w = match size {
            1 => Width::W8,
            2 => Width::W16,
            _ => Width::W32,
        };
        self.view.read_plain(&self.mem.stores, pa, w)
    }

    #[inline(always)]
    fn write_plain(&mut self, pa: u32, size: u8, value: u32) -> bool {
        if self.levers.mcu_wait {
            self.poll.reject();
        }
        let w = match size {
            1 => Width::W8,
            2 => Width::W16,
            _ => Width::W32,
        };
        if self.window_away(pa) {
            return false;
        }
        // ahead of the DSP what it replaces is noted first ([`crate::lead`])
        if self.lead.busy && !self.lead_write(pa, w.bytes()) {
            return false;
        }
        self.plain_store() && self.view.write_plain(&mut self.mem.stores, pa, w, value)
    }

    /// A translation table word for the MMU's walk, not counted among the MCU's reads (as TIKU's node reads it).
    fn table_read(&mut self, pa: u32) -> Data {
        let reads = self.view.counters().n_reads;
        let d = match self.read_plain(pa, 4) {
            Some(v) => Data::ok(v),
            None => {
                if self.long.on {
                    self.step_of(self.long.instruction_ends());
                }
                if self.levers.mcu_wait {
                    self.poll.reject();
                }
                self.read32(pa, &Origin::default())
            }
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
        if self.lead.busy && !self.lead_access() {
            return;
        }
        if self.long.on {
            self.long_access(ctx.pc, None);
        }
        if crate::rom::span().is_some_and(|s| s.holds(pa)) {
            if self.stop.is_none() {
                self.stop = Some(crate::rom::fetch_stop(pa, ctx.lr));
            }
            out.set("the on-chip ROM: no stand-in is declared at this address");
            return;
        }
        let ac = self.cpu_ac(ctx);
        let f = {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.mem.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            bus.fetch_fault(&ac, pa, size)
        };
        out.set(f.source);
    }
}
