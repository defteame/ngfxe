// SPDX-License-Identifier: MPL-2.0

//! The two DSPs' bus: the fabric serves `C55xBus` for the running DSP ([`Fab::running`]: 1 the C-DSP, 2 the A-DSP),
//! memory through the Lead3 subsystem's generic bus (`ngfxe_subsys_lead3::bus`) and I/O through the node's blocks on
//! the DSP's RHEA view (`Fab::dsp_port`), each access as its master. A DSP gets no run-ahead: the MCU never gates, so
//! there is no DSP-only batch.
//!
//! Byte order \[D\]: the generic bus reads every store as the DSP's big-endian words. The NOR and the MCU's SDRAM
//! (`crate::dsp_views::SDRAM_WINDOW`) hold the MCU's little-endian halfwords, so the node handles those windows: a data
//! word there is the MCU's halfword, and a fetch swaps each halfword's bytes (`Fab::flash_read`, `C55xBus::fetch`)
//! \[C:fw: 05.50's A-DSP RAM test reads its ranges through the flash window, and they skip the first 128 words of pages
//! 0 and 1, as the C-DSP's do, only when read so; C:run: the start-up tune, which the MCU lays byte-swapped in the
//! SDRAM, reads `MThd` to the A-DSP's MIDI server only so\].
//!
//! Accesses to the shared RAM past the firmware's reach are counted ([`PastReach`]) and each DSP's first prints a
//! line, so a wrong size \[D\] shows (known-limitations row `ngfxe-node-tiku::dsp-shared-ram`).
//!
//! The node's side of the subsystem ([`Lead3Side`] for [`Devs`]):
//!
//! - the rings' gate: the running DSP's system-select bit (0 for the C-DSP, 10 for the A-DSP), cleared at its start
//!   and set when its mailbox is ready \[C:run: 05.50's `SSCR`/`SSSR` writes; D: the UPP's `hw_conf_start_dsp` and
//!   `hw_mdi_reset`\], moved to bit 0, the only bit the subsystem knows;
//! - the NOR die, shared by three masters;
//! - every bank owned by the DSP: no register on this die hands a DSP's memory between masters \[C:run\];
//! - the lines a block left.

use ngfxe_cpu_c55x::regs::PROG_MASK;
use ngfxe_cpu_c55x::{
    BusFault, C55xBus, CircularZero, CoreFacts, MmapHigh, MmrPages, Quiet, St2High, VectorReturn, VectorSlot,
};
use ngfxe_emu_bus::{Bus, BusObserver, Region, Stores, words};
use ngfxe_emu_core::trace::tag as trace_tag;
use ngfxe_emu_core::{AccessAttrs, AccessCtx, Effects, MasterId, Origin, StepCrossing, Time, TraceRec};
use ngfxe_emu_instruments::observer::access_record;
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_subsys_lead3::bus::{self as lead3, Lead3Host, Lead3Side, Parts, PartsRef};
use ngfxe_subsys_lead3::instance::{DspAccessKind, IO, MEM, RINGS_READY};

use crate::devs::Devs;
use crate::dsp_views::{
    API_RAM, FLASH_BASE, FLASH_UNIT, RESET_PAGE, SDRAM_WINDOW, SDRAM_WINDOW_AT, SDRAM_WINDOW_BYTES, SHARED_BYTES,
    SHARED_RAM, SHARED_SEEN_WORDS,
};
use crate::fabric::{Fab, ticks};

/// The DSPs' bus masters, C-DSP first.
pub const MASTERS: [MasterId; 2] = [crate::masters::CDSP, crate::masters::ADSP];

/// Each DSP's "rings ready" bit of the CTSI's system select \[C:run; D: see the module doc\].
pub const RINGS_BIT: [u32; 2] = [0, 10];

/// Traces a DSP's port accesses as DR4T records at the register's MCU byte (RHEA window base plus `2p`).
struct DspObs {
    rhea: u32,
}

impl BusObserver for DspObs {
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
            let r = access_record(now, ac, region, self.rhea.wrapping_add(addr), value, size, false);
            fx.trace(r);
        }
    }

    fn write(&mut self, fx: &mut Effects, now: u64, ac: &AccessCtx, region: &Region, addr: u32, value: u32, size: u8) {
        if fx.tracing() {
            let r = access_record(now, ac, region, self.rhea.wrapping_add(addr), value, size, true);
            fx.trace(r);
        }
    }
}

