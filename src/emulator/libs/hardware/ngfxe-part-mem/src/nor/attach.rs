// SPDX-License-Identifier: MPL-2.0

//! The die on the bus.
//!
//! One region carries both paths. Its backing is the die, so a fetch or an array read takes the bytes straight from the
//! store with no call. Its device is this attachment, so every write enters the command state machine. Its kind says
//! who answers reads: FLASH while the die is transparent (read-array mode, no operation live), MMIO from the instant a
//! command makes it answer anything else. The bus sends every write of a region with a device to that device, whatever
//! the kind; the attach's probe write measures this (`fast_reads`).
//!
//! The kind flip is an effect: a device cannot reach the view, so [`NorAttach`] posts a [`BusChange`] that the drain
//! applies first, before the read's observer sees the region, and never counts in `n_defer_*`
//! (`docs/architecture/machine.md#effects`). The attach keeps the kinds it last set (re-derived on a load) to count
//! `n_kind_flips` exactly.
//!
//! The raw alias at `0x09000000` is a second full region over the same die and device. An `alias_delta` window would
//! answer array bytes while the die is in read-id mode. The region's wait states are the asynchronous table from reset,
//! and the burst table only after the configuration-register write.

use alloc::boxed::Box;

use ngfxe_emu_bus::{
    Backing, Bus, BusObserver, ByteOrder, DevId, Device, DeviceSet, Fidelity, Region, Rung, Stores, kind, widths,
};
use ngfxe_emu_core::{
    Access, AccessCtx, BusChange, Ctx, Effects, RegionId, RegionKind, ResetKind, StoreId, ViewId, Width,
};

use super::cmd::{INTEL_READ_ARRAY, MFR_AMD, MFR_FUJITSU, MFR_INTEL, MFR_SAMSUNG, MFR_ST};
use super::die::{Cmdset, Nor, NorConfig, NorError, mode, op};

/// `burst_enabled_at_access` while no configuration-register write has been seen since the last reset (not 0, which is
/// a legal access index).
pub const NEVER: u64 = u64::MAX;

/// The command set of a manufacturer's parts: AMD for AMD/Spansion, Samsung \[C\] and Fujitsu \[D\]; Intel for Intel
/// \[C\] and ST \[D\]. `None` for any other code: an unknown part is refused, never given a set that would decode every
/// cycle wrongly.
#[must_use]
pub const fn cmdset_for_mfr(mfr: u16) -> Option<Cmdset> {
    match mfr {
        MFR_AMD | MFR_FUJITSU | MFR_SAMSUNG => Some(Cmdset::Amd),
        MFR_INTEL | MFR_ST => Some(Cmdset::Intel),
        _ => None,
    }
}

/// How the die sits in the address space (the image apart, which the attach holds).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NorAttachConfig {
    /// The die. Its `cmdset` counts only when `cmdset_explicit`; otherwise the manufacturer `jedec.mfr` decides it.
    pub nor: NorConfig,
    /// Take `nor.cmdset` as given.
    pub cmdset_explicit: bool,
    /// The window's base (the CS0 flash window).
    pub base: u32,
    /// The window's size (at most the die's; a power of two and base-aligned when it executes).
    pub size: u32,
    /// The raw (decrypt-bypass) alias's base, or 0 for none.
    pub alias_base: u32,
    /// Whether the processor fetches from it.
    pub exec_ok: bool,
    /// The widths the window accepts; 0: all (the 0 is kept as the saved fact).
    pub widths: u8,
    /// The region's name; `None`: `"flash"`.
    pub region_name: Option<&'static str>,
    /// The alias's name; `None`: `"flash-alias"`.
    pub alias_name: Option<&'static str>,
    /// Asynchronous wait states, `[16-bit, 32-bit][sequential, non-sequential]` (the caller's, \[S\] unless measured;
    /// zero claims nothing).
    pub ws_async: [[u8; 2]; 2],
    /// Burst wait states.
    pub ws_burst: [[u8; 2]; 2],
    /// Whether the die bursts from reset. A real die resets to asynchronous read (false).
    pub burst_at_reset: bool,
    /// The die image's length: the base the `nor` section's chunks are taken against.
    pub image_bytes: usize,
}

