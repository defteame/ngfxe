// SPDX-License-Identifier: MPL-2.0

//! The node's fabric ([`Fab`]) and what acts on it alone: the device phase, the quiet window, the core's interrupt
//! lines and the reset.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::slice;

use ngfxe_cpu_arm::{Ack, ArmBus, Data, FetchRegion, SourceBuf, WaitStates};
use ngfxe_emu_bus::{Bus, Device, Fidelity, Le, Rung, Stores, View};
use ngfxe_emu_core::{
    AccessAttrs, AccessCtx, BusChange, Ctx, MasterId, Origin, RegionId, ResetKind, StoreId, Time, Timed, Width,
};
use ngfxe_emu_instruments::flash_check::FlashSpace;
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_emu_instruments::probe::Probes;
use ngfxe_emu_instruments::trace::{Dr4tWriter, Header};
use ngfxe_ip_wd2::brain::{Brain, Row};
use ngfxe_subsys_lead3::instance::{Lead3Instance, MEM};

use crate::devs::{Devs, Fabric};
use crate::dsp_views;
use crate::map;
use crate::ports::{Contacts, UemOnCbus, UemPeers};
use crate::rhea_latch::RheaLatch;
use crate::runner::Runner;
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
    /// A device access since the core's lines were last worked out.
    pub(crate) lines_stale: bool,
    /// The speed switches, and whether a DSP's input may have moved since the DSPs were last sampled
    /// ([`crate::levers`]). Not state.
    pub levers: crate::levers::Levers,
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
            lines_stale: true,
            levers: crate::levers::Levers::default(),
            abort_source: "",
            stop: None,
            fetch: FetchCache::NONE,
            rom_calls: [0; crate::bootrom::ENTRIES.len()],
            run,
            dsps,
            rhea_latch: Default::default(),
            shared_past: Default::default(),
            running: 0,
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
        let ac = self.cpu_ac(ctx);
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
        let abort = self.after_cpu_access();
        Data { value: v, abort }
    }

    /// A CPU store through the bus's full path.
    #[inline(never)]
    fn cpu_write(&mut self, pa: u32, w: Width, value: u32, ctx: &Origin) -> Ack {
        let ac = self.cpu_ac(ctx);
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
            abort: self.after_cpu_access(),
        }
    }

    /// Runs the SDMA channels the MCU's store started: one that BRAIN's `DRSR` routes to the display port moves at once
    /// ([`Fab::sdma_move`]); others stay register stores.
    fn sdma_started(&mut self, pc: u32) {
        while let Some(ch) = self.d.sdma.take_started() {
            let drsr = self.d.brain.out[Row::Drsr as usize];
            if (drsr >> (4 * ch)) & 0xF == wiring::SDMA_DIF_REQUEST {
                self.sdma_move(ch, pc);
            }
        }
    }

    /// Runs a memory-to-display transfer on channel `ch` at once: `COUNT` + 1 elements of `SRCS`/`DSTS` bits from
    /// `SRCP` (step `SRCI`) to `DSTP` (step `DSTI`) through the bus, then the pointers as left, `COMMAND` 0 and the
    /// channel's line raised. A size the driver never writes moves nothing. \[S: the port passes each word on as it
    /// comes (`ngfxe_ip_wd2::dif`); the transfer's time is not modelled (known-limitations row `ngfxe-ip-wd2::sdma`).
    /// C:run: 05.50's display driver starts channel 1 (the frame, 8,192 words from the SDRAM to the port's FIFO) and
    /// enables its interrupt id `0x47C`, the IRQ controller's bank 0 bit 9; C:fw: the driver's table gives channel *n*
    /// the id `0x47D` − *n*\].
    fn sdma_move(&mut self, ch: usize, pc: u32) {
        use ngfxe_ip_wd2::sdma::{Sdma, reg};
        let s = &self.d.sdma;
        let width = |size: u32| match size {
            0x08 => Some(Width::W8),
            0x10 => Some(Width::W16),
            0x20 => Some(Width::W32),
            _ => None,
        };
        let (Some(sw), Some(dw)) = (width(s.word(ch, reg::SRCS)), width(s.word(ch, reg::DSTS))) else {
            return;
        };
        let (mut src, si) = (s.word(ch, reg::SRCP), s.word(ch, reg::SRCI));
        let (mut dst, di) = (s.word(ch, reg::DSTP), s.word(ch, reg::DSTI));
        let n = u64::from(s.word(ch, reg::COUNT)) + 1;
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
            for _ in 0..n {
                let a = Sdma::mcu_address(src);
                let v = match sw {
                    Width::W8 => u32::from(bus.read8(&ac, a)),
                    Width::W16 => u32::from(bus.read16(&ac, a)),
                    Width::W32 => bus.read32(&ac, a),
                };
                let b = Sdma::mcu_address(dst);
                match dw {
                    Width::W8 => bus.write8(&ac, b, v as u8),
                    Width::W16 => bus.write16(&ac, b, v as u16),
                    Width::W32 => bus.write32(&ac, b, v),
                }
                src = src.wrapping_add(si);
                dst = dst.wrapping_add(di);
            }
        }
        let s = &mut self.d.sdma;
        s.set_word(ch, reg::SRCP, src);
        s.set_word(ch, reg::DSTP, dst);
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

    /// After a CPU access: the lines, a refused block's stop, and whether the CPU takes a bus abort.
    #[inline]
    fn after_cpu_access(&mut self) -> bool {
        self.lines_stale = true;
        self.levers.dsp_stale = true;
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

    /// Whether a CPU store may take the shortcut: as `plain_access`, with no trace running.
    #[inline(always)]
    fn plain_store(&self) -> bool {
        self.plain_access() && !self.cx.fx.tracing()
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
        let (irq, fiq) = (d.ctsi.irq_active(), d.ctsi.ctsi.fiq_active());
        let (bank, bit) = wiring::CASCADE_IRQ;
        if irq {
            let _ = d.icv.raise(bank, bit);
        } else {
            d.icv.lower(bank, bit);
        }
        let (bank, bit) = wiring::CASCADE_FIQ;
        if fiq {
            let _ = d.ficv.raise(bank, bit);
        } else {
            d.ficv.lower(bank, bit);
        }
        let mut lines = 0;
        if d.icv.line() {
            lines |= ngfxe_cpu_arm::IRQ_LINE.0;
        }
        if d.ficv.line() {
            lines |= ngfxe_cpu_arm::FIQ_LINE.0;
        }
        self.lines_stale = false;
        ngfxe_emu_core::IrqInputs(lines)
    }

    /// The device phase at the context's `now`, skipped inside the quiet window unless forced or a model was touched:
    /// the blocks tick in order, each raise applied before the next, then the scheduler's due events, then the next
    /// quiet window.
    pub(crate) fn device_phase(&mut self, forced: bool) {
        let now = self.cx.now;
        if !forced && now < self.quiet_until && !self.cx.fx.touched() {
            return;
        }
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
            self.d.ctsi.ctsi.tick(now, &mut self.cx.fx, &mut ports);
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
            let mut target = UemOnCbus {
                uem: &mut d.uem,
                ports: UemPeers {
                    simif: &mut d.simif,
                    card: d.card.as_deref_mut(),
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
        // a retired read's `--uem-log` line; nothing prints between the UEM's observer and here
        self.obs.probe.flush(&mut self.cx.fx);
        self.drain();
        self.d
            .uif
            .tick(&mut self.cx.fx, now, None::<&mut ngfxe_ip_upp::uif::NoCamera>);
        self.drain();
        self.d.accif.tick(&mut self.cx.fx, now);
        self.drain();
        self.radio_tick(now);
        self.codec_tick(now);
        let t = Time(ticks(now));
        for k in 0..self.d.counters.len() {
            let c = &mut self.d.counters[k];
            if c.next_due() <= t {
                c.advance(t, &mut self.cx);
                self.drain();
            }
        }
        self.run_due();
        let _ = self.cx.fx.take_touched();
        self.quiet_until = self.tick_due();
        self.lines_stale = true;
        self.levers.dsp_stale = true;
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
    /// pair's lone word is dropped, and `HW_AudioInt` is raised. No microphone is modelled: its words are silence.
    ///
    /// The interface runs while started (`UIFCRCR`'s run bits, set by the A-DSP), whatever the power chip's converters
    /// do, unlike the UPP's (`ngfxe_ip_upp::uif::codec`, \[S\]): the codec model sees the sound's path always on and
    /// the microphone's as `ngfxe_pmic_uem::Uem::codec_control` has it. \[D: TIKU drives the UEME's audio clock from
    /// its GENIO0 (the board's pin table). C:run: 05.50's A-DSP answers the MCU's audio set-up (`F3/01`) only on a
    /// frame; gated by the converter, key tones started after the MCU had ended them and were not heard; free-running,
    /// they sound for ~120 ms from ~2.1 M steps after the press.\]
    fn codec_tick(&mut self, now: u64) {
        while self.d.codec.due() <= now {
            let at = self.d.codec.due();
            self.d.stereo.end_frame();
            if let Some(clip) = self.d.codec.end_frame(0) {
                // a full queue refuses the clip and counts it
                let _ = self
                    .d
                    .audio
                    .pcm(crate::codec::SOURCE, at, ngfxe_ip_upp::uif::codec::OUT_RATE_HZ, &clip);
            }
            self.d.raise(wiring::UIF_CODEC);
        }
        let audio = self.d.uem.codec_control();
        self.d
            .codec
            .set_paths(now, true, audio & ngfxe_pmic_uem::audio::MIC_ON != 0);
        self.drain();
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

    /// The earliest due of the models and the scheduler, in node ticks.
    pub(crate) fn tick_due(&self) -> u64 {
        let d = &self.d;
        let mut due = u64::MAX;
        for p in &d.pll {
            due = due.min(p.tick_due());
        }
        due = due.min(d.ctsi.ctsi.tick_due());
        due = due.min(d.uem.tick_due());
        due = due.min(d.uif.cbus.tick_due(self.cx.fx.in_callback()));
        due = due.min(d.uif.tick_due(None::<&ngfxe_ip_upp::uif::NoCamera>));
        due = due.min(d.accif.tick_due());
        due = due.min(d.codec.due());
        due = due.min(d.radio_due());
        for c in &d.counters {
            let t = c.next_due();
            if !t.is_never() {
                due = due.min(t.0.div_ceil(TPS));
            }
        }
        due.min(self.cx.sched.next())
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
        Device::reset(&mut d.sti, kind, &mut self.cx);
        d.latch.reset_state();
        for k in 0..2 {
            Device::reset(&mut d.dspmif[k], kind, &mut self.cx);
            Device::reset(&mut d.mmi[k], kind, &mut self.cx);
            Device::reset(&mut d.api[k], kind, &mut self.cx);
            Device::reset(&mut d.rhea[k], kind, &mut self.cx);
        }
        Device::reset(&mut d.dsptimer, kind, &mut self.cx);
        Device::reset(&mut d.dspsio, kind, &mut self.cx);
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
        Device::reset(&mut d.ccp, kind, &mut self.cx);
        Device::reset(&mut d.dif, kind, &mut self.cx);
        d.codec.reset();
        d.stereo.reset();
        d.audio.stop_all(self.cx.now);
        Device::reset(&mut *d.mfi, kind, &mut self.cx);
        Device::reset(&mut d.scu, kind, &mut self.cx);
        Device::reset(&mut d.coder, kind, &mut self.cx);
        // the staged receive block goes with the MFI's window; the network does not reset with the phone, and the die's
        // reset line is PUP's again
        if let Some(c) = d.radio.cell.as_deref_mut() {
            c.rx.n_staged = 0;
        }
        d.radio.resample(&d.pup);
        for l in &mut d.latches {
            Device::reset(l, kind, &mut self.cx);
        }
        d.nand.reset();
        self.rhea_latch = Default::default();
        self.shared_past = Default::default();
        self.d.mail = Default::default();
        self.d.dsps_mail = Default::default();
        self.drain();
        self.d.nor.reset(&mut self.cx.fx);
        self.drain();
        self.quiet_until = 0;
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
        if !self.plain_access() {
            return None;
        }
        let w = match size {
            1 => Width::W8,
            2 => Width::W16,
            _ => Width::W32,
        };
        self.view.read_plain(&self.stores, pa, w)
    }

    #[inline(always)]
    fn write_plain(&mut self, pa: u32, size: u8, value: u32) -> bool {
        let w = match size {
            1 => Width::W8,
            2 => Width::W16,
            _ => Width::W32,
        };
        self.plain_store() && self.view.write_plain(&mut self.stores, pa, w, value)
    }

    /// A translation table word for the MMU's walk, read as the shared default reads it but not counted among the
    /// MCU's reads: the walk is the MMU's, and how often it walks follows its TLB, which a load empties (the TLB is not
    /// state), so a count of walks would part a loaded machine's saved counters from the unbroken run's \[C:run: one
    /// walk more after a load moved `n_reads`, the only byte that differed 4 M steps on\].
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