/// The snapshot section of a DSP's [`PastReach`], under its agent (`tiku.cdsp.shared.past`).
pub const PAST_REACH_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("shared.past", PAST_REACH_VERSION);
/// Its version.
pub const PAST_REACH_VERSION: u32 = 1;

/// A DSP's data accesses to the shared RAM past the words the firmware is seen to reach.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PastReach {
    /// Reads.
    pub reads: u64,
    /// Writes.
    pub writes: u64,
}

impl Visit for PastReach {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("reads");
        v.u64(&mut self.reads);
        v.field("writes");
        v.u64(&mut self.writes);
    }
}

/// Whether data word `word` lies in the shared RAM past the firmware's reach.
#[inline(always)]
fn past_reach(word: u32) -> bool {
    word.wrapping_sub(words::word_of(SHARED_RAM) + SHARED_SEEN_WORDS) < words::word_of(SHARED_BYTES) - SHARED_SEEN_WORDS
}

/// Whether program byte `b` lies in a DSP's flash window (`crate::dsp_views`).
#[inline(always)]
fn in_flash(b: u32) -> bool {
    b.wrapping_sub(FLASH_BASE) < RESET_PAGE - FLASH_BASE
}

/// The NOR byte for program byte `b`, in the window starting at NOR byte `base`.
#[inline(always)]
fn flash_byte(base: u32, b: u32) -> u32 {
    base.wrapping_add(b.wrapping_sub(FLASH_BASE) & (FLASH_UNIT - 1))
}

/// Whether program byte `b` lies in a DSP's window onto the MCU's SDRAM (`crate::dsp_views::SDRAM_WINDOW`).
#[inline(always)]
fn in_sdram(b: u32) -> bool {
    b.wrapping_sub(SDRAM_WINDOW) < SDRAM_WINDOW_BYTES
}

/// The SDRAM byte for program byte `b` in the DSPs' SDRAM window.
#[inline(always)]
fn sdram_byte(b: u32) -> u32 {
    SDRAM_WINDOW_AT + b.wrapping_sub(SDRAM_WINDOW)
}