/// What an instruction fetch at a CPU address would meet.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum NorFetch {
    /// Not the die's windows.
    Elsewhere = 0,
    /// The die, answering the array.
    Array = 1,
    /// The die, answering anything else: a fetch the silicon would hand status words.
    Status = 2,
}

/// What reads of the die move while no command and no edge of its comes ([`NorAttach::read_mark`]).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct ReadMark {
    /// The toggle bits, DQ6 and DQ2.
    toggles: (u8, u8),
    /// The reads that reached the device, the accesses timed as bursts, the array's reads through the device.
    counts: (u64, u64, u64),
}

/// The die attached to a view.
#[derive(Clone, Debug)]
pub struct NorAttach {
    /// The configuration (its facts are saved).
    pub cfg: NorAttachConfig,
    /// The die.
    pub nor: Nor,
    /// The die as laid: the base of the `nor` section.
    pub(super) image: Option<Box<[u8]>>,
    /// The device id its regions dispatch to (wiring).
    dev: DevId,
    /// The view its regions are in (wiring).
    pub(super) view: ViewId,
    /// The flash window's region (wiring).
    pub(super) region: Option<RegionId>,
    /// The raw alias's region (wiring).
    pub(super) alias: Option<RegionId>,
    /// The flash region's kind as this attach last set it (derived: re-derived on a load).
    pub(super) kind_region: RegionKind,
    /// The alias's kind as this attach last set it (derived).
    pub(super) kind_alias: RegionKind,
    /// Measured at attach time: FLASH-kind writes reach the device, so array reads may take the fast path.
    pub fast_reads: bool,
    /// The burst wait states are the ones in the regions.
    pub burst_ws_installed: bool,
    /// Reads that reached the device.
    pub n_read: u64,
    /// Writes that reached the device.
    pub n_write: u64,
    /// Counted peeks (the device's own peek entry; a snapshot saves it, so a debugger peek perturbs one).
    pub n_peek: u64,
    /// The flash region's kind flips.
    pub n_kind_flips: u64,
    /// Reads the device answered out of the array: what the fast path keeps out of the device.
    pub n_array_reads_via_device: u64,
    /// Rising edges of the die's burst configuration.
    pub n_burst_enable: u64,
    /// Wait-state installs.
    pub n_ws_installs: u64,
    /// The probe's writes (one, at attach).
    pub n_probe_writes: u64,
    /// Observation only: device accesses taken while the burst wait states were installed.
    pub n_access_burst_timed: u64,
    /// `n_read + n_write` at the configuration-register write, or [`NEVER`]; reset with the die.
    pub burst_enabled_at_access: u64,
    /// The machine tick of that write.
    pub burst_enabled_at_tick: u64,
    /// The FNV-1a-64 of the die as laid, which the `nor` section checks (derived from the image).
    pub(super) image_fnv: u64,
}

impl NorAttach {
    /// Builds the die over `store` and lays the image on it: the first half of the attach. [`NorAttach::attach`] does
    /// the rest with the bus.
    ///
    /// # Errors
    ///
    /// [`NorError::Inval`] for a zero size, a die smaller than the part, a window or image larger than the die, an
    /// alias on the window itself, or an image whose length is not `image_bytes`; [`NorError::Unsupported`] for a
    /// manufacturer with no known command set.
    pub fn new(
        cfg: NorAttachConfig,
        image: Option<Box<[u8]>>,
        stores: &mut Stores,
        store: StoreId,
        dev: DevId,
    ) -> Result<NorAttach, NorError> {
        let mem_bytes = stores.bytes(store).len();
        if cfg.size == 0
            || mem_bytes < cfg.nor.geom.total_bytes as usize
            || cfg.size as usize > mem_bytes
            || cfg.image_bytes > mem_bytes
            || (cfg.alias_base != 0 && cfg.alias_base == cfg.base)
            || image.as_ref().is_some_and(|i| i.len() != cfg.image_bytes)
        {
            return Err(NorError::Inval);
        }
        let mut cfg = cfg;
        if !cfg.cmdset_explicit {
            cfg.nor.cmdset = cmdset_for_mfr(cfg.nor.jedec.mfr).ok_or(NorError::Unsupported)?;
        }
        let nor = Nor::new(cfg.nor, stores, store)?;
        // The die was just filled with 0xFF, so anything the image does not cover is an erased cell.
        if let Some(img) = &image
            && cfg.image_bytes != 0
        {
            stores.bytes_mut(store)[..cfg.image_bytes].copy_from_slice(img);
        }
        let image_fnv = nor.base_fnv(image.as_deref(), cfg.image_bytes);
        Ok(NorAttach {
            cfg,
            nor,
            image,
            dev,
            view: ViewId(0),
            region: None,
            alias: None,
            kind_region: kind::MMIO,
            kind_alias: kind::MMIO,
            fast_reads: false,
            burst_ws_installed: false,
            n_read: 0,
            n_write: 0,
            n_peek: 0,
            n_kind_flips: 0,
            n_array_reads_via_device: 0,
            n_burst_enable: 0,
            n_ws_installs: 0,
            n_probe_writes: 0,
            n_access_burst_timed: 0,
            burst_enabled_at_access: NEVER,
            burst_enabled_at_tick: 0,
            image_fnv,
        })
    }

