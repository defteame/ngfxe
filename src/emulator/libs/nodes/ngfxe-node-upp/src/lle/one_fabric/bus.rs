// SPDX-License-Identifier: MPL-2.0

//! The DSP's bus over the node's fabric: `ngfxe-cpu-c55x`'s [`C55xBus`] for [`Fab`], so a `Lead3<Fab>` runs on the
//! one fabric as the ARM does (`Arm7tdmi<_, Fab>`).
//!
//! | Space | Path |
//! |---|---|
//! | program (fetch) | the memory view's stores (not the API RAM), with no side effect; the flash window reads as its array even while the die is busy. A busy die (the NOR tripwire, for the DSP) and a bank the MCU holds are reported (`Fab::fetch_reports`) |
//! | data | the memory view (word `w` at byte `2w`), the store big-endian; no device sits in the DSP's memory. A bank the MCU holds is reported; a store another master reaches ends the quiet window; a write where the ARM executes owes the ARM its code |
//! | I/O | the I/O view (the RHEA dual view once attached, [`crate::lle::rhea`]) through the bus's device bracket, as [`crate::lle::rhea::with_io_bus`] lends it, at the step's time ([`crate::lle::rhea::dsp_ac`]) |
//!
//! Faults go back to the core as [`BusFault`]s, counted in the DSP's view: `Unmapped` where nothing decodes (a port
//! too, until the RHEA bus is attached); `Refused` for a write to the flash window, or a read of the die's busy bank
//! (`ngfxe_part_mem::nor`), which would hand the DSP status words. Faults are decided before the bus is called, never
//! on its fault path (the MCU's). The rings' gate ([`super::RingsGate`]) is no fault: an API RAM access while it holds
//! is `Stall`, counted apart with nothing else done, and the core undoes its bundle.
//!
//! The MCU's bus observer (its poll detector, its probes) sees none of the DSP's accesses. This bus writes the DSP's
//! DR4T records (LLE mode's version 2, the master column) at MCU addresses: port accesses ([`DspObs`]), and writes to
//! memory the MCU also reaches (the API RAM, the banks).
//!
//! The bracket's drain applies a device's `BusChange` to the DSP's two views only. The NOR is the only device that
//! changes a view (on the MCU's), and the DSP reaches the flash as a store, never as the device.
//!
//! This node keeps its own copy of `ngfxe_subsys_lead3::bus`: the generic paths over three references (the instance,
//! the stores, the context) compile to other code than these over one `&mut Fab`, on the DSP's hottest path.
//! `tests/lle/bus_copy.rs` holds the two equal.

use ngfxe_cpu_c55x::regs::PROG_MASK;
use ngfxe_cpu_c55x::{BusError, BusFault, C55xBus, LaterForm, Quiet, VectorReturn};
use ngfxe_emu_bus::{
    Bus, BusFault as PartFault, BusFaultKind, BusObserver, DevId, DeviceSet, Region, Stores, kind, words,
};
use ngfxe_emu_core::trace::tag;
use ngfxe_emu_core::{Access, AccessCtx, Effects, NetId, Origin, Stream, TraceRec, Width};
use ngfxe_emu_instruments::observer::access_record;
use ngfxe_part_mem::nor::NorFetch;
use ngfxe_subsys_lead3::bus::{Lead3Host, Lead3Side, Parts, PartsRef};

use super::{ANNOUNCE, DspAccessKind, IO, MEM, Role};
use crate::devs::{Devs, id, raise_into};
use crate::fabric::Fab;
use crate::lle::rhea::dsp_ac;
use crate::second::Why;

/// The port of the instruction cache's burst configuration register: word 1 of the megacell's private page `0x0800`,
/// the firmware's only write there, between CAEN and CACLR (`ngfxe_cpu_c55x::icache`) \[C, D\].
pub(crate) const CACHE_BURST_PORT: u16 = 0x0801;

/// The devices the DSP reaches through its I/O view: every block of the node but BRAIN (past the 16-bit I/O space),
/// and the RHEA latch's gaps. [`DeviceSet::bus_fault`] returns `None`: a DSP fault is never the MCU's abort.
pub(crate) struct DspDevs<'a> {
    /// The node's models.
    pub(crate) d: &'a mut Devs,
}

