// SPDX-License-Identifier: MPL-2.0

//! The DSP's bus: the fabric serves `C55xBus` while the DSP runs ([`Fab::running`]), its memory through the Lead3
//! subsystem's generic bus (`ngfxe_subsys_lead3::bus`) and its I/O through the node's blocks on its RHEA view
//! ([`Fab::dsp_port`]), each access as the DSP's master.
//!
//! Byte order \[D\]: the generic bus reads every store as the DSP's big-endian words, and the node keeps its stores so
//! (`crate::dsp_views`) but for the NOR and the SDRAM, which hold the MCU's little-endian halfwords: in their windows a
//! data word is the MCU's halfword at the same byte (the subsystem's `read_le` and `write_le`), and a fetch from the
//! NOR exchanges each halfword's bytes (`C55xBus::fetch`) \[C:fw: the reset handler's tables, its copy records' sources
//! and the code it copies read right only so, TIKU's rule; the SDRAM's by its sounds, `crate::dsp_views`; C:run\].
//!
//! The node's side of the subsystem ([`Lead3Side`] for [`Devs`]): the CTSI's system select for the rings' gate
//! (`crate::dsp`), the NOR die at flash 0, every bank the DSP's (no register of this die is seen to hand the DSP's
//! memory between masters), the lines quiet once drained.

use ngfxe_cpu_c55x::regs::PROG_MASK;
use ngfxe_cpu_c55x::{BusError, BusFault, C55xBus, CoreFacts, LaterForm, LineFall, Quiet};
use ngfxe_emu_bus::{Bus, NoObserver, Stores, words};
use ngfxe_emu_core::{AccessAttrs, AccessCtx, Origin, StepCrossing, StoreId, Stream, Time};
use ngfxe_subsys_lead3::bus::{self as lead3, Lead3Host, Lead3Side, Parts, PartsRef};
use ngfxe_subsys_lead3::instance::{IO, MEM, Role};

use crate::devs::Devs;
use crate::dsp_views::{fetched, in_sdram};
use crate::fabric::{Fab, TPS, ticks};
use crate::quiet::Moves;
use crate::second::Why;

impl Fab {
    /// Whether program byte `b` lies in the DSP's flash window.
    #[inline(always)]
    pub(crate) fn in_flash(&self, b: u32) -> bool {
        self.dsp
            .as_deref()
            .is_some_and(|d| b.wrapping_sub(d.flash.0) < d.flash.2)
    }

    /// Whether the store behind program byte `b` holds the MCU's halfwords: the NOR's and the SDRAM's windows.
    #[inline(always)]
    fn in_mcu_order(&self, b: u32) -> bool {
        in_sdram(b) || self.in_flash(b)
    }

    /// Where the DSP's program byte `b` lies: its store and the offset there.
    pub(crate) fn dsp_place(&self, b: u32) -> Option<(StoreId, u32)> {
        let d = self.dsp.as_deref()?;
        let r = d.views[MEM].region(d.mem_region_peek(b)?)?;
        let k = r.backing?;
        Some((k.store, k.offset.wrapping_add(b - r.base)))
    }

    /// Whether the DSP's API RAM, the one memory here whose writes are events, holds `value` at program byte `b` already
    /// ([`crate::levers::QUIET_WRITES`]): then the DSP's event count and the step's touched mark, to put back after the
    /// write.
    pub(crate) fn api_holds(&self, b: u32, value: u16) -> Option<(u64, bool)> {
        let d = self.dsp.as_deref()?;
        let i = d.mem_region_peek(b)?;
        if d.role(i) != Some(Role::Api) {
            return None;
        }
        let (store, at) = self.dsp_place(b)?;
        let at = at as usize;
        let held = self.mem.stores.bytes(store).get(at..at + 2)?;
        (*held == value.to_be_bytes()).then(|| (d.events, self.cx.fx.touched()))
    }