    /// Registers the window (and the alias) in the bus's current view, measures the write dispatch with a probe write,
    /// and resets the die to power-on: the second half of the attach. `get` finds this attach in the node's devices,
    /// whose dispatch must route the device id given to [`NorAttach::new`] to it.
    ///
    /// The probe puts the region in FLASH kind, writable, and sends one 16-bit write of 0x00FF (read array on either
    /// set) through the bus as a harness access at `ctx.now`; the device's write count then says whether FLASH-kind
    /// writes reach it. It restores the region, the die's two bytes and the counters the write moved; only the view's
    /// `n_writes`, `n_probe_writes` and `dev_touched` keep it. The reset's effects are drained here, and the access
    /// counters start from zero.
    ///
    /// # Errors
    ///
    /// [`NorError::Space`] with the view's refusal (an overlap, a full table, an executable window that is not a
    /// power of two).
    pub fn attach<D, O, B>(bus: &mut Bus<'_, D, O, B>, get: impl Fn(&mut D) -> &mut NorAttach) -> Result<(), NorError>
    where
        D: DeviceSet + ?Sized,
        O: BusObserver + ?Sized,
        B: ByteOrder,
    {
        let view_id = bus.views[bus.view].id();
        let (flash, alias) = {
            let a = get(bus.devs);
            a.view = view_id;
            let flash = a.region_desc(a.cfg.base, a.cfg.region_name.unwrap_or("flash"));
            let alias = (a.cfg.alias_base != 0)
                .then(|| a.region_desc(a.cfg.alias_base, a.cfg.alias_name.unwrap_or("flash-alias")));
            (flash, alias)
        };
        let ri = bus.views[bus.view]
            .add(flash, bus.stores)
            .map_err(|e| NorError::Space(e.code()))?;
        get(bus.devs).region = Some(RegionId(ri));
        if let Some(al) = alias {
            let ai = bus.views[bus.view]
                .add(al, bus.stores)
                .map_err(|e| NorError::Space(e.code()))?;
            get(bus.devs).alias = Some(RegionId(ai));
        }

        NorAttach::probe_write_dispatch(bus, &get);

        // Reset last: it takes the kind and the wait states from the die's reset state.
        get(bus.devs).reset(&mut bus.ctx.fx);
        bus.drain();
        let a = get(bus.devs);
        a.n_read = 0;
        a.n_write = 0;
        a.n_kind_flips = 0;
        a.n_array_reads_via_device = 0;
        Ok(())
    }

    /// The probe write ([`NorAttach::attach`]).
    fn probe_write_dispatch<D, O, B>(bus: &mut Bus<'_, D, O, B>, get: &impl Fn(&mut D) -> &mut NorAttach)
    where
        D: DeviceSet + ?Sized,
        B: ByteOrder,
        O: BusObserver + ?Sized,
    {
        let (ri, base, store, writes0, nreset0, nign0, time) = {
            let a = get(bus.devs);
            let Some(ri) = a.region else { return };
            if a.nor.mem_bytes() < 2 {
                return;
            }
            let time = a.nor.time_of(bus.ctx.now);
            (
                ri,
                a.cfg.base,
                a.nor.store(),
                a.n_write,
                a.nor.n_reset,
                a.nor.n_ignored_cmd,
                time,
            )
        };
        let Some((kind0, wr0)) = bus.views[bus.view].region(ri.0).map(|r| (r.kind, r.writable)) else {
            return;
        };
        let save = {
            let m = bus.stores.bytes(store);
            [m[0], m[1]]
        };
        if let Some(r) = bus.views[bus.view].region_mut(ri.0) {
            r.kind = kind::FLASH;
            r.writable = true; // a core without the write dispatch then stores instead of faulting
        }
        {
            let a = get(bus.devs);
            a.kind_region = kind::FLASH;
            a.n_probe_writes = a.n_probe_writes.wrapping_add(1);
        }
        bus.write16(&AccessCtx::harness(time), base, INTEL_READ_ARRAY);
        {
            let a = get(bus.devs);
            a.fast_reads = a.n_write != writes0;
            a.kind_region = kind0;
        }
        if let Some(r) = bus.views[bus.view].region_mut(ri.0) {
            r.kind = kind0;
            r.writable = wr0;
        }
        bus.stores.bytes_mut(store)[..2].copy_from_slice(&save);
        // The probe is not a guest access and must not appear as one.
        let a = get(bus.devs);
        a.n_write = writes0;
        a.nor.n_reset = nreset0;
        a.nor.n_ignored_cmd = nign0;
    }

    /// The region this attach registers at `base`: MMIO to begin with (right on every core before the probe), backed by
    /// the die, dispatching to this device, with the asynchronous wait states. Never writable: a write reaching the
    /// backing would be a routing bug, and the fault shows it.
    fn region_desc(&self, base: u32, name: &'static str) -> Region {
        Region {
            widths: if self.cfg.widths != 0 {
                self.cfg.widths
            } else {
                widths::ALL
            },
            exec_ok: self.cfg.exec_ok,
            writable: false,
            backing: Some(Backing {
                store: self.nor.store(),
                offset: 0,
            }),
            dev: Some(self.dev),
            ws: self.cfg.ws_async,
            ..Region::new(name, base, self.cfg.size, kind::MMIO)
        }
    }

    /// The device id.
    #[must_use]
    pub const fn dev(&self) -> DevId {
        self.dev
    }

    /// The view the windows are in.
    #[must_use]
    pub const fn view(&self) -> ViewId {
        self.view
    }

    /// The flash window's region, once attached.
    #[must_use]
    pub const fn region(&self) -> Option<RegionId> {
        self.region
    }

    /// The raw alias's region, once attached.
    #[must_use]
    pub const fn alias(&self) -> Option<RegionId> {
        self.alias
    }

    /// The kinds this attach last gave the flash region and the alias.
    #[must_use]
    pub const fn kinds(&self) -> (RegionKind, RegionKind) {
        (self.kind_region, self.kind_alias)
    }

    /// The die as laid.
    #[must_use]
    pub fn image(&self) -> Option<&[u8]> {
        self.image.as_deref()
    }

    /// The die's bytes as the guest left them (what `--nor-out` writes).
    #[must_use]
    pub fn die<'s>(&self, stores: &'s Stores) -> &'s [u8] {
        stores.bytes(self.nor.store())
    }