impl DeviceSet for DspDevs<'_> {
    fn read(&mut self, dev: DevId, a: &Access, stores: &mut Stores, fx: &mut Effects) -> u32 {
        self.d.read(None, dev, a, stores, fx)
    }
    fn write(&mut self, dev: DevId, a: &Access, value: u32, stores: &mut Stores, fx: &mut Effects) {
        self.d.write(None, dev, a, value, stores, fx);
    }
    fn raise(&mut self, net: NetId) {
        raise_into(&mut self.d.ctsi, &mut self.d.lines, net);
    }
    fn lower(&mut self, net: NetId) {
        self.d.ctsi.lower_source(u32::from(net.0));
    }
    fn bus_fault(&mut self, _: BusFaultKind, _: &AccessCtx, _: u32, _: u8, _: bool) -> Option<PartFault> {
        None
    }
    fn peek(&self, dev: DevId, off: u32, width: Width) -> Option<u32> {
        self.d.peek(None, dev, off, width)
    }
}

/// The DSP's port observer: DR4T records at the MCU's byte of the register (`rhea` + the view's `2p`) and, while a
/// transcript is written, a log of the DSP's CTSI and DSPMIF writes.
struct DspObs<'a> {
    rhea: u32,
    regs: Option<&'a mut alloc::vec::Vec<(u64, u32, u16)>>,
}

impl BusObserver for DspObs<'_> {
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
        if fx.tracing() {
            fx.trace(access_record(
                now,
                ac,
                region,
                self.rhea.wrapping_add(addr),
                value,
                size,
                false,
            ));
        }
    }

    fn write(&mut self, fx: &mut Effects, now: u64, ac: &AccessCtx, region: &Region, addr: u32, value: u32, size: u8) {
        let mcu = self.rhea.wrapping_add(addr);
        if fx.tracing() {
            fx.trace(access_record(now, ac, region, mcu, value, size, true));
        }
        if let Some(r) = self.regs.as_deref_mut()
            && matches!(region.dev, Some(id::CTSI | id::DSPMIF))
        {
            // the step the write fell in, the transcript's tick
            r.push((now, mcu, value as u16));
        }
    }
}

impl Fab {
    /// Whether the DSP's step may be crossed (`docs/architecture/machine.md#the-rule`): in a run-ahead run
    /// (`Lead3Instance::ahead`), the DSP met no event since it began and nothing waits at the step's end.
    fn step_pure(&self) -> bool {
        let Some(d) = self.dsp.as_deref() else { return false };
        let Some(a) = d.ahead else { return false };
        let fx = &self.cx.fx;
        !(d.events != a.events
            || fx.touched()
            || fx.has_diags()
            || fx.has_trace()
            || fx.is_live()
            || fx.pending_abort().is_some()
            || !self.d.lines.is_empty()
            || self.stores.has_hits()
            || d.code_owed()
            || d.arm_code.owed()
            || d.reg_log.as_ref().is_some_and(|r| !r.is_empty()))
    }

