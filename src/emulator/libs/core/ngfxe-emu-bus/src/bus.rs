// SPDX-License-Identifier: MPL-2.0

//! The bus: one master's reads, writes and peeks through its view, with the device bracket
//! (`docs/architecture/machine.md#effects`). A [`Bus`] borrows the node's views, stores, devices, context and observer
//! while one master runs (a CPU quantum, a DMA engine's advance), over views of one byte order.
//!
//! Every path keeps this order:
//!
//! * Resolve: no region, or an UNMAPPED one, faults (unmodelled); a refused width is counted, then faults. A fault
//!   counts, records its 64 KiB window, asks the part's bus-fault answer only for the processor's own accesses, and
//!   latches an abort when the part aborts (a bus abort, taken by the CPU) or the policy is ABORT (a model stop). It
//!   returns the policy's value.
//! * Reads: counted. An MMIO region's device answers at its offset (unaligned, unaliased), then the observer sees the
//!   value. Memory is read unobserved at the aligned address in the view's order, through an alias or a crossed
//!   window.
//! * Writes: counted; the observer sees the value first. A region with a device sends it every write, whatever its
//!   kind (a NOR keeps its backing for fetches while its device takes the writes). Otherwise a write to a
//!   non-writable region faults (counted, recorded, never landed), and one to a `notify` region ends the quiet window.
//! * The bracket: a device access marks the context touched and runs in callback phase; the outermost one drains the
//!   effects before the access returns ([`ngfxe_emu_core::Ctx::drain`]).

use ngfxe_emu_core::{
    Abort, Access, AccessCtx, AccessKind, BusChange, Ctx, EffectSink, Effects, FaultPolicy, NetId, StoreId, ViewId,
    Width,
};

use crate::device::{BusFault, BusFaultKind, DevId, DeviceSet};
use crate::order::{Be32, ByteOrder, Order, crossed};
use crate::store::Stores;
use crate::view::{Region, View, kind};

/// Watches accesses without changing them (the probe hook, trace sink and poll detector). Every method is empty by
/// default; with [`NoObserver`] the calls compile to nothing.
///
/// The region handed over is as it is at that moment: after a read's access and drain (a device's kind flip applied),
/// before a write's. The trace reads its kind then (the probe hook fires only for MMIO; the DR4T record is tagged MMIO
/// or MEM).
///
/// Through `fx` an observer emits at the access, in order among the devices' own output: a line
/// ([`Effects::print`]) or a DR4T record ([`Effects::trace`]). It queues nothing else there.
#[allow(clippy::too_many_arguments)]
pub trait BusObserver {
    /// A read from an MMIO region, after the device answered and the effects drained.
    #[inline]
    fn mmio_read(
        &mut self,
        fx: &mut Effects,
        now: u64,
        ac: &AccessCtx,
        region: &Region,
        addr: u32,
        value: u32,
        size: u8,
    ) {
        let _ = (fx, now, ac, region, addr, value, size);
    }
    /// A write to any region, before it reaches the device or the memory.
    #[inline]
    fn write(&mut self, fx: &mut Effects, now: u64, ac: &AccessCtx, region: &Region, addr: u32, value: u32, size: u8) {
        let _ = (fx, now, ac, region, addr, value, size);
    }
    /// An access no region of view `view` decodes (below or past its decode `limit`), after the fault path counted it;
    /// not one a region refuses. It carries no written value: that would slow `write`'s hot path.
    #[inline]
    fn undecoded(
        &mut self,
        fx: &mut Effects,
        now: u64,
        ac: &AccessCtx,
        (view, limit): (ViewId, u64),
        addr: u32,
        size: u8,
        is_write: bool,
    ) {
        let _ = (fx, now, ac, view, limit, addr, size, is_write);
    }
}

/// No observer.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NoObserver;

impl BusObserver for NoObserver {}

/// One master's bus: a split borrow of the node's parts, over views of one byte order `B`.
#[derive(Debug)]
pub struct Bus<'a, D: ?Sized, O: ?Sized, B: ByteOrder = Be32> {
    /// The node's views.
    pub views: &'a mut [View<B>],
    /// The accessing master's view: an index into `views`.
    pub view: usize,
    /// The node's stores.
    pub stores: &'a mut Stores,
    /// The node's devices.
    pub devs: &'a mut D,
    /// The machine context.
    pub ctx: &'a mut Ctx,
    /// The observer.
    pub obs: &'a mut O,
}