impl Fab {
    /// The running DSP's data read at `word` in its flash window: the NOR's 16-bit word in the MCU's byte order, with
    /// the generic bus's accounting (memory-view count, wait, step observer). Refused while the die answers anything
    /// but its array there; the DSP stops and reports.
    fn flash_read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        let k = self.dsp_index();
        let b = words::byte_of(word);
        let now = self.cx.now;
        let d = &mut self.dsps[k];
        let Some(i) = d.mem_region(b) else {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, false);
            return Err(BusFault::Unmapped);
        };
        let off = flash_byte(d.flash.1, b);
        if !self.d.nor.nor.reads_array(off, now) {
            d.events += 1;
            d.n_flash_read_busy += 1;
            d.views[MEM].note_fault(at.pc, b, false);
            if d.n_flash_read_busy <= u64::from(ngfxe_subsys_lead3::fabric::ANNOUNCE) {
                self.cx.fx.print(
                    ngfxe_emu_core::Stream::Stderr,
                    format_args!(
                        "[nor] {} READ of data word 0x{word:06X} at pc=0x{:06X} while the die answers its status: \
                         refused (the DSP stops and reports)",
                        crate::AGENTS[1 + k],
                        at.pc
                    ),
                );
            }
            return Err(BusFault::Refused);
        }
        let at_ = off as usize;
        let Some(&[lo, hi]) = self.stores.bytes(self.ids.nor).get(at_..at_ + 2) else {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, false);
            return Err(BusFault::Unmapped);
        };
        d.views[MEM].counters_mut().n_reads += 1;
        d.wait += d.wait_of(i);
        let v = u16::from_le_bytes([lo, hi]);
        d.observed(DspAccessKind::DataRead, word, v);
        Ok(v)
    }

    /// The running DSP's data read at `word` in the SDRAM window: the halfword in the MCU's byte order, accounted as
    /// in `flash_read`.
    fn sdram_read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        let k = self.dsp_index();
        let b = words::byte_of(word);
        let d = &mut self.dsps[k];
        let Some(i) = d.mem_region(b) else {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, false);
            return Err(BusFault::Unmapped);
        };
        let off = sdram_byte(b) as usize;
        let Some(&[lo, hi]) = self.stores.bytes(self.ids.sdram).get(off..off + 2) else {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, false);
            return Err(BusFault::Unmapped);
        };
        d.views[MEM].counters_mut().n_reads += 1;
        d.wait += d.wait_of(i);
        let v = u16::from_le_bytes([lo, hi]);
        d.observed(DspAccessKind::DataRead, word, v);
        Ok(v)
    }

    /// The running DSP's data write at `word` in the SDRAM window, as a halfword in the MCU's byte order. The MCU sees
    /// it, so it counts as an event, touches the machine, and is traced at the MCU's address.
    fn sdram_write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        let k = self.dsp_index();
        let b = words::byte_of(word);
        let d = &mut self.dsps[k];
        let Some(i) = d.mem_region(b) else {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, true);
            return Err(BusFault::Unmapped);
        };
        let off = sdram_byte(b) as usize;
        let Some(dst) = self.stores.bytes_mut(self.ids.sdram).get_mut(off..off + 2) else {
            d.events += 1;
            d.views[MEM].note_fault(at.pc, b, true);
            return Err(BusFault::Unmapped);
        };
        dst.copy_from_slice(&value.to_le_bytes());
        d.views[MEM].counters_mut().n_writes += 1;
        d.wait += d.wait_of(i);
        d.events += 1;
        self.cx.fx.touch();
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
                tag: trace_tag::MEM,
                flags: 0,
                aux: 0,
                lr: 0,
                master: MASTERS[k],
            });
        }
        d.observed(DspAccessKind::DataWrite, word, value);
        Ok(())
    }

    /// Counts the running DSP's data access at `word` in the shared RAM past the firmware's reach; the DSP's first
    /// prints a line.
    #[cold]
    fn past_reach(&mut self, word: u32, write: bool, pc: u32) {
        let k = self.dsp_index();
        let p = &mut self.shared_past[k];
        if p.reads == 0 && p.writes == 0 {
            self.cx.fx.print(
                ngfxe_emu_core::Stream::Stderr,
                format_args!(
                    "SHARED   {} {} of data word 0x{word:06X} at pc=0x{pc:06X}: past the words of the RAM the DSPs \
                     share that the image is seen to reach (its size a reading; known limitation \
                     `ngfxe-node-tiku::dsp-shared-ram`)",
                    crate::AGENTS[1 + k],
                    if write { "write" } else { "read" }
                ),
            );
        }
        if write {
            p.writes = p.writes.wrapping_add(1);
        } else {
            p.reads = p.reads.wrapping_add(1);
        }
    }

    /// The running DSP's index (0 the C-DSP): meaningful only while one runs.
    #[inline(always)]
    pub(crate) fn dsp_index(&self) -> usize {
        usize::from(self.running.saturating_sub(1)) & 1
    }

    /// The running DSP's fetch from its API RAM at program byte `a`: as many of `buf`'s bytes as the RAM holds from
    /// there, in the DSP's order; 0 outside it. The generic fetch excludes the API RAM (the UPP's DSPs never run
    /// there), but TIKU's A-DSP runs code in it, one of the megacell's RAMs \[D\] \[C:run: 05.50's A-DSP loader
    /// (`0x020315`) copies 1,048 words of code to API words `0x16000`–`0x167FF` at step 17.1 M, and `0x02379B` calls
    /// `0x2CACF` there at step 150.59 M on the bring-up lay\].
    pub(crate) fn api_fetch(&self, a: u32, buf: &mut [u8]) -> usize {
        let Some(off) = a.checked_sub(API_RAM).filter(|o| *o < crate::map::API_BYTES) else {
            return 0;
        };
        let store = if self.dsp_index() == 0 {
            self.ids.api_c
        } else {
            self.ids.api_a
        };
        let src = self.stores.bytes(store);
        let take = ((crate::map::API_BYTES - off) as usize).min(buf.len());
        let Some(s) = src.get(off as usize..off as usize + take) else {
            return 0;
        };
        buf[..take].copy_from_slice(s);
        take
    }

    /// One word of the running DSP's I/O at `port` (`value` `None` reads): through its RHEA view to the node's blocks,
    /// or to its RHEA latch where no block is. Every access is an event.
    fn dsp_port(&mut self, port: u16, value: Option<u16>, pc: u32) -> Option<u16> {
        let k = self.dsp_index();
        let ac = AccessCtx {
            master: MASTERS[k],
            origin: Origin { pc, lr: 0, mode: 0 },
            attrs: AccessAttrs::CPU,
            time: Time(ticks(self.cx.now)),
        };
        let d = &mut self.dsps[k];
        d.events += 1;
        let b = words::byte_of(u32::from(port));
        if d.io_region(b).is_none() {
            // a port no block declares: the DSP's RHEA latch (`crate::rhea_latch`)
            let who = crate::AGENTS[1 + k];
            return Some(self.rhea_latch[k].access(&mut self.cx.fx, who, port, value, pc));
        }
        let mut obs = DspObs { rhea: d.rhea.mcu_base };
        let v = {
            let mut bus = Bus {
                views: &mut d.views,
                view: IO,
                stores: &mut self.stores,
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
        // as after an MCU access: flush the lines, stop on a refused block
        self.lines_stale = true;
        self.levers.dsp_stale = true;
        self.flush_lines();
        if let Some(r) = self.d.refused.take() {
            self.stop = Some(alloc::format!(
                "{} at the {}'s pc 0x{:06X}, {} +0x{:03X}: {}; no firmware driver reaches it",
                r.name,
                crate::AGENTS[1 + k],
                r.pc,
                if r.write { "a write of" } else { "a read of" },
                r.off,
                r.what
            ));
        }
        Some(v)
    }
}

/// The running DSP's parts for the subsystem's bus.
impl Lead3Host for Fab {
    type Side = Devs;

    #[inline(always)]
    fn parts(&mut self) -> Option<Parts<'_, Devs>> {
        if self.running == 0 {
            return None;
        }
        let k = self.dsp_index();
        Some(Parts {
            dsp: &mut self.dsps[k],
            master: MASTERS[k],
            stores: &mut self.stores,
            cx: &mut self.cx,
            side: &self.d,
        })
    }

    #[inline(always)]
    fn parts_ref(&self) -> Option<PartsRef<'_, Devs>> {
        if self.running == 0 {
            return None;
        }
        Some(PartsRef {
            dsp: &self.dsps[self.dsp_index()],
            stores: &self.stores,
            cx: &self.cx,
            side: &self.d,
        })
    }

    #[inline(always)]
    fn stores(&self) -> &Stores {
        &self.stores
    }

    fn flash_fetch_busy(&mut self, a: u32) {
        let k = self.dsp_index();
        let d = &mut self.dsps[k];
        d.n_flash_fetch_busy += 1;
        if d.n_flash_fetch_busy <= u64::from(ngfxe_subsys_lead3::fabric::ANNOUNCE) {
            self.cx.fx.print(
                ngfxe_emu_core::Stream::Stderr,
                format_args!(
                    "[nor] {} FETCH at program byte 0x{a:06X} while the die answers its status: the array read",
                    crate::AGENTS[1 + k]
                ),
            );
        }
    }

    #[inline(always)]
    fn quiet_accesses(&self) -> u64 {
        0
    }
}