    // --- reconciliation: who answers reads, and with which timing --------------------------------------------------

    /// Whether the die answers the array: read-array mode, in every bank, with no operation, latched failure or
    /// suspended erase. Mirrors the die's own read guards.
    #[must_use]
    pub const fn transparent(&self) -> bool {
        self.nor.mode == mode::ARRAY
            && self.nor.bank_modes == 0
            && self.nor.op == op::NONE
            && !self.nor.op_failed
            && !self.nor.suspended
    }

    /// The kind the windows must have now: MMIO whenever the core cannot route FLASH-kind writes to the device, else
    /// FLASH exactly while the die is transparent.
    #[must_use]
    pub const fn want_kind(&self) -> RegionKind {
        if !self.fast_reads {
            return kind::MMIO;
        }
        if self.transparent() { kind::FLASH } else { kind::MMIO }
    }

    fn install_ws(&mut self, burst: bool, fx: &mut Effects) {
        let ws = if burst { self.cfg.ws_burst } else { self.cfg.ws_async };
        for r in [self.region, self.alias].into_iter().flatten() {
            fx.bus_change(BusChange::RegionWaitStates {
                view: self.view,
                region: r,
                ws,
            });
        }
        self.burst_ws_installed = burst;
        self.n_ws_installs = self.n_ws_installs.wrapping_add(1);
    }