    /// Whether the DSP's read of data word `word` would be refused, stall, or be counted and printed about: such a read
    /// is the interpreter's in a block (`crate::dsp_xlat`). What this node's [`C55xBus::read`] would answer, with nothing
    /// counted. After the MCU's lead, what waits for the MCU too (`crate::lead`).
    #[must_use]
    pub fn dsp_read_refused(&self, word: u32) -> bool {
        let b = words::byte_of(word);
        if self.dsp_stops_here() || (self.lead.live && in_sdram(b) && self.lead_waits(b, false)) {
            return true;
        }
        let Some(d) = self.dsp.as_deref() else { return true };
        let Some(i) = d.mem_region_peek(b) else { return true };
        let Some((base, back)) = d.views[MEM].region(i).and_then(|r| r.backing.map(|k| (r.base, k))) else {
            return true;
        };
        let off = back.offset.wrapping_add(b - base);
        let role = d.role(i);
        (role == Some(Role::Api) && d.rings_stall(self.d.system_select()))
            || (role == Some(Role::Flash) && !self.d.flash_reads_array(off, self.cx.now))
            || self
                .mem
                .stores
                .bytes(back.store)
                .get(off as usize..off as usize + 2)
                .is_none()
    }

    /// Whether a test stops the DSP at an access of this step after the MCU's lead. The stop undoes the interpreted bundle in
    /// progress, and a block's bundles are none: a block's access that came to it would undo what stands. So every access of
    /// such a step is refused a block, as is each the lead itself stops at ([`Fab::dsp_read_refused`]; a block writes no
    /// SDRAM, [`Fab::dsp_write_refused`]).
    pub(crate) fn dsp_stops_here(&self) -> bool {
        self.lead.live && self.lead_forced()
    }

    /// Whether the DSP's write of data word `word` would be anything but a plain store of its own memory: refused, a
    /// stall, an event, a write the MCU reads, ARM code over it, a word the store does not hold. Such a write is the
    /// interpreter's in a block (`crate::dsp_xlat`). It mirrors this node's [`C55xBus::write`] with nothing written.
    #[must_use]
    pub fn dsp_write_refused(&self, word: u32) -> bool {
        let b = words::byte_of(word);
        if self.dsp_stops_here() {
            return true;
        }
        let Some(d) = self.dsp.as_deref() else { return true };
        let Some(i) = d.mem_region_peek(b) else { return true };
        let Some(r) = d.views[MEM].region(i) else { return true };
        let Some(back) = r.backing else { return true };
        let off = back.offset.wrapping_add(b - r.base) as usize;
        !r.writable
            || d.role(i) != Some(Role::Iram)
            || d.arm_of(i, b).is_some()
            || self.mem.stores.bytes(back.store).get(off..off + 2).is_none()
    }

    /// Charges the core an access to `port`: the wait states its program set in the bridge
    /// ([`ngfxe_ip_lead3::rhea::Rhea::access_cycles`]).
    fn port_waits(&mut self, port: u16) {
        let cycles = self.d.lle.as_deref().map_or(0, |l| l.rhea.access_cycles(port));
        let (num, den) = self.dsp_rate;
        if let Some(d) = self.dsp.as_deref_mut() {
            // down to a whole tick: the core takes a wait as whole cycles, up
            d.wait += u64::from(cycles) * num / den;
        }
    }