/// The node's side of the subsystem, for the running DSP's bus.
impl Lead3Side for Devs {
    #[inline(always)]
    fn system_select(&self) -> u16 {
        let k = usize::from(self.running.saturating_sub(1)) & 1;
        if (self.ctsi.ctsi.system_select() >> RINGS_BIT[k]) & 1 != 0 {
            RINGS_READY
        } else {
            0
        }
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
    fn dsp_owns(&self, _: u8) -> bool {
        true
    }

    #[inline(always)]
    fn lines_quiet(&self) -> bool {
        self.lines.is_empty()
    }
}

/// The running DSP's bus: the subsystem's for its memory, the node's for its I/O.
impl C55xBus for Fab {
    /// TIKU's Lead3 facts (the core's `facts`) \[C:fw, C:run: 05.50 on this node\]:
    ///
    /// - the fast return for vector `10`: the C-DSP returns from its RAM test through RETA after zeroing its stacks,
    ///   and the A-DSP's task switch saves and loads RETA;
    /// - each vector's bytes 4–7 run after the context save: both operating systems put the interrupt's index there
    ///   and read it first in their common handler;
    /// - `mmap()` reaches word `0x7F` of page 0, the A-DSP's index word;
    /// - `ST2_55`'s bits 12–14 read 0: the C-DSP reads that word whole as its table index;
    /// - MMRs sit only in the main data pages below `0x60`: the pages from `0x60` (the SDRAM and flash windows,
    ///   `crate::dsp_views`) hold memory in their first 96 words, as the A-DSP's decoder searches the start-up sound's
    ///   stream from data word `0x630035` through words `0x00`–`0x5F` of page `0x63` \[C:run: 05.50 at step 177 M
    ///   with a SIM in the holder\] \[D: the bound is the external memory's first page on this map; the internal RAMs
    ///   keep their MMRs, as the A-DSP's RAM test skips words `0x00`–`0x7F` of pages 0 and 1\].
    const CORE: CoreFacts = CoreFacts {
        vector_return: VectorReturn::Fast,
        vector_slot: VectorSlot::Executed,
        mmap_high: MmapHigh::ReachesPage0,
        st2_high: St2High::Zero,
        mmr_pages: MmrPages::Below(0x60),
        circular_zero: CircularZero::Linear,
    };

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        let mut n = lead3::fetch(self, addr, buf);
        // the API RAM, where the A-DSP runs loaded code (`api_fetch`)
        while n < buf.len() {
            let got = self.api_fetch(addr.wrapping_add(n as u32) & PROG_MASK, &mut buf[n..]);
            if got == 0 {
                break;
            }
            n += got;
            if n < buf.len() {
                n += lead3::fetch(self, addr.wrapping_add(n as u32), &mut buf[n..]);
            }
        }
        // flash and SDRAM windows: swap each halfword's bytes into the DSP's order
        let a = addr & PROG_MASK;
        let last = a.wrapping_add(n.saturating_sub(1) as u32);
        if n != 0 && (in_flash(a) || in_flash(last) || in_sdram(a) || in_sdram(last)) {
            let base = self.dsps[self.dsp_index()].flash.1;
            for (i, byte) in buf.iter_mut().enumerate().take(n) {
                let b = a.wrapping_add(i as u32) & PROG_MASK;
                let at = if in_flash(b) {
                    Some((self.ids.nor, flash_byte(base, b)))
                } else if in_sdram(b) {
                    Some((self.ids.sdram, sdram_byte(b)))
                } else {
                    None
                };
                if let Some((s, off)) = at
                    && let Some(&x) = self.stores.bytes(s).get((off ^ 1) as usize)
                {
                    *byte = x;
                }
            }
        }
        n
    }

    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        let b = words::byte_of(word);
        if in_flash(b) {
            return self.flash_read(word, at);
        }
        if in_sdram(b) {
            return self.sdram_read(word, at);
        }
        if past_reach(word) {
            self.past_reach(word, false, at.pc);
        }
        lead3::read(self, word, at)
    }

    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        if in_sdram(words::byte_of(word)) {
            return self.sdram_write(word, value, at);
        }
        if past_reach(word) {
            self.past_reach(word, true, at.pc);
        }
        lead3::write(self, word, value, at)
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        let v = self.dsp_port(port, None, at.pc).ok_or(BusFault::Unmapped)?;
        lead3::io_read_done(self, port, v);
        Ok(v)
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.dsp_port(port, Some(value), at.pc).ok_or(BusFault::Unmapped)?;
        lead3::io_write_done(self, port, value);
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

    fn may_stall(&mut self) -> bool {
        lead3::may_stall(self)
    }
}

/// The run's step crossing, by the running agent.
impl StepCrossing for Fab {
    /// The MCU yields on stale lines, a stop or per-instruction instruments; a DSP on a stop or the subsystem's reasons
    /// (code owed, a step observer, lines a device access left).
    #[inline(always)]
    fn yield_after_step(&mut self) -> bool {
        if self.running == 0 {
            return self.lines_stale || self.stop.is_some() || self.run.per_insn;
        }
        self.stop.is_some() || lead3::yield_after_step(self)
    }
}