    /// After every access that could change the die's mode, sets the windows' kinds, then the burst wait states, which
    /// follow the configuration register and never precede it.
    fn sync(&mut self, fx: &mut Effects) {
        let want = self.want_kind();
        if let Some(r) = self.region
            && self.kind_region != want
        {
            self.kind_region = want;
            self.n_kind_flips = self.n_kind_flips.wrapping_add(1);
            fx.bus_change(BusChange::RegionKind {
                view: self.view,
                region: r,
                kind: want,
            });
        }
        if let Some(r) = self.alias
            && self.kind_alias != want
        {
            self.kind_alias = want;
            fx.bus_change(BusChange::RegionKind {
                view: self.view,
                region: r,
                kind: want,
            });
        }
        let burst = self.nor.burst_configured || self.cfg.burst_at_reset;
        if burst != self.burst_ws_installed {
            self.install_ws(burst, fx);
        }
    }

    fn count_access(&mut self) {
        if self.burst_ws_installed {
            self.n_access_burst_timed = self.n_access_burst_timed.wrapping_add(1);
        }
    }

    // --- the device the view sees ----------------------------------------------------------------------------------

    /// A read that reached the device: counted, the die's answer, then the reconciliation.
    pub fn read(&mut self, a: &Access, stores: &Stores, fx: &mut Effects) -> u32 {
        self.n_read = self.n_read.wrapping_add(1);
        self.count_access();
        if self.transparent() {
            self.n_array_reads_via_device = self.n_array_reads_via_device.wrapping_add(1);
        }
        let v = self.nor.read(a, stores, fx);
        self.sync(fx);
        v
    }

    /// Counts `n` reads a loop that polls the die made no more, each as one it made before: the die is as they would
    /// leave it (`Nor::poll_key`).
    pub fn passed_reads(&mut self, n: u64) {
        self.n_read = self.n_read.wrapping_add(n);
        if self.burst_ws_installed {
            self.n_access_burst_timed = self.n_access_burst_timed.wrapping_add(n);
        }
        if self.transparent() {
            self.n_array_reads_via_device = self.n_array_reads_via_device.wrapping_add(n);
        }
    }

    /// What a read of the die moves while its key stands ([`Nor::poll_key`]) and its next edge is to come, for
    /// [`NorAttach::take_back`]: the toggle bits and the reads' counts.
    #[must_use]
    pub const fn read_mark(&self) -> ReadMark {
        ReadMark {
            toggles: (self.nor.dq6, self.nor.dq2),
            counts: (self.n_read, self.n_access_burst_timed, self.n_array_reads_via_device),
        }
    }

    /// Takes back the reads since `m`: no command and no edge of the die's came since.
    pub const fn take_back(&mut self, m: &ReadMark) {
        (self.nor.dq6, self.nor.dq2) = m.toggles;
        (self.n_read, self.n_access_burst_timed, self.n_array_reads_via_device) = m.counts;
    }

    /// A write: counted, the die's command cycle, the burst enable's rising edge noted, then the reconciliation.
    pub fn write(&mut self, a: &Access, value: u32, stores: &mut Stores, fx: &mut Effects) {
        let was_burst = self.nor.burst_configured;
        self.n_write = self.n_write.wrapping_add(1);
        self.count_access();
        self.nor.write(a, value, stores, fx);
        // The rising edge of the die's flag, not an opcode: the two sets reach it by different routes.
        if !was_burst && self.nor.burst_configured {
            self.n_burst_enable = self.n_burst_enable.wrapping_add(1);
            self.burst_enabled_at_access = self.n_read.wrapping_add(self.n_write);
            self.burst_enabled_at_tick = self.nor.now_of(a.time);
        }
        self.sync(fx);
    }