/// The drain's target: the node's fabric and views.
struct Sink<'s, D: ?Sized, B: ByteOrder> {
    views: &'s mut [View<B>],
    devs: &'s mut D,
}

impl<D: DeviceSet + ?Sized, B: ByteOrder> EffectSink for Sink<'_, D, B> {
    fn raise(&mut self, net: NetId) {
        self.devs.raise(net);
    }
    fn lower(&mut self, net: NetId) {
        self.devs.lower(net);
    }
    fn bus_change(&mut self, change: BusChange) {
        for v in self.views.iter_mut() {
            v.apply(&change);
        }
    }
}

/// `addr` moved by the region's alias delta, wrapping.
#[inline]
const fn eff_addr(r: &Region, addr: u32) -> u32 {
    addr.wrapping_add(r.alias_delta as u32)
}

impl<D: DeviceSet + ?Sized, O: BusObserver + ?Sized, B: ByteOrder> Bus<'_, D, O, B> {
    /// The accessing master's view.
    #[inline]
    #[must_use]
    pub fn cur(&self) -> &View<B> {
        &self.views[self.view]
    }

    #[inline]
    fn cur_mut(&mut self) -> &mut View<B> {
        &mut self.views[self.view]
    }

    /// Applies every pending effect (after an access, and after a model that ran outside a callback).
    pub fn drain(&mut self) {
        let mut sink = Sink {
            views: &mut *self.views,
            devs: &mut *self.devs,
        };
        self.ctx.drain(&mut sink);
    }

    #[allow(clippy::too_many_arguments)]
    fn fault(
        &mut self,
        ac: &AccessCtx,
        addr: u32,
        size: u8,
        is_write: bool,
        region: &'static str,
        unmodelled: bool,
        kind: BusFaultKind,
    ) -> u32 {
        self.cur_mut().note_fault(ac.origin.pc, addr, is_write);
        let mut source = region;
        let mut bus = false;
        if ac.from_cpu()
            && let Some(bf) = self.devs.bus_fault(kind, ac, addr, size, is_write)
            && bf.abort
        {
            bus = true;
            source = bf.source;
        }
        if bus || self.ctx.fx.fault_policy() == FaultPolicy::Abort {
            self.ctx.fx.abort(Abort {
                addr,
                pc: ac.origin.pc,
                lr: ac.origin.lr,
                size,
                is_write,
                unmodelled,
                bus,
                region: source,
            });
        }
        if kind == BusFaultKind::Undecoded {
            let v = self.cur();
            let at = (v.id(), v.geometry().limit());
            self.obs
                .undecoded(&mut self.ctx.fx, self.ctx.now, ac, at, addr, size, is_write);
        }
        self.ctx.fx.fault_value(size)
    }

    #[inline]
    fn resolve(&mut self, ac: &AccessCtx, addr: u32, w: Width, is_write: bool) -> Result<u8, u32> {
        let v = self.cur();
        let Some(i) = v
            .region_fast(addr)
            .filter(|&i| v.region[usize::from(i)].kind != kind::UNMAPPED)
        else {
            return Err(self.fault(ac, addr, w.bytes(), is_write, "unmapped", true, BusFaultKind::Undecoded));
        };
        let r = &v.region[usize::from(i)];
        if !r.accepts(w) {
            let name = r.name;
            self.cur_mut().counters.n_width_violations += 1;
            return Err(self.fault(ac, addr, w.bytes(), is_write, name, false, BusFaultKind::Width));
        }
        Ok(i)
    }

    /// The device bracket, read side, for accesses the map sends to device `dev` and for calls outside the map. The
    /// device is told the view's space.
    pub fn device_read(&mut self, dev: DevId, ac: &AccessCtx, off: u32, w: Width) -> u32 {
        let a = Access::new(ac, self.views[self.view].space(), off, w, AccessKind::Read);
        let cb = self.ctx.fx.enter_callback(false);
        let v = self.devs.read(dev, &a, self.stores, &mut self.ctx.fx);
        if self.ctx.fx.leave_callback(cb) {
            self.drain();
        }
        v
    }

    /// The device bracket, write side, with the view's space as [`Bus::device_read`].
    pub fn device_write(&mut self, dev: DevId, ac: &AccessCtx, off: u32, w: Width, value: u32) {
        let a = Access::new(ac, self.views[self.view].space(), off, w, AccessKind::Write);
        let cb = self.ctx.fx.enter_callback(true);
        self.devs.write(dev, &a, value, self.stores, &mut self.ctx.fx);
        if self.ctx.fx.leave_callback(cb) {
            self.drain();
        }
    }

    /// The bytes behind a memory access at aligned `a` on region `i`, through its alias if any.
    #[inline]
    fn backed(&self, i: u8, a: u32, n: usize) -> Option<&[u8]> {
        let v = self.cur();
        let j = if v.region[usize::from(i)].alias_delta != 0 {
            v.region_at(a)?
        } else {
            i
        };
        let t = &v.region[usize::from(j)];
        let b = t.backing?;
        match v.resolved(j) {
            Some(e) => self
                .stores
                .read_boxed(StoreId(e.boxed), e.base.wrapping_add(a.wrapping_sub(t.base)), e.end, n),
            None => self
                .stores
                .read(b.store, b.offset.wrapping_add(a.wrapping_sub(t.base)), n),
        }
    }

    #[inline]
    fn read(&mut self, ac: &AccessCtx, addr: u32, w: Width) -> u32 {
        let i = match self.resolve(ac, addr, w, false) {
            Ok(i) => i,
            Err(fv) => return fv,
        };
        let v = self.cur_mut();
        v.counters.n_reads += 1;
        // the fields alone, not a copy of the region: every load takes this path
        let (rkind, rdev, rbase) = {
            let r = &v.region[usize::from(i)];
            (r.kind, r.dev, r.base)
        };
        if rkind == kind::MMIO {
            let Some(dev) = rdev else { return 0 };
            let mv = self.device_read(dev, ac, addr.wrapping_sub(rbase), w) & w.value_mask();
            // the region as the access left it (the trace reads it then)
            let now = &self.views[self.view].region[usize::from(i)];
            self.obs
                .mmio_read(&mut self.ctx.fx, self.ctx.now, ac, now, addr, mv, w.bytes());
            return mv;
        }
        let align = u32::from(w.bytes()) - 1;
        let v = self.cur();
        let r = &v.region[usize::from(i)];
        let a = eff_addr(r, addr) & !align;
        // a crossed window: the cell's other end, in the backing's order
        if let Some(o) = self.crossed_at(i, a) {
            return match self.backed(i, crossed(a, u32::from(w.bytes())), usize::from(w.bytes())) {
                None => 0,
                Some(b) => o.load(b),
            };
        }
        // an alias that finds no backing reads 0
        match self.backed(i, a, usize::from(w.bytes())) {
            None => 0,
            Some(b) => B::load(b),
        }
    }

    /// The backing's order where an access at effective address `a` on region `i` (through its alias if any) lands in
    /// a crossed window.
    #[inline(always)]
    fn crossed_at(&self, i: u8, a: u32) -> Option<Order> {
        if !B::CROSSES {
            return None;
        }
        let v = self.cur();
        let r = &v.region[usize::from(i)];
        let j = if r.alias_delta != 0 { v.region_at(a)? } else { i };
        v.region[usize::from(j)].crossed::<B>()
    }

    #[inline]
    fn write(&mut self, ac: &AccessCtx, addr: u32, w: Width, value: u32) {
        let Ok(i) = self.resolve(ac, addr, w, true) else { return };
        let v = self.cur_mut();
        v.counters.n_writes += 1;
        let value = value & w.value_mask();
        let r = &self.views[self.view].region[usize::from(i)];
        self.obs
            .write(&mut self.ctx.fx, self.ctx.now, ac, r, addr, value, w.bytes());
        let (rdev, rbase) = (r.dev, r.base);
        if let Some(dev) = rdev {
            self.device_write(dev, ac, addr.wrapping_sub(rbase), w, value);
            return;
        }
        let a = addr & !(u32::from(w.bytes()) - 1);
        if B::CROSSES {
            let r = &self.views[self.view].region[usize::from(i)];
            if let Some(o) = self.crossed_at(i, eff_addr(r, a)) {
                self.wr_crossed(ac, i, a, w, value, o);
                return;
            }
        }
        let laid = B::lay(value);
        self.wr_target(ac, i, a, B::lanes(&laid, usize::from(w.bytes())));
    }

    /// A store into a crossed window ([`crate::Region::layout`]): lands as [`Bus::wr_target`] does, with the value laid
    /// in the backing's order `o` at the cell's other end ([`crossed`]).
    #[cold]
    #[inline(never)]
    fn wr_crossed(&mut self, ac: &AccessCtx, ri: u8, addr: u32, w: Width, value: u32, o: Order) {
        let r = &self.cur().region[usize::from(ri)];
        let a = crossed(eff_addr(r, addr), u32::from(w.bytes()));
        let laid = o.lay(value);
        self.land(ac, ri, addr, a, o.lanes(&laid, usize::from(w.bytes())));
    }

    /// Lands a write at `addr` moved by region `ri`'s alias ([`Bus::land`]).
    fn wr_target(&mut self, ac: &AccessCtx, ri: u8, addr: u32, bytes: &[u8]) {
        let a = eff_addr(&self.cur().region[usize::from(ri)], addr);
        self.land(ac, ri, addr, a, bytes);
    }

    /// Lands a store's `bytes` on region `ri` at `a` (past an alias or at a crossed window's other end), in order: a
    /// non-writable region faults at the store's own address `addr` (never a silent no-op); then the alias; then the
    /// notify flag; then the store, its dirty map and its watches.
    #[inline(always)]
    fn land(&mut self, ac: &AccessCtx, ri: u8, addr: u32, a: u32, bytes: &[u8]) {
        let v = self.cur();
        let r = &v.region[usize::from(ri)];
        if !r.writable {
            let name = r.name;
            let _ = self.fault(ac, addr, bytes.len() as u8, true, name, false, BusFaultKind::ReadOnly);
            return;
        }
        let j = if r.alias_delta != 0 {
            match v.region_at(a) {
                Some(j) => j,
                None => return,
            }
        } else {
            ri
        };
        let t = &v.region[usize::from(j)];
        let Some(b) = t.backing else { return };
        let (notify, off) = (t.notify, b.offset.wrapping_add(a.wrapping_sub(t.base)));
        // the box where the region is resolved; the dirty map and watches stay the store's
        let boxed = v
            .resolved(j)
            .map(|e| (StoreId(e.boxed), e.base.wrapping_add(a.wrapping_sub(t.base)), e.end));
        if notify {
            self.ctx.fx.touch();
        }
        let _ = match boxed {
            Some((bx, at, end)) => self.stores.write_boxed(b.store, off, bx, at, end, bytes),
            None => self.stores.write(b.store, off, bytes),
        };
    }

    /// A byte load.
    #[inline]
    pub fn read8(&mut self, ac: &AccessCtx, addr: u32) -> u8 {
        self.read(ac, addr, Width::W8) as u8
    }

    /// A span's byte loads at once: fills `out` as `out.len()` calls of [`Bus::read8`] from `addr` would, counted the
    /// same, where the span lies in one region of plain memory ([`View::read_plain_span`]). `false` otherwise, nothing
    /// read or counted.
    pub fn read_plain_span(&mut self, addr: u32, out: &mut [u8]) -> bool {
        let v = &mut self.views[self.view];
        v.read_plain_span(self.stores, addr, out)
    }

    /// A halfword load, in the view's order at `addr & !1`.
    #[inline]
    pub fn read16(&mut self, ac: &AccessCtx, addr: u32) -> u16 {
        self.read(ac, addr, Width::W16) as u16
    }

    /// A word load, in the view's order at `addr & !3`.
    #[inline]
    pub fn read32(&mut self, ac: &AccessCtx, addr: u32) -> u32 {
        self.read(ac, addr, Width::W32)
    }

    /// A byte store.
    #[inline]
    pub fn write8(&mut self, ac: &AccessCtx, addr: u32, v: u8) {
        self.write(ac, addr, Width::W8, u32::from(v));
    }

    /// A halfword store, in the view's order at `addr & !1`.
    #[inline]
    pub fn write16(&mut self, ac: &AccessCtx, addr: u32, v: u16) {
        self.write(ac, addr, Width::W16, u32::from(v));
    }

    /// A word store, in the view's order at `addr & !3`.
    #[inline]
    pub fn write32(&mut self, ac: &AccessCtx, addr: u32, v: u32) {
        self.write(ac, addr, Width::W32, v);
    }

    /// A side-effect-free read for the debugger: no device, no fault, no count. `false` when a byte does not decode to
    /// backing (a device-owned backing is read even in MMIO kind).
    pub fn peek(&self, addr: u32, out: &mut [u8]) -> bool {
        for (i, o) in out.iter_mut().enumerate() {
            let at = addr.wrapping_add(i as u32);
            let v = self.cur();
            let Some(ri) = v.region_at(at) else { return false };
            let r = &v.region[usize::from(ri)];
            let e = eff_addr(r, at);
            // a crossed window's byte at the cell's other end
            let e = if self.crossed_at(ri, e).is_some() {
                crossed(e, 1)
            } else {
                e
            };
            match self.backed(ri, e, 1) {
                Some(b) => *o = b[0],
                None => return false,
            }
        }
        true
    }

    /// The answer to a fetch from `addr` that no executable region backs: always an abort, with the part's words or the
    /// space's own.
    pub fn fetch_fault(&mut self, ac: &AccessCtx, addr: u32, size: u8) -> BusFault {
        let mut out = BusFault {
            abort: true,
            source: "no executable region decodes it",
        };
        if let Some(bf) = self.devs.bus_fault(BusFaultKind::Fetch, ac, addr, size, false) {
            out.source = bf.source;
        }
        out
    }
}