    /// One word of the DSP's I/O at `port` (`value` `None` for a read) through the I/O view's device bracket. `None`
    /// where no region decodes: the DSP's fault, counted in its I/O view.
    pub(crate) fn dsp_port(&mut self, port: u16, value: Option<u16>, pc: u32) -> Option<u16> {
        let ac = dsp_ac(self, pc);
        let d = self.dsp.as_deref_mut()?;
        // every I/O access is an event (`docs/architecture/machine.md#the-rule`), unless quiet (below)
        d.events += 1;
        let b = words::byte_of(u32::from(port));
        let Some(ri) = d.io_region(b) else {
            d.views[IO].note_fault(pc, b, value.is_some());
            return None;
        };
        // a port whose access may be quiet (`crate::quiet`): its marks before, and whether the step was touched
        let quiet = if self.quiet_ports && !matches!(self.d.dsp, crate::slot::DspSlot::Shadow(_)) {
            d.views[IO]
                .region(ri)
                .and_then(|r| crate::quiet::port(r.dev?, b.wrapping_sub(r.base), value.is_some()))
                .and_then(|p| {
                    Some((
                        p,
                        crate::quiet::marks(p, value.is_some(), &self.d)?,
                        self.cx.fx.touched(),
                    ))
                })
        } else {
            None
        };
        let d = self.dsp.as_deref_mut()?;
        // a block's register (every RHEA block is MMIO taking halfwords): the bus's own device path, in
        // `Bus::read16`'s and `Bus::write16`'s order, with the region already found
        let device = d.views[IO]
            .region(ri)
            .filter(|r| r.kind == kind::MMIO && r.accepts(Width::W16))
            .and_then(|r| Some((r.dev?, r.base)));
        // the poll wait's hint: a read of `UIFCSTR` (the first, or a translated block's once the translator has the
        // port), noted by pc for the run's end to hand on
        if value.is_none()
            && let Some((id::UIF, base)) = device
            && b.wrapping_sub(base) & !1 == ngfxe_ip_upp::uif::codec::CSTR
            && (!d.poll.on || d.poll.translated)
            && self.second.is_none()
        {
            d.poll.seen = Some(pc);
        }
        let v = {
            let mut devs = DspDevs { d: &mut self.d };
            let mut obs = DspObs {
                rhea: d.rhea.mcu_base,
                regs: d.reg_log.as_mut(),
            };
            let mut bus = Bus {
                views: &mut d.views,
                view: IO,
                stores: &mut self.stores,
                devs: &mut devs,
                ctx: &mut self.cx,
                obs: &mut obs,
            };
            match (value, device) {
                (Some(v), Some((dev, base))) => {
                    bus.views[IO].counters_mut().n_writes += 1;
                    let value = u32::from(v) & Width::W16.value_mask();
                    if let Some(r) = bus.views[IO].region(ri) {
                        bus.obs.write(&mut bus.ctx.fx, bus.ctx.now, &ac, r, b, value, 2);
                    }
                    bus.device_write(dev, &ac, b.wrapping_sub(base), Width::W16, value);
                    v
                }
                (None, Some((dev, base))) => {
                    bus.views[IO].counters_mut().n_reads += 1;
                    let mv = bus.device_read(dev, &ac, b.wrapping_sub(base), Width::W16) & Width::W16.value_mask();
                    // the region as the access left it
                    if let Some(r) = bus.views[IO].region(ri) {
                        bus.obs.mmio_read(&mut bus.ctx.fx, bus.ctx.now, &ac, r, b, mv, 2);
                    }
                    mv as u16
                }
                (Some(v), None) => {
                    bus.write_word(&ac, u32::from(port), v);
                    v
                }
                (None, None) => bus.read_word(&ac, u32::from(port)),
            }
        };
        // the lines a sink printed in the bracket with no `Effects` at hand (`rhea::with_io_bus`'s `drain`)
        self.drain();
        // quiet (`crate::quiet`): no event, and the step's touched mark restored
        if let Some((p, before, touched)) = quiet.as_ref().map(|q| (q.0, &q.1, q.2))
            && let Some(after) = crate::quiet::marks(p, value.is_some(), &self.d)
            && crate::quiet::kept(p, before, &after)
            && self.nothing_pending()
            && let others = crate::quiet::later_due(p, before, &after).is_some_and(|t| t <= self.st.others_due)
            // the quiet device phases ahead must still predict quiet (`crate::phases`), else the access is an event
            && self.phases_hold(matches!(p, crate::quiet::Port::Ctsi { sync: true }), others)
            && let Some(d) = self.dsp.as_deref_mut()
        {
            d.events -= 1;
            if !touched {
                let _ = self.cx.fx.take_touched();
            }
            self.quiet_accesses += 1;
            // the access moved the others' earliest due later: the next phase finds them all again
            // (`Fab::ctsi_only_phase` must not trust it)
            if others {
                self.st.others_due = 0;
            }
        } else if self.away
            && let Some((p, before, _)) = quiet
        {
            let kept = crate::quiet::marks(p, value.is_some(), &self.d)
                .is_some_and(|after| crate::quiet::kept(p, &before, &after));
            self.loud_port(kept);
        }
        Some(v)
    }

    /// An access of the DSP's, out on a core of its own ([`crate::beside`]), was none of a quiet port's, though the port
    /// may be: its marks `kept` or moved. For the report, and for whether one that waited came late.
    #[cold]
    fn loud_port(&mut self, kept: bool) {
        let pending = !self.nothing_pending();
        if let Some(b) = self.beside.as_deref_mut() {
            b.loud = Some(ngfxe_subsys_lead3::beside::Loud {
                moved: !kept,
                due: u64::MAX,
                until: 0,
                pending,
            });
        }
    }

    /// The flash window's die offset of program byte `a`, when `a` is in it.
    fn dsp_flash_off(&self, a: u32) -> Option<u32> {
        let d = self.dsp.as_deref()?;
        let (base, mcu, bytes) = d.flash;
        let o = a.wrapping_sub(base);
        (o < bytes).then(|| mcu.wrapping_add(o).wrapping_sub(self.d.nor.cfg.base))
    }

    /// A fetch from the flash window while the die answers anything but its array: counted, the first few announced
    /// (the NOR tripwire, for the DSP).
    fn dsp_fetch_busy(&mut self, a: u32) {
        let Some(off) = self.dsp_flash_off(a) else { return };
        let mcu = self.d.nor.cfg.base.wrapping_add(off);
        if self.d.nor.fetch(mcu, self.cx.now) != NorFetch::Status {
            return;
        }
        let Some(d) = self.dsp.as_deref_mut() else { return };
        d.events += 1;
        d.n_flash_fetch_busy += 1;
        if d.n_flash_fetch_busy <= u64::from(ANNOUNCE) {
            let die = &self.d.nor.nor;
            self.cx.fx.print(
                Stream::Stderr,
                format_args!(
                    "[nor] DSP FETCH at 0x{a:06X} (MCU 0x{mcu:08X}) while the die is not answering the array (op={} \
                     mode={}) step {}",
                    die.op, die.mode, self.cx.steps
                ),
            );
        }
    }