    /// One word of the DSP's I/O at `port` (`value` `None` reads): through its RHEA view to the node's blocks. Every
    /// access is an event, unless quiet (`crate::quiet`); a port no row of the view holds is unmapped.
    pub(crate) fn dsp_port(&mut self, port: u16, value: Option<u16>, pc: u32) -> Option<u16> {
        let ac = AccessCtx {
            master: crate::masters::DSP,
            origin: Origin { pc, lr: 0, mode: 0 },
            attrs: AccessAttrs::CPU,
            time: Time(ticks(self.cx.now)),
        };
        let d = self.dsp.as_deref_mut()?;
        let before = d.events;
        d.events += 1;
        self.ports.1 = false;
        let touched = self.cx.fx.touched();
        let b = words::byte_of(u32::from(port));
        let region = d.io_region(b)?;
        // a port whose access may be quiet: what it can move, and its marks before it
        let quiet = if self.levers.quiet_rows == 0 {
            None
        } else {
            d.views[IO]
                .region(region)
                .and_then(|r| crate::quiet::port(r.dev?, b.wrapping_sub(r.base), value.is_some()))
                .filter(|(p, _)| self.levers.quiet_rows & p.bit() != 0)
                .map(|(_, m)| m)
        };
        // on the DSP's own node the sources that wait are the machine's to know: none is seen to, so one raised tells
        let own = self.second.is_some() && matches!(quiet, Some(Moves::Radio | Moves::Ctsi));
        let waits = own.then(|| (core::mem::take(&mut self.d.ctsi.pending), self.d.ctsi.n_lower));
        let quiet = quiet.map(|m| (m, crate::quiet::marks(m, &self.d)));
        // ... and the due it finds
        let found = match quiet {
            Some((m, _)) if own => crate::quiet::due(m, &self.d, self.levers.ctsi_edges, own),
            _ => 0,
        };
        // a write the MCU sees, for the MDI transcript while one is written
        if let (Some(v), Some(log)) = (value, d.reg_log.as_mut()) {
            log.push((self.cx.now, d.rhea.mcu_base.wrapping_add(b), v));
        }
        let mut obs = NoObserver;
        let v = {
            let mut bus = Bus {
                views: &mut d.views,
                view: IO,
                stores: &mut self.mem.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut obs,
            };
            match value {
                Some(v) => {
                    bus.write16(&ac, b, v);
                    v
                }
                None => bus.read16(&ac, b),
            }
        };
        let same = quiet.is_some_and(|(m, marks)| crate::quiet::marks(m, &self.d) == marks);
        let mut lowered = false;
        if let Some((words, n)) = waits {
            let c = &mut *self.d.ctsi;
            lowered = c.n_lower != n;
            for (w, was) in c.pending.iter_mut().zip(words) {
                *w |= was;
            }
        }
        // quiet: no event, the step's touched mark as it was
        if let Some((m, _)) = quiet
            && same
            && !lowered
            && let due = crate::quiet::due(m, &self.d, self.levers.ctsi_edges, own)
            && due >= self.quiet_until
            && self.nothing_pending()
        {
            if let Some(s) = self.second.as_deref_mut() {
                s.nearer = due < found;
            }
            self.dsp.as_deref_mut()?.events = before;
            if !touched {
                let _ = self.cx.fx.take_touched();
            }
            self.ports = (self.ports.0.wrapping_add(1), true);
            return Some(v);
        }
        if let Some((m, _)) = quiet
            && self.away
        {
            let loud = ngfxe_subsys_lead3::beside::Loud {
                moved: !same,
                due: crate::quiet::due(m, &self.d, self.levers.ctsi_edges, own),
                until: self.quiet_until,
                pending: !self.nothing_pending(),
            };
            if let Some(b) = self.beside.as_deref_mut() {
                b.loud = Some(loud);
            }
        }
        self.drain();
        Some(v)
    }
}

/// The DSP's parts for the subsystem's bus.
impl Lead3Host for Fab {
    type Side = Devs;

    #[inline(always)]
    fn parts(&mut self) -> Option<Parts<'_, Devs>> {
        if !self.running {
            return None;
        }
        Some(Parts {
            dsp: self.dsp.as_deref_mut()?,
            master: crate::masters::DSP,
            stores: &mut self.mem.stores,
            cx: &mut self.cx,
            side: &self.d,
        })
    }

    #[inline(always)]
    fn parts_ref(&self) -> Option<PartsRef<'_, Devs>> {
        if !self.running {
            return None;
        }
        Some(PartsRef {
            dsp: self.dsp.as_deref()?,
            stores: &self.mem.stores,
            cx: &self.cx,
            side: &self.d,
        })
    }

    #[inline(always)]
    fn stores(&self) -> &Stores {
        &self.mem.stores
    }

    fn flash_fetch_busy(&mut self, a: u32) {
        let Some(d) = self.dsp.as_deref_mut() else { return };
        d.n_flash_fetch_busy += 1;
        if d.n_flash_fetch_busy <= u64::from(ngfxe_subsys_lead3::fabric::ANNOUNCE) {
            self.cx.fx.print(
                Stream::Stderr,
                format_args!(
                    "[nor] DSP FETCH at program byte 0x{a:06X} while the die answers its status: the array read"
                ),
            );
        }
    }

    #[inline(always)]
    fn quiet_accesses(&self) -> u64 {
        self.ports.0
    }
}

/// The node's side of the subsystem, for the DSP's bus.
impl Lead3Side for Devs {
    /// The CTSI's system select: its bit 0 the rings' gate's (`crate::dsp`).
    #[inline(always)]
    fn system_select(&self) -> u16 {
        self.ctsi.system_select()
    }

    #[inline(always)]
    fn flash_reads_array(&self, off: u32, now: u64) -> bool {
        self.nor.first().is_some_and(|a| a.nor.reads_array(off, now))
    }