/// A word master's accesses, on big-endian views only ([`crate::words`]: word `w` is bytes `2w`, `2w + 1`, most
/// significant first).
impl<D: DeviceSet + ?Sized, O: BusObserver + ?Sized> Bus<'_, D, O, Be32> {
    /// A word master's load of 16-bit word `word`: the halfword load at byte [`crate::words::byte_of`]`(word)`, so a
    /// device (at offset `2(word − base)`), a store, a fault and the counters behave as for a halfword.
    #[inline]
    pub fn read_word(&mut self, ac: &AccessCtx, word: u32) -> u16 {
        self.read16(ac, crate::words::byte_of(word))
    }

    /// A word master's store of 16-bit word `word`, as [`Bus::read_word`].
    #[inline]
    pub fn write_word(&mut self, ac: &AccessCtx, word: u32, v: u16) {
        self.write16(ac, crate::words::byte_of(word), v);
    }
}

impl<B: ByteOrder> View<B> {
    /// The executable, backed region a processor may fetch `addr` from, or `None` (the CPU binding then parks the
    /// fetch on [`SENTINEL`](crate::SENTINEL) and latches a prefetch abort).
    #[inline]
    #[must_use]
    pub fn fetch_region(&self, addr: u32) -> Option<u8> {
        let i = self.region_fast(addr)?;
        let r = &self.region[usize::from(i)];
        (r.exec_ok && r.backing.is_some()).then_some(i)
    }
}