    /// Reports a fetch of the program bytes `[addr, addr + len)`: a busy die (`Fab::dsp_fetch_busy`) and a bank the MCU
    /// holds (as a read), each once an access at its first such byte. Called at the access the cost model counts
    /// ([`C55xBus::fill_wait`], [`C55xBus::fetched`]).
    fn fetch_reports(&mut self, addr: u32, len: u32) {
        let (busy, foreign) = self.fetch_report_sites(addr, len);
        if let Some(a) = busy {
            self.dsp_fetch_busy(a);
        }
        if let Some((_, a)) = foreign
            && self.second.is_some()
        {
            self.second_home(Why::Fetch, a);
            return;
        }
        if let (Some((k, a)), Some(d)) = (foreign, self.dsp.as_deref_mut()) {
            d.foreign_access(&mut self.cx.fx, k, false, a, a);
        }
    }

    /// A cache fill's wait without its reports ([`C55xBus::fill_wait`]): one burst read of `bytes` program bytes at
    /// `addr` (`Lead3Instance::burst_of`).
    pub(crate) fn fill_ticks(&mut self, addr: u32, bytes: u32) -> u64 {
        let Some(d) = self.dsp.as_deref_mut() else { return 0 };
        let Some(i) = d.mem_region(addr & PROG_MASK) else {
            return 0;
        };
        d.burst_of(i, u64::from(bytes.div_ceil(2)))
    }

    /// Where a fetch of the program bytes `[addr, addr + len)` would report ([`Fab::fetch_reports`]), reporting
    /// nothing: its first byte from a busy die, and its first from a bank the MCU holds (with the bank).
    pub(crate) fn fetch_report_sites(&self, addr: u32, len: u32) -> (Option<u32>, Option<(u8, u32)>) {
        let mut busy = None;
        let mut foreign = None;
        let Some(d) = self.dsp.as_deref() else {
            return (None, None);
        };
        let view = &d.views[MEM];
        let mut a = addr & PROG_MASK;
        let mut left = u64::from(len.max(1));
        while left > 0 {
            let Some(i) = d.mem_region_peek(a) else { break };
            let Some(r) = view.region(i) else { break };
            match d.role(i) {
                Some(Role::Flash) if busy.is_none() && !self.d.nor.transparent() => busy = Some(a),
                Some(Role::Bank(k)) if foreign.is_none() && !self.d.dspmif.dsp_owns(u32::from(k)) => {
                    foreign = Some((k, a));
                }
                _ => {}
            }
            // the region's bytes from `a` on, then the next region's
            let here = u64::from(r.base) + u64::from(r.size) - u64::from(a);
            if here == 0 || here >= left {
                break;
            }
            left -= here;
            a = a.wrapping_add(here as u32) & PROG_MASK;
        }
        (busy, foreign)
    }
}

impl C55xBus for Fab {
    /// The die's ([`Lead3Instance::fast_return`](crate::lle::one_fabric::Lead3Instance)): the UPP2M's is the fast one,
    /// the other dies run on the reference's.
    fn vector_return(&self) -> VectorReturn {
        if self.dsp.as_deref().is_some_and(|d| d.fast_return) {
            VectorReturn::Fast
        } else {
            VectorReturn::Slow
        }
    }