    #[inline(always)]
    fn flash_transparent(&self) -> bool {
        self.nor.first().is_some_and(|a| a.transparent())
    }

    #[inline(always)]
    fn dsp_owns(&self, _: u8) -> bool {
        true
    }

    #[inline(always)]
    fn lines_quiet(&self) -> bool {
        true
    }
}

/// The DSP's bus: the subsystem's for its memory, the node's for its I/O.
impl C55xBus for Fab {
    /// The reference's facts, the UPP's builds' (`CoreFacts::REFERENCE`): the die's Lead3 is taken for the UPP
    /// generation \[D: its program's head, reset handler and API RAM are the UPP builds'\], and a fact the program shows
    /// otherwise stops the core in words.
    ///
    /// The megacell's registers are in the first 96 words of every main data page, the SDRAM window's too: the Lead3's
    /// page model has them "mapped in each of the 128 Main Data Pages", reached by any data addressing mode (US
    /// 6,658,578 §1.5.12, §5.11.1) \[R\]. The program's interrupt handlers save MMRs `0x20`–`0x43` through AR0 before
    /// they clear MDP05 (`0x019EAC`), so in the page the interrupted code left there; its copy of a sound's blocks into
    /// the SDRAM (`0x0442EA`) runs with MDP05 `0x48` and takes interrupts. With memory in those words, an interrupt
    /// there restored DPH and MDP05 as `0x55`, and the DSP stopped at the recorder's start \[C:run\].
    ///
    /// The one fact that isn't the reference's: an interrupt input that falls and rises again between two instructions is
    /// a new request ([`LineFall`]). The codec interface ends a frame every 3,250 steps, and one that ends in the step in
    /// which the DSP acknowledges the last must still raise the next, or the DSP hears of no frame any more.
    const CORE: CoreFacts = CoreFacts {
        line_fall: LineFall::AtOnce,
        ..CoreFacts::REFERENCE
    };

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        let a = addr & PROG_MASK;
        let n = fetched(a, lead3::fetch(self, addr, buf));
        // the flash window: each halfword's bytes exchanged into the DSP's order
        let last = a.wrapping_add(n.saturating_sub(1) as u32);
        if n != 0 && (self.in_flash(a) || self.in_flash(last)) {
            let base = self.dsp.as_deref().map_or(0, |d| d.flash.0);
            let nor = self.mem.banks.first().map(|&(s, _)| s);
            for (i, byte) in buf.iter_mut().enumerate().take(n) {
                let b = a.wrapping_add(i as u32) & PROG_MASK;
                if self.in_flash(b)
                    && let Some(s) = nor
                    && let Some(&x) = self.mem.stores.bytes(s).get((b.wrapping_sub(base) ^ 1) as usize)
                {
                    *byte = x;
                }
            }
        }
        if self.second.is_some() {
            self.second_fetched(a, n as u32);
        }
        n
    }

    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        // in the DSP's own node beside the machine's, what others see is recorded ([`crate::second`]); the same below
        if self.second.is_some() {
            return self.second_read(word, at);
        }
        // after the MCU's lead, what waits for the MCU ([`crate::lead`]); the same below
        if self.lead.live {
            self.lead_dsp_read(word)?;
        }
        if self.in_mcu_order(words::byte_of(word)) {
            return lead3::read_le(self, word, at);
        }
        lead3::read(self, word, at)
    }

    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        if self.second.is_some() {
            return self.second_write(word, value, at);
        }
        if self.lead.live {
            self.lead_dsp_write(word)?;
        }
        let b = words::byte_of(word);
        if self.in_mcu_order(b) {
            lead3::write_le(self, word, value, at)?;
            // the SDRAM holds the MCU's code and the tables that map it: the write is noted as the MCU's own is
            // ([`crate::code`])
            if let Some((store, off)) = self.dsp_place(b) {
                self.mem.stores.mark_dirty(store, off, 2);
            }
            return Ok(());
        }
        let held = if self.levers.quiet_writes {
            self.api_holds(b, value)
        } else {
            None
        };
        lead3::write(self, word, value, at)?;
        if let Some((events, touched)) = held
            && let Some(d) = self.dsp.as_deref_mut()
        {
            d.events = events;
            if !touched {
                let _ = self.cx.fx.take_touched();
            }
        }
        Ok(())
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        if self.second.is_some() {
            let v = self.second_port(port, None, at.pc);
            self.port_waits(port);
            return Ok(v);
        }
        let live = self.lead.live;
        if live && let Some(v) = self.lead_port()? {
            return Ok(v);
        }
        let before = self.lead_wait();
        let v = self.dsp_port(port, None, at.pc).ok_or(BusFault::Unmapped)?;
        self.port_waits(port);
        lead3::io_read_done(self, port, v);
        if live {
            self.lead_port_done(v, before);
        }
        Ok(v)
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        if self.second.is_some() {
            self.second_port(port, Some(value), at.pc);
            self.port_waits(port);
            return Ok(());
        }
        let live = self.lead.live;
        if live && self.lead_port()?.is_some() {
            return Ok(());
        }
        let before = self.lead_wait();
        self.dsp_port(port, Some(value), at.pc).ok_or(BusFault::Unmapped)?;
        self.port_waits(port);
        lead3::io_write_done(self, port, value);
        if live {
            self.lead_port_done(value, before);
        }
        Ok(())
    }

    fn quiet(&mut self) -> Option<Quiet> {
        lead3::quiet(self)
    }

    fn skip_quiet(&mut self, reads: u64) {
        lead3::skip_quiet(self, reads);
    }

    fn pass_nops(&mut self) -> bool {
        lead3::pass_nops(self)
    }

    fn fetch_wait(&mut self, addr: u32, len: u32) -> u64 {
        lead3::fetch_wait(self, addr, len)
    }

    fn take_wait(&mut self) -> u64 {
        lead3::take_wait(self)
    }

    fn cacheable(&mut self, addr: u32) -> bool {
        lead3::cacheable(self, addr)
    }

    fn fill_wait(&mut self, addr: u32, bytes: u32) -> u64 {
        lead3::fill_wait(self, addr, bytes)
    }

    fn fetched(&mut self, addr: u32, len: u32) {
        lead3::fetched(self, addr, len);
    }

    /// After the MCU's lead any bundle may stop before an access that waits for the MCU: its start noted, for its undoing
    /// (`crate::lead`).
    fn may_stall(&mut self) -> bool {
        if self.lead.live {
            self.lead_bundle();
            return true;
        }
        lead3::may_stall(self)
    }

    /// ... and so may an interrupt's entry, which starts as a bundle does. Only a test's stop meets one: the core's stacks
    /// lie in page 0, the SDRAM's window does not.
    fn entry_may_stall(&mut self) -> bool {
        if self.lead.live {
            self.lead_bundle();
        }
        self.lead.live
    }

    /// A line of the machine's; in the DSP's own node its core goes home, for the machine's to take the step.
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

    /// Stopped before an access that waits for the MCU, the bundle's writes are put back first (`crate::lead`).
    fn undoes_writes(&self) -> bool {
        self.lead.met()
    }
}