/// A DMA engine's port: the bus with the engine's requester stamped on every access. It is built from a split borrow
/// without the engine, so the engine reaches every other device and store.
#[derive(Debug)]
pub struct MasterPort<'p, 'a, D: ?Sized, O: ?Sized, B: ByteOrder = Be32> {
    /// The bus.
    pub bus: &'p mut Bus<'a, D, O, B>,
    /// The engine as a requester: its master id, `AccessAttrs::DMA`, the time.
    pub ac: AccessCtx,
}

impl<D: DeviceSet + ?Sized, O: BusObserver + ?Sized, B: ByteOrder> MasterPort<'_, '_, D, O, B> {
    /// A byte load.
    pub fn read8(&mut self, addr: u32) -> u8 {
        let ac = self.ac;
        self.bus.read8(&ac, addr)
    }
    /// A halfword load.
    pub fn read16(&mut self, addr: u32) -> u16 {
        let ac = self.ac;
        self.bus.read16(&ac, addr)
    }
    /// A word load.
    pub fn read32(&mut self, addr: u32) -> u32 {
        let ac = self.ac;
        self.bus.read32(&ac, addr)
    }
    /// A byte store.
    pub fn write8(&mut self, addr: u32, v: u8) {
        let ac = self.ac;
        self.bus.write8(&ac, addr, v);
    }
    /// A halfword store.
    pub fn write16(&mut self, addr: u32, v: u16) {
        let ac = self.ac;
        self.bus.write16(&ac, addr, v);
    }
    /// A word store.
    pub fn write32(&mut self, addr: u32, v: u32) {
        let ac = self.ac;
        self.bus.write32(&ac, addr, v);
    }
    /// The engine's own effects. Its raises outside any callback are applied by the next drain, before the next
    /// access's deferred effects.
    pub fn fx(&mut self) -> &mut Effects {
        &mut self.bus.ctx.fx
    }
}