    /// The program bytes, with no side effect. The core fetches through its pre-decode cache, a process cache that the
    /// translator's decodes and a restore move, so reports wait for the access the cost model counts
    /// (`Fab::fetch_reports`) and stay a function of the machine's state.
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        let mut n = 0;
        let Some(d) = self.dsp.as_deref() else { return 0 };
        let view = &d.views[MEM];
        while n < buf.len() {
            let a = addr.wrapping_add(n as u32) & PROG_MASK;
            let Some(i) = d.mem_region_peek(a) else { break };
            if !d.roles.get(usize::from(i)).is_some_and(|r| r.fetchable()) {
                break;
            }
            let Some(r) = view.region(i) else { break };
            let Some(b) = r.backing else { break };
            let off = a - r.base;
            let take = ((r.size - off) as usize).min(buf.len() - n);
            let at = b.offset.wrapping_add(off) as usize;
            let Some(src) = self.stores.bytes(b.store).get(at..at + take) else {
                break;
            };
            buf[n..n + take].copy_from_slice(src);
            n += take;
        }
        n
    }

    /// Its refusals and stalls are mirrored, with nothing counted, by `Fab::dsp_read_refused`; `tests/lle/bus_copy.rs`
    /// holds the two equal.
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        let b = words::byte_of(word);
        let now = self.cx.now;
        let Some(d) = self.dsp.as_deref_mut() else {
            return Err(BusFault::Unmapped);
        };
        let Some(i) = d.mem_region(b) else {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, false);
            return Err(BusFault::Unmapped);
        };
        let Some((base, back)) = d.views[MEM].region(i).and_then(|r| r.backing.map(|k| (r.base, k))) else {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, false);
            return Err(BusFault::Unmapped);
        };
        let off = back.offset.wrapping_add(b - base);
        // the rings' gate: an API RAM access waits while SSSR bit 0 ("rings ready") is clear
        if d.roles[usize::from(i)] == Role::Api && d.rings_stall(self.d.ctsi.system_select()) {
            d.events += 1;
            d.n_stalled += 1;
            if self.second.is_some() {
                self.second_home(Why::Access, word);
            }
            return Err(BusFault::Stall);
        }
        match d.roles[usize::from(i)] {
            Role::Flash if !self.d.nor.nor.reads_array(off, now) => {
                d.events += 1;
                d.n_flash_read_busy += 1;
                d.views[MEM].note_fault(at.pc, b, false);
                if d.n_flash_read_busy <= u64::from(ANNOUNCE) {
                    self.cx.fx.print(
                        Stream::Stderr,
                        format_args!(
                            "[nor] DSP READ of data word 0x{word:06X} at pc=0x{:06X} while the die answers its status: \
                             refused (the DSP stops and reports)",
                            at.pc
                        ),
                    );
                }
                return Err(BusFault::Refused);
            }
            Role::Bank(n) if !self.d.dspmif.dsp_owns(u32::from(n)) => {
                if self.second.is_some() {
                    // the bank is not here ([`crate::second`])
                    self.second_home(Why::Access, word);
                    return Ok(0);
                }
                d.foreign_access(&mut self.cx.fx, n, false, b, at.pc);
            }
            _ => {}
        }
        let api = d.roles[usize::from(i)] == Role::Api;
        d.views[MEM].counters_mut().n_reads += 1;
        d.wait += d.wait_of(i);
        let k = off as usize;
        match self.stores.bytes(back.store).get(k..k + 2) {
            Some(&[hi, lo]) => {
                let v = u16::from_be_bytes([hi, lo]);
                d.observed(DspAccessKind::DataRead, word, v);
                if api && self.second.is_some() {
                    return Ok(self.second_read(word, v, at));
                }
                Ok(v)
            }
            _ => Err(BusFault::Unmapped),
        }
    }

    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        let b = words::byte_of(word);
        let Some(d) = self.dsp.as_deref_mut() else {
            return Err(BusFault::Unmapped);
        };
        let Some(i) = d.mem_region(b) else {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, true);
            return Err(BusFault::Unmapped);
        };
        let Some((base, back, writable)) = d.views[MEM]
            .region(i)
            .and_then(|r| r.backing.map(|k| (r.base, k, r.writable)))
        else {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, true);
            return Err(BusFault::Unmapped);
        };
        if !writable {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, true);
            return Err(BusFault::Refused);
        }
        let role = d.roles[usize::from(i)];
        // the rings' gate, as for a read
        if role == Role::Api && d.rings_stall(self.d.ctsi.system_select()) {
            d.events += 1;
            d.n_stalled += 1;
            if self.second.is_some() {
                self.second_home(Why::Access, word);
            }
            return Err(BusFault::Stall);
        }
        // memory the MCU reaches too, in the DSP's own node ([`crate::second`])
        if role.shared() && self.second.is_some() {
            let to = (back.store, back.offset.wrapping_add(b - base));
            return self.second_write((word, value), (role, i), to, at);
        }
        if let Role::Bank(n) = role
            && !self.d.dspmif.dsp_owns(u32::from(n))
        {
            d.foreign_access(&mut self.cx.fx, n, true, b, at.pc);
        }
        d.views[MEM].counters_mut().n_writes += 1;
        d.wait += d.wait_of(i);
        let off = back.offset.wrapping_add(b - base);
        let at_ = off as usize;
        let Some(dst) = self.stores.bytes_mut(back.store).get_mut(at_..at_ + 2) else {
            return Err(BusFault::Unmapped);
        };
        dst.copy_from_slice(&value.to_be_bytes());
        if role.shared() {
            // a write another master can see: an event, and the step touched
            d.events += 1;
            self.cx.fx.touch();
            // DR4T v2: a write the MCU can see, at the MCU's address
            if self.cx.fx.tracing()
                && let Some(m) = d.mcu_of(i, b)
            {
                self.cx.fx.trace(TraceRec {
                    ts: self.cx.now,
                    pc: at.pc,
                    addr: m,
                    value: u32::from(value),
                    size: 2,
                    is_write: true,
                    tag: tag::MEM,
                    flags: 0,
                    aux: 0,
                    lr: 0,
                    master: crate::masters::DSP,
                });
            }
        }
        if let Some(m) = d.arm_of(i, b) {
            d.arm_code.push(m, m + 2);
        }
        d.observed(DspAccessKind::DataWrite, word, value);
        Ok(())
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        if self.second.is_some() {
            return Ok(self.second_port(port, None, at.pc));
        }
        let v = self.dsp_port(port, None, at.pc).ok_or(BusFault::Unmapped)?;
        if let Some(d) = self.dsp.as_deref_mut() {
            d.observed(DspAccessKind::IoRead, u32::from(port), v);
        }
        Ok(v)
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        if self.second.is_some() {
            let _ = self.second_port(port, Some(value), at.pc);
            return Ok(());
        }
        self.dsp_port(port, Some(value), at.pc).ok_or(BusFault::Unmapped)?;
        if let Some(d) = self.dsp.as_deref_mut() {
            d.observed(DspAccessKind::IoWrite, u32::from(port), value);
        }
        Ok(())
    }

    /// The wait-loop skip's marks (`ngfxe_cpu_c55x::spin`) in a run-ahead run that allows it: the memory view's reads
    /// (a plain read's only trace here), and for every other access the events, the memory view's writes and the
    /// quiet accesses. A step observer makes the bus yield after every step, before the core asks.
    fn quiet(&mut self) -> Option<Quiet> {
        let d = self.dsp.as_deref()?;
        if !d.ahead.is_some_and(|a| a.spin) {
            return None;
        }
        let c = d.views[MEM].counters();
        // a quiet port's access (`crate::quiet`) is no event but is an access, and a waiting loop makes none
        Some(Quiet {
            reads: c.n_reads,
            other: d.events.wrapping_add(c.n_writes).wrapping_add(self.quiet_accesses),
        })
    }

    /// The reads the skip passed over, counted in the memory view as made.
    fn skip_quiet(&mut self, reads: u64) {
        if let Some(d) = self.dsp.as_deref_mut() {
            let c = d.views[MEM].counters_mut();
            c.n_reads = c.n_reads.wrapping_add(reads);
        }
    }

    /// The poll wait (`ngfxe_cpu_c55x::pollwait`) on the codec interface's `UIFCSTR`, a quiet port (`crate::quiet`)
    /// whose read moves nothing: its answer (`ngfxe_ip_upp::uif::codec::UifCodec::cstr_steady`) and the master tick at
    /// which the frame sync may next move (`u64::MAX` while the interface is stopped). `None` for every other port, or
    /// when the read would not be quiet now (as for [`C55xBus::pass_nops`], and nothing traced or pending).
    ///
    /// Exactness: only a write of `UIFCSTR` moves the latch, and only the interface's start or stop moves the frame
    /// sync (`UifCodec::sync`): the MCU's `UIFCRCR` write, the companion's paths
    /// ([`ngfxe_ip_upp::uif::codec::UifCodec::set_paths`], from the MCU's `AudioCtrlR` writes), a UPP reset, a
    /// restore. A run meets each as an event and never passes over one; between runs the node's poll gate
    /// (`crate::lle`) asks again.
    fn port_steady(&mut self, port: u16) -> Option<(u16, u64)> {
        if !self.quiet_ports || matches!(self.d.dsp, crate::slot::DspSlot::Shadow(_)) || self.d.inject.is_some() {
            return None;
        }
        // every read of a port is recorded in the DSP's own node ([`crate::second`])
        if self.cx.fx.tracing() || !self.nothing_pending() || self.second.is_some() {
            return None;
        }
        let d = self.dsp.as_deref_mut()?;
        if !(d.nop_wait.pass && d.steps.is_none()) {
            return None;
        }
        let b = words::byte_of(u32::from(port));
        let ri = d.io_region(b)?;
        let r = d.views[IO].region(ri)?;
        let (dev, off) = (r.dev?, b.wrapping_sub(r.base));
        if r.kind != kind::MMIO
            || !r.accepts(Width::W16)
            || dev != id::UIF
            || off & !1 != ngfxe_ip_upp::uif::codec::CSTR
            || crate::quiet::port(dev, off, false) != Some(crate::quiet::Port::Codec)
        {
            return None;
        }
        let l = self.d.lle.as_deref().filter(|l| !l.codec_unfitted)?;
        let (v, until) = l.codec.cstr_steady(self.cx.now);
        Some((
            v,
            if until == u64::MAX {
                u64::MAX
            } else {
                crate::node::ticks(until)
            },
        ))
    }

    /// The poll wait passed `n` reads of a port [`C55xBus::port_steady`] declared: counted in the I/O view's reads and
    /// the quiet accesses, as each read counts them (a quiet read's other marks cancel out).
    fn pass_port_reads(&mut self, _: u16, n: u64) {
        if let Some(d) = self.dsp.as_deref_mut() {
            let c = d.views[IO].counters_mut();
            c.n_reads = c.n_reads.wrapping_add(n);
        }
        self.quiet_accesses = self.quiet_accesses.wrapping_add(n);
    }

    /// Whether the repeated-NOP wait (`ngfxe_cpu_c55x::nopwait`) is allowed: no step observer is set and the tests'
    /// knob leaves it on ([`crate::UppNode::nop_wait_knob`]). The core's lines are the node's, sampled between runs.
    fn pass_nops(&mut self) -> bool {
        self.dsp
            .as_deref()
            .is_some_and(|d| d.nop_wait.pass && d.steps.is_none())
    }

    /// The memory's wait states for fetching `len` program bytes at `addr` (the [`super::DspTiming`] of the region
    /// holding `addr`, per 16 bits).
    fn fetch_wait(&mut self, addr: u32, len: u32) -> u64 {
        let Some(d) = self.dsp.as_deref_mut() else { return 0 };
        let Some(i) = d.mem_region(addr & PROG_MASK) else {
            return 0;
        };
        d.wait_of(i) * u64::from(len.div_ceil(2))
    }

    /// Whether the Lead3's instruction cache serves the program byte at `addr`: the [`super::DspTiming`]'s cache over
    /// the region's role.
    fn cacheable(&mut self, addr: u32) -> bool {
        let Some(d) = self.dsp.as_deref_mut() else { return false };
        d.mem_region(addr & PROG_MASK)
            .and_then(|i| d.role(i))
            .is_some_and(|r| d.timing.caches(r))
    }

    /// The cache's burst configuration: what the DSP last wrote to port `0x0801` (`CACHE_BURST_PORT`), the cache's
    /// `BURST_LEN` by US 6,658,578's register map (Tables 109–110 \[R\]; the page's latch, `ngfxe_ip_lead3::pages`)
    /// \[D\]. 0, the register's reset value, without LLE mode's blocks.
    fn cache_burst(&mut self) -> u8 {
        self.d
            .lle
            .as_deref()
            .and_then(|l| l.pages.first())
            .and_then(|p| p.latch(CACHE_BURST_PORT))
            .map_or(0, |v| (v & 3) as u8)
    }

    /// A cache fill's wait (`Fab::fill_ticks`) and reports (`Fab::fetch_reports`).
    fn fill_wait(&mut self, addr: u32, bytes: u32) -> u64 {
        self.fetch_reports(addr, bytes);
        self.fill_ticks(addr, bytes)
    }

    /// The reports of a fetch the instruction cache does not serve (`Fab::fetch_reports`).
    fn fetched(&mut self, addr: u32, len: u32) {
        self.fetch_reports(addr, len);
    }

    /// The data accesses' wait states since the last call.
    fn take_wait(&mut self) -> u64 {
        self.dsp.as_deref_mut().map_or(0, |d| core::mem::take(&mut d.wait))
    }

    /// Whether the rings' gate may stall an access of the next bundle: [`super::RingsGate::Access`] while SSSR bit 0 is
    /// clear (from power-on until `hw_mdi_reset`'s end, and after each UPP reset).
    fn may_stall(&mut self) -> bool {
        let sssr = self.d.ctsi.system_select();
        self.dsp.as_deref().is_some_and(|d| d.rings_stall(sssr))
    }

    /// A line of the machine's.
    fn bus_error(&mut self, e: &BusError) -> Result<(), BusFault> {
        if self.second.is_some() {
            self.second_home(Why::Access, e.pc);
        } else if let Some(d) = self.dsp.as_deref_mut() {
            d.bus_error(&mut self.cx.fx, "dsp", e);
        }
        Ok(())
    }

    /// A line of the machine's too; told nothing, the core stops there.
    fn reads_on(&mut self, f: &LaterForm) -> Result<bool, BusFault> {
        if self.second.is_some() {
            self.second_home(Why::Access, f.pc);
            return Ok(true);
        }
        let fx = &mut self.cx.fx;
        Ok(self.dsp.as_deref_mut().is_some_and(|d| d.later_form(fx, "dsp", f)))
    }
}