/// The run's step crossing, by the running agent: the MCU yields after the instruction a stop was set in, the run's or
/// its clock's (`crate::idle`), or one that asked a reset of the chip; the DSP on a stop or the subsystem's reasons (code
/// owed, a step observer).
impl StepCrossing for Fab {
    #[inline(always)]
    fn yield_after_step(&mut self) -> bool {
        if !self.running {
            // to be set back, the MCU leaves; its instructions run again to their end ([`crate::lead`])
            if self.lead.busy && (self.lead.dead || self.lead.again) {
                return self.lead.dead;
            }
            return self.halted() || self.d.sysctl.mcu_stop || self.poll.recording();
        }
        self.stop.is_some() || lead3::yield_after_step(self)
    }

    /// The DSP's run ahead (`crate::dsp::DspAgent::run_to`): the steps to the one holding `local` pass where the one in
    /// progress is pure ([`lead3::step_pure`]), the node's count and clock with them. The MCU's run crosses none.
    fn cross_step(&mut self, local: u64) -> Option<u64> {
        let to = local / TPS;
        if to != self.cx.now {
            if !lead3::step_pure(self) {
                return None;
            }
            let k = to.checked_sub(self.cx.now)?;
            self.cx.now = to;
            self.cx.steps = self.cx.steps.wrapping_add(k);
        }
        Some(ticks(to.saturating_add(1)))
    }