    /// The side-effect-free peek, for debuggers: the array, uncounted.
    #[must_use]
    pub fn peek(&self, stores: &Stores, off: u32, width: Width) -> u32 {
        self.nor.peek(stores, off, width)
    }

    /// The device's peek entry: the array, counted (`n_peek` is saved state).
    pub fn peek_counted(&mut self, stores: &Stores, off: u32, width: Width) -> u32 {
        self.n_peek = self.n_peek.wrapping_add(1);
        self.nor.peek(stores, off, width)
    }

    /// A reset of any kind: resets the die, reopens the burst-ordering window and sets the wait states from the reset
    /// state. The kind and wait-state changes wait on `fx` for its holder's next drain. Cumulative counters survive.
    pub fn reset(&mut self, fx: &mut Effects) {
        self.nor.reset();
        self.burst_enabled_at_access = NEVER;
        self.burst_enabled_at_tick = 0;
        self.n_access_burst_timed = 0;
        self.burst_ws_installed = !self.cfg.burst_at_reset;
        self.sync(fx);
    }

    /// Host-side load: `bytes` at die offset `off`, with no command sequence and no program semantics, to seed an image
    /// or a fixture (never the guest's path). The dirty map covers it.
    ///
    /// # Errors
    ///
    /// [`NorError::Inval`] outside the die: refused, not truncated.
    pub fn load(&self, stores: &mut Stores, off: usize, bytes: &[u8]) -> Result<(), NorError> {
        let mem = self.nor.mem_bytes();
        if off > mem || bytes.len() > mem - off {
            return Err(NorError::Inval);
        }
        stores.bytes_mut(self.nor.store())[off..off + bytes.len()].copy_from_slice(bytes);
        self.nor.mark_written(stores, off, bytes.len());
        Ok(())
    }

    /// Whether no burst-timed access preceded the burst-enable write. It reads the installed timing, which also covers
    /// the fetches this layer never sees.
    #[must_use]
    pub const fn burst_ordering_ok(&self) -> bool {
        !(self.burst_ws_installed && self.burst_enabled_at_access == NEVER)
    }

    /// What an instruction fetch at CPU address `addr` would meet at machine tick `now`: the die's `reads_array` for an
    /// address in its windows. The fetch path never asks the die; the runner asks this to count the fetches the part
    /// would have answered with status.
    #[must_use]
    pub fn fetch(&self, addr: u32, now: u64) -> NorFetch {
        let off = if self.region.is_some() && addr.wrapping_sub(self.cfg.base) < self.cfg.size {
            addr.wrapping_sub(self.cfg.base)
        } else if self.alias.is_some() && addr.wrapping_sub(self.cfg.alias_base) < self.cfg.size {
            addr.wrapping_sub(self.cfg.alias_base)
        } else {
            return NorFetch::Elsewhere;
        };
        if self.nor.reads_array(off, now) {
            NorFetch::Array
        } else {
            NorFetch::Status
        }
    }
}

/// The attach as a [`Device`] of its node: a split borrow of the attach and the store arena, made by the node's
/// dispatch for one access (no allocation, no `dyn`).
#[derive(Debug)]
pub struct NorDev<'a> {
    /// The attach.
    pub att: &'a mut NorAttach,
    /// The node's stores (the die's array is one of them).
    pub stores: &'a mut Stores,
}

impl Device for NorDev<'_> {
    /// Its known-limitations row (`ngfxe-part-mem::nor`).
    const FIDELITY: Fidelity = Fidelity {
        device: "nor",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.att.read(a, self.stores, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.att.write(a, value, self.stores, fx);
    }

    fn peek(&self, off: u32, width: Width) -> Option<u32> {
        Some(self.att.peek(self.stores, off, width))
    }

    fn peek_counted(&mut self, off: u32, width: Width) -> Option<u32> {
        Some(self.att.peek_counted(self.stores, off, width))
    }

    fn reset(&mut self, _kind: ResetKind, cx: &mut Ctx) {
        self.att.reset(&mut cx.fx);
    }
}