/// The run's questions at the machine's steps, answered for the DSP: the MCU's core never asks them (the node steps it
/// one instruction at a time, never through `RunOn::run`).
impl ngfxe_emu_core::StepCrossing for Fab {
    /// Whether to go back to the node after a step: when the node owes the core code (a device the step reached wrote
    /// the DSP's memory, so the core must drop what it pre-decoded there), after every step while a step observer is
    /// set (`crate::lle::DspObserver`), and in a run-ahead run after the step's first event.
    fn yield_after_step(&mut self) -> bool {
        self.stores.has_hits()
            || self.dsp.as_deref().is_some_and(|d| {
                d.code_owed() || d.steps.is_some() || d.ahead.is_some_and(|a| !a.cut && a.events != d.events)
            })
    }

    /// Run-ahead (`docs/architecture/machine.md#run-ahead`): the core reached the end of the machine's step in a
    /// run-ahead run (`Lead3Instance::ahead`). A pure step (`Fab::step_pure`) is crossed: the node's count and time
    /// move to the step holding `local`, whose end is the core's next edge. The steps between need only the count and
    /// the clock, as the run's horizon put no device phase, cadence or point at their ends. A `local` already in the
    /// node's step (a translated run crossed into it before a block that reaches the I/O space) crosses nothing and
    /// answers that step's end, pure or not, as the interpreter runs on in that step. Checking purity first would put
    /// a translated run's next quiet access a step after the interpreter's.
    fn cross_step(&mut self, local: u64) -> Option<u64> {
        let to = local / crate::node::TPS;
        if to == self.cx.now {
            return Some(crate::node::ticks(to.saturating_add(1)));
        }
        if !self.step_pure() {
            return None;
        }
        let k = to.checked_sub(self.cx.now)?;
        if k != 0 {
            // run the quiet device phases the horizon went past, each at its step (`crate::phases`)
            if self.qp.armed() {
                self.take_phases(to);
            }
            let k = to.saturating_sub(self.cx.now);
            self.cx.now = to;
            self.cx.steps = self.cx.steps.wrapping_add(k);
        }
        Some(crate::node::ticks(to.saturating_add(1)))
    }