    fn may_cross(&mut self) -> bool {
        lead3::step_pure(self)
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_core::Ctx;
    use ngfxe_subsys_lead3::instance::Lead3Instance;

    use super::*;
    use crate::dsp_views::{DspStores, LARGE_RAM_BYTES, RAM40_BYTES, facts_of, instance};

    /// The node's blocks with nothing held and nothing waiting.
    struct Still;

    impl Lead3Side for Still {
        fn system_select(&self) -> u16 {
            ngfxe_subsys_lead3::instance::RINGS_READY
        }
        fn flash_reads_array(&self, _: u32, _: u64) -> bool {
            true
        }
        fn flash_transparent(&self) -> bool {
            true
        }
        fn dsp_owns(&self, _: u8) -> bool {
            true
        }
        fn lines_quiet(&self) -> bool {
            true
        }
    }

    /// The DSP's views over stores of the 7610's sizes.
    struct Host {
        dsp: Lead3Instance,
        stores: Stores,
        cx: Ctx,
    }

    impl Lead3Host for Host {
        type Side = Still;
        fn parts(&mut self) -> Option<Parts<'_, Still>> {
            Some(Parts {
                dsp: &mut self.dsp,
                master: crate::masters::DSP,
                stores: &mut self.stores,
                cx: &mut self.cx,
                side: &Still,
            })
        }
        fn parts_ref(&self) -> Option<PartsRef<'_, Still>> {
            Some(PartsRef {
                dsp: &self.dsp,
                stores: &self.stores,
                cx: &self.cx,
                side: &Still,
            })
        }
        fn stores(&self) -> &Stores {
            &self.stores
        }
        fn flash_fetch_busy(&mut self, _: u32) {}
        fn quiet_accesses(&self) -> u64 {
            0
        }
    }

    /// A data word of the SDRAM is the MCU's halfword both ways, at the start-up sound's two places, and the MCU sees
    /// the DSP's write; beside it the DSP's own RAM keeps the DSP's order.
    #[test]
    fn a_word_of_the_sdram_is_the_mcu_s_halfword() {
        let f = facts_of(&ngfxe_parts::wd2::UPP_WD2_V3_2E.dsps[0]).expect("the DSP's facts");
        let mut stores = Stores::new();
        let mut add = |n, b: u32| stores.add_zeroed(n, b as usize);
        let s = DspStores {
            iram: add("iram", f.iram_bytes),
            ram40: add("ram40", RAM40_BYTES),
            ram: add("ram", LARGE_RAM_BYTES),
            api: add("api", 0x1000),
            sdram: (add("sdram", 0x40_0000), 0x0A00_0000),
            nor: add("nor", 0x40_0000),
        };
        let dsp = instance(&f, s, &stores).expect("the views");
        let mut h = Host {
            dsp,
            stores,
            cx: Ctx::new("a test's DSP"),
        };
        let at = Origin::default();
        let sdram = s.sdram.0;
        h.stores.bytes_mut(sdram)[0x11_2000..0x11_2002].copy_from_slice(&0x1234_u16.to_le_bytes());
        assert_eq!(lead3::read_le(&mut h, 0x48_9000, at), Ok(0x1234));
        assert!(!h.cx.fx.touched(), "a read is no one's business");
        assert_eq!(lead3::write_le(&mut h, 0x48_A5E0, 0xABCD, at), Ok(()));
        assert_eq!(h.stores.bytes(sdram)[0x11_4BC0..0x11_4BC2], 0xABCD_u16.to_le_bytes());
        assert!(h.cx.fx.touched(), "the MCU sees the write");
        assert_eq!(lead3::write(&mut h, 0x41_0000, 0xABCD, at), Ok(()));
        assert_eq!(h.stores.bytes(s.ram)[0x2_0000..0x2_0002], 0xABCD_u16.to_be_bytes());
        assert_eq!(lead3::read(&mut h, 0x41_0000, at), Ok(0xABCD));
    }

    /// The DSP runs nothing from the SDRAM: a fetch ends where its window starts.
    #[test]
    fn a_fetch_ends_at_the_sdram() {
        assert_eq!(
            [
                fetched(0x82_0100, 16),
                fetched(0x85_FFF8, 16),
                fetched(0x86_0000, 16),
                fetched(0xBF_FFFE, 4),
                fetched(0xC0_0000, 16)
            ],
            [16, 8, 0, 0, 16]
        );
    }
}