    /// Whether `cross_step` would cross the step's end now (`Fab::step_pure`). A translated run makes no event before
    /// it passes the edge (blocks that may meet one stop there), so this is the answer at the edge.
    fn may_cross(&mut self) -> bool {
        self.step_pure()
    }
}

/// The one fabric as the Lead3 subsystem asks it (the UPP has one DSP), for a step observer's call
/// (`ngfxe_subsys_lead3::run::observe`). The DSP's bus is this module's copy.
impl Lead3Host for Fab {
    type Side = Devs;

    #[inline(always)]
    fn parts(&mut self) -> Option<Parts<'_, Devs>> {
        let dsp = self.dsp.as_deref_mut()?;
        Some(Parts {
            dsp,
            master: crate::masters::DSP,
            stores: &mut self.stores,
            cx: &mut self.cx,
            side: &self.d,
        })
    }

    #[inline(always)]
    fn parts_ref(&self) -> Option<PartsRef<'_, Devs>> {
        let dsp = self.dsp.as_deref()?;
        Some(PartsRef {
            dsp,
            stores: &self.stores,
            cx: &self.cx,
            side: &self.d,
        })
    }

    #[inline(always)]
    fn stores(&self) -> &Stores {
        &self.stores
    }

    #[inline(always)]
    fn flash_fetch_busy(&mut self, a: u32) {
        self.dsp_fetch_busy(a);
    }

    #[inline(always)]
    fn quiet_accesses(&self) -> u64 {
        self.quiet_accesses
    }
}

/// The node's blocks as the Lead3 subsystem's DSP bus asks them.
impl Lead3Side for Devs {
    #[inline(always)]
    fn system_select(&self) -> u16 {
        self.ctsi.system_select()
    }

    #[inline(always)]
    fn flash_reads_array(&self, off: u32, now: u64) -> bool {
        self.nor.nor.reads_array(off, now)
    }

    #[inline(always)]
    fn flash_transparent(&self) -> bool {
        self.nor.transparent()
    }

    #[inline(always)]
    fn dsp_owns(&self, bank: u8) -> bool {
        self.dspmif.dsp_owns(u32::from(bank))
    }

    #[inline(always)]
    fn lines_quiet(&self) -> bool {
        self.lines.is_empty()
    }
}
