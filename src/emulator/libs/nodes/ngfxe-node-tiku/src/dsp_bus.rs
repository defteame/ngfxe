// SPDX-License-Identifier: MPL-2.0

//! The two DSPs' bus: the fabric serves `C55xBus` for the running DSP ([`Fab::running`]: 1 the C-DSP, 2 the A-DSP),
//! memory through the Lead3 subsystem's generic bus (`ngfxe_subsys_lead3::bus`) and I/O through the node's blocks on
//! the DSP's RHEA view (`Fab::dsp_port`), each access as its master. A DSP running alone beside a waiting MCU
//! crosses the steps' ends (`crate::dsp_batch`), its code translated there (`crate::dsp_xlat`).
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
//! Peer writes: a DSP's write into the memory both DSPs reach, the RAM they share and the SDRAM window, is owed to the
//! other DSP's decoded code (`Fab::peer_wrote`), as an MCU store into an API RAM is (`Fab::api_written`): a core drops
//! its own decoded code over its own writes, and another master's arrive through its `invalidate_code`, handed over
//! before its next run (`Fab::hand_code`). Both DSPs see that memory at the same program bytes.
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
    BusError, BusFault, C55xBus, CoprOp, CoprResult, CoreFacts, LaterForm, LineFall, MmapHigh, MmrPages, Quiet,
    St2High, VectorReturn, VectorSlot,
};
use ngfxe_emu_bus::{Bus, BusObserver, Region, Stores, words};
use ngfxe_emu_core::trace::tag as trace_tag;
use ngfxe_emu_core::{AccessAttrs, AccessCtx, Effects, MasterId, Origin, StepCrossing, Time, TraceRec};
use ngfxe_emu_instruments::observer::access_record;
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_subsys_lead3::bus::{self as lead3, Lead3Host, Lead3Side, Parts, PartsRef};
use ngfxe_subsys_lead3::instance::{DspAccessKind, IO, MEM, RINGS_READY, Role};

use crate::devs::Devs;
use crate::dsp_views::{
    API_RAM, FLASH_BASE, FLASH_UNIT, RESET_PAGE, SDRAM_WINDOW, SDRAM_WINDOW_AT, SDRAM_WINDOW_BYTES, SHARED_BYTES,
    SHARED_RAM, SHARED_SEEN_WORDS,
};
use crate::dsps_apart::Meet;
use crate::fabric::{Fab, TPS, ticks};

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
pub(crate) fn past_reach(word: u32) -> bool {
    word.wrapping_sub(words::word_of(SHARED_RAM) + SHARED_SEEN_WORDS) < words::word_of(SHARED_BYTES) - SHARED_SEEN_WORDS
}

/// Whether program byte `b` lies in a DSP's flash window (`crate::dsp_views`).
#[inline(always)]
pub(crate) fn in_flash(b: u32) -> bool {
    b.wrapping_sub(FLASH_BASE) < RESET_PAGE - FLASH_BASE
}

/// The NOR byte for program byte `b`, in the window starting at NOR byte `base`.
#[inline(always)]
pub(crate) fn flash_byte(base: u32, b: u32) -> u32 {
    base.wrapping_add(b.wrapping_sub(FLASH_BASE) & (FLASH_UNIT - 1))
}

/// Whether program byte `b` lies in a DSP's window onto the MCU's SDRAM (`crate::dsp_views::SDRAM_WINDOW`).
#[inline(always)]
pub(crate) fn in_sdram(b: u32) -> bool {
    b.wrapping_sub(SDRAM_WINDOW) < SDRAM_WINDOW_BYTES
}

/// The SDRAM byte for program byte `b` in the DSPs' SDRAM window.
#[inline(always)]
pub(crate) fn sdram_byte(b: u32) -> u32 {
    SDRAM_WINDOW_AT + b.wrapping_sub(SDRAM_WINDOW)
}

/// Whether data word `word` lies in the RAM the two DSPs share.
#[inline(always)]
pub(crate) fn in_shared(word: u32) -> bool {
    word.wrapping_sub(words::word_of(SHARED_RAM)) < words::word_of(SHARED_BYTES)
}

/// Whether program bytes `r` meet a page of a core's decoded code, `pages` (`ngfxe_cpu_c55x::Lead3::code_pages`: a
/// bit a 256-byte page).
fn code_met(pages: &[u64], r: ngfxe_emu_core::AddrRange) -> bool {
    let (lo, hi) = (r.start >> 8, r.end.saturating_sub(1) >> 8);
    r.end > r.start
        && (lo..=hi).any(|p| {
            usize::try_from(p / 64)
                .ok()
                .and_then(|i| pages.get(i))
                .is_some_and(|w| w & (1 << (p % 64)) != 0)
        })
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
    /// in `flash_read`. In the MCU's lead's DSP part with its window writes kept, a kept write of a later step in the
    /// page is taken back first (`crate::mcu_lead`'s `Fab::lead_window_meet`).
    fn sdram_read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        let k = self.dsp_index();
        let b = words::byte_of(word);
        if self.dsp_writes_kept && self.lead_window_on && !self.lead_window.empty() {
            self.lead_window_meet(sdram_byte(b), 2, false);
        }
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
    /// it, so it counts as an event, which ends a run across steps in its step, and is traced at the MCU's address. It
    /// touches the step with the row `sdram` of [`crate::levers::QUIET_WRITES`] off; on, the step's end has nothing to do
    /// for it (`crate::quiet_writes`).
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
        // kept in the MCU's lead's DSP part, for a set-back that runs the MCU again (`crate::mcu_lead`)
        if self.dsp_writes_kept {
            self.dsp_writes
                .push((off as u32, [dst[0], dst[1]], value.to_le_bytes()));
        }
        dst.copy_from_slice(&value.to_le_bytes());
        // the MCU may hold code translated from here (`crate::code`), the other DSP code it decoded (below)
        self.stores.mark_dirty(self.ids.sdram, off as u32, 2);
        d.views[MEM].counters_mut().n_writes += 1;
        d.wait += d.wait_of(i);
        let before = d.events;
        d.events += 1;
        if self.levers.quiet_writes & crate::quiet_writes::Row::Sdram.bit() != 0 {
            // no line, due or input moved: the run's end classes it a shared write all the same (`crate::run_ends`)
            self.ends.quiet_writes[k & 1][crate::quiet_writes::Row::Sdram as usize] += 1;
            self.ends.first.get_or_insert((crate::run_ends::End::Shared, before));
        } else {
            self.cx.fx.touch();
        }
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
        self.peer_wrote(k, word);
        Ok(())
    }

    /// Counts the running DSP's data access at `word` in the shared RAM past the firmware's reach; the DSP's first
    /// prints a line.
    #[cold]
    fn past_reach(&mut self, word: u32, write: bool, pc: u32) {
        let k = self.dsp_index();
        // counted one by one, so no waiting loop that makes one is passed over
        self.dsps[k].events += 1;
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

    /// Whether the running DSP's read of data word `word` would be refused, stall, or be counted and printed about: such a
    /// read is the interpreter's in a block (`crate::dsp_xlat`) and ends a private run (`crate::dsps_apart`). It mirrors
    /// this node's [`C55xBus::read`] with nothing counted; `tests/dsp_bus_copy.rs` holds the two equal on every data word
    /// class, in each state that changes the answer.
    #[must_use]
    pub fn dsp_read_refused(&self, word: u32) -> bool {
        let b = words::byte_of(word);
        let k = self.dsp_index();
        let d = &self.dsps[k];
        let Some(i) = d.mem_region_peek(b) else { return true };
        let holds = |store, off: u32| self.stores.bytes(store).get(off as usize..off as usize + 2).is_some();
        if in_flash(b) {
            let off = flash_byte(d.flash.1, b);
            return !self.d.nor.nor.reads_array(off, self.cx.now) || !holds(self.ids.nor, off);
        }
        if in_sdram(b) {
            return !holds(self.ids.sdram, sdram_byte(b));
        }
        let Some((base, back)) = d.views[MEM].region(i).and_then(|r| r.backing.map(|k| (r.base, k))) else {
            return true;
        };
        let role = d.role(i);
        past_reach(word)
            || role == Some(Role::Flash)
            || (role == Some(Role::Api) && d.rings_stall(Lead3Side::system_select(&*self.d)))
            || !holds(back.store, back.offset.wrapping_add(b - base))
    }

    /// Whether the running DSP's write of data word `word` would be anything but a plain store: refused, a stall, an
    /// event, a write another master or the other DSP reads (a shared role, the shared RAM, a bank the MCU holds), ARM
    /// code over it, SDRAM, past the firmware's reach, a private run, a word the store does not hold. Such a write is the
    /// interpreter's in a block (`crate::dsp_xlat`'s ports): only the DSP's own internal memory (`Role::Iram`) passes.
    /// It mirrors this node's [`C55xBus::write`] with nothing written; `tests/dsp_bus_copy.rs` holds them together.
    #[must_use]
    pub fn dsp_write_refused(&self, word: u32) -> bool {
        let b = words::byte_of(word);
        if self.apart.on || self.apart.second || in_sdram(b) || past_reach(word) || in_shared(word) || in_flash(b) {
            return true;
        }
        let k = self.dsp_index();
        let d = &self.dsps[k];
        let Some(i) = d.mem_region_peek(b) else { return true };
        let Some(r) = d.views[MEM].region(i) else { return true };
        let Some(back) = r.backing else { return true };
        let off = back.offset.wrapping_add(b - r.base) as usize;
        !r.writable
            || d.role(i) != Some(Role::Iram)
            || d.arm_of(i, b).is_some()
            || self.stores.bytes(back.store).get(off..off + 2).is_none()
    }

    /// After DSP `k`'s write of data word `word` into the memory both DSPs reach: the other DSP's decoded code over it
    /// owed (unless [`crate::levers::DSP_CODE_OWN`] leaves it out, for the tests), and counted.
    #[inline]
    pub(crate) fn peer_wrote(&mut self, k: usize, word: u32) {
        self.ends.peer[k & 1] += 1;
        if !self.levers.code_own {
            let b = words::byte_of(word);
            self.peer_code[(k ^ 1) & 1].push(b, b + 2);
        }
    }

    /// The program byte at which both DSPs see byte `off` of store `store`, where it is memory both reach (the SDRAM
    /// window, the shared RAM).
    pub(crate) fn peer_byte(&self, store: ngfxe_emu_core::StoreId, off: u32) -> Option<u32> {
        if store == self.ids.sdram {
            off.checked_sub(SDRAM_WINDOW_AT)
                .filter(|o| *o < SDRAM_WINDOW_BYTES)
                .map(|o| SDRAM_WINDOW + o)
        } else if store == self.ids.dsp_shared {
            (off < SHARED_BYTES).then(|| SHARED_RAM + off)
        } else {
            None
        }
    }

    /// Hands DSP `k` the decoded code it owes before it runs on (its core's `invalidate_code`): other masters' writes
    /// (the MCU's API RAM stores) and the other DSP's into the memory both reach, those that met a page of its decoded
    /// code counted.
    #[inline]
    pub(crate) fn hand_code(&mut self, k: usize, agent: &mut ngfxe_subsys_lead3::agent::Agent<Fab>) {
        if self.dsps[k].code_owed() {
            self.dsps[k]
                .dsp_code
                .take(ngfxe_subsys_lead3::instance::PROGRAM_SPACE, |r| {
                    agent.invalidate_code(r)
                });
        }
        if self.peer_code[k].owed() {
            let met = &mut self.ends.peer_met[k & 1];
            self.peer_code[k].take(ngfxe_subsys_lead3::instance::PROGRAM_SPACE, |r| {
                *met += u64::from(code_met(agent.core().code_pages(), r));
                agent.invalidate_code(r);
            });
        }
    }

    /// One word of the running DSP's I/O at `port` (`value` `None` reads): through its RHEA view to the node's blocks,
    /// or to its RHEA latch where no block is. Every access is an event, unless quiet (`crate::quiet`).
    pub(crate) fn dsp_port(&mut self, port: u16, value: Option<u16>, pc: u32) -> Option<u16> {
        let k = self.dsp_index();
        let ac = AccessCtx {
            master: MASTERS[k],
            origin: Origin { pc, lr: 0, mode: 0 },
            attrs: AccessAttrs::CPU,
            time: Time(ticks(self.cx.now)),
        };
        let d = &mut self.dsps[k];
        let before = d.events;
        d.events += 1;
        let class = crate::run_ends::class(port, value.is_some());
        let touched = self.cx.fx.touched();
        let b = words::byte_of(u32::from(port));
        let Some(ri) = d.io_region(b) else {
            // a port no block declares: the DSP's RHEA latch (`crate::rhea_latch`), an event no other master sees
            self.ends.port(k, class, true, before);
            if self.apart.second {
                self.apart.latch += 1;
            }
            let who = crate::AGENTS[1 + k];
            let v = self.rhea_latch[k].access(&mut self.cx.fx, who, port, value, pc);
            if !touched && self.cx.fx.touched() {
                self.ends.touch(crate::run_ends::BY_PORT);
            }
            return Some(v);
        };
        // a port whose access may be quiet (`crate::quiet`): what it can move, and its marks before it
        let quiet = if self.levers.quiet_rows != 0 {
            d.views[IO]
                .region(ri)
                .and_then(|r| crate::quiet::port(r.dev?, b.wrapping_sub(r.base), value.is_some()))
                .filter(|(p, _)| self.levers.quiet_rows & p.bit() != 0)
                .map(|(_, m)| (m, crate::quiet::marks(m, &self.d)))
        } else {
            None
        };
        let d = &mut self.dsps[k];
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
        // quiet: no event, nothing marked stale, the step's touched mark as it was
        if let Some((m, marks)) = quiet
            && crate::quiet::marks(m, &self.d) == marks
            && crate::quiet::due(m, &self.d, self.levers.ctsi_edges) >= self.window()
            && self.nothing_pending()
        {
            self.dsps[k].events = before;
            if !touched {
                let _ = self.cx.fx.take_touched();
            }
            self.quiet_accesses = self.quiet_accesses.wrapping_add(1);
            self.ends.port(k, class, false, before);
            return Some(v);
        }
        // the A-DSP's transfer block: a channel its store started moves now (`crate::xfer`), the second node's once the
        // store is on its record; no quiet port starts one
        if k == 1 && value.is_some() && self.second.is_none() {
            if self.a_out {
                self.xfer_moved();
            } else {
                self.xfer_started(pc);
            }
        }
        self.ends.port(k, class, true, before);
        if !touched && self.cx.fx.touched() {
            self.ends.touch(crate::run_ends::BY_PORT);
        }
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

/// The A-DSP's memory in its second node ([`crate::second`]): as here, with what others see recorded.
impl Fab {
    #[inline(never)]
    fn second_node_read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        let b = words::byte_of(word);
        let r = if in_flash(b) {
            self.flash_read(word, at)
        } else if in_sdram(b) {
            self.sdram_read(word, at)
        } else if past_reach(word) {
            Err(BusFault::Refused)
        } else {
            lead3::read(self, word, at)
        };
        match r {
            Ok(v) if self.second_reads(word) => Ok(self.second_access(crate::second::Kind::Read, word, v, at.pc)),
            Ok(v) => Ok(v),
            Err(e) => {
                self.second_home(crate::second::Why::Access, word);
                Err(e)
            }
        }
    }

    #[inline(never)]
    fn second_node_write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        let out = self.second_write(word);
        let r = if in_sdram(words::byte_of(word)) {
            self.sdram_write(word, value, at)
        } else if past_reach(word) {
            Err(BusFault::Refused)
        } else {
            lead3::write(self, word, value, at)
        };
        if r.is_err() {
            self.second_home(crate::second::Why::Access, word);
        } else if out {
            let _ = self.second_access(crate::second::Kind::Write, word, value, at.pc);
        }
        r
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
        self.quiet_accesses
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
    /// The DSPs' own blocks, where both have one: a fetch there meets no busy flash and no bank the MCU holds, so
    /// `fetched` has nothing to report.
    const PLAIN_FETCH: Option<(u32, u32, u32)> = {
        use crate::dsp_views::{BLOCK_BASE, BLOCK_BYTES, TIMING};
        let [a, b] = BLOCK_BYTES;
        Some((BLOCK_BASE, BLOCK_BASE + if a < b { a } else { b }, TIMING.shared))
    };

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
    ///   keep their MMRs, as the A-DSP's RAM test skips words `0x00`–`0x7F` of pages 0 and 1\];
    /// - an interrupt input that falls and rises again between two instructions is a new request: a codec frame ends
    ///   every 3,250 steps, and one that ends in the step of the A-DSP's acknowledge of the last
    ///   (`0x024871`, CTSIIIDR5 bit 5) must still raise the next. Without it the A-DSP's audio stops for good
    ///   \[C:run: 05.50, a key pressed at step 2,250 M\].
    const CORE: CoreFacts = CoreFacts {
        vector_return: VectorReturn::Fast,
        vector_slot: VectorSlot::Executed,
        mmap_high: MmapHigh::ReachesPage0,
        st2_high: St2High::Zero,
        mmr_pages: MmrPages::Below(0x60),
        line_fall: LineFall::AtOnce,
    };

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        // the MCU's lead's DSP part with its window writes kept: a kept write of a later step in a page the fetch
        // reads in the SDRAM window is taken back first (`crate::mcu_lead`'s `Fab::lead_window_meet`)
        if self.dsp_writes_kept && self.lead_window_on && !self.lead_window.empty() && !buf.is_empty() {
            let a = addr & PROG_MASK;
            let last = a.wrapping_add(buf.len() as u32 - 1) & PROG_MASK;
            if in_sdram(a) || in_sdram(last) {
                let lo = if in_sdram(a) { a } else { SDRAM_WINDOW };
                let hi = if in_sdram(last) {
                    last
                } else {
                    SDRAM_WINDOW + SDRAM_WINDOW_BYTES - 1
                };
                if hi >= lo {
                    self.lead_window_meet(sdram_byte(lo), hi - lo + 1, true);
                }
            }
        }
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
        if self.second.is_some() {
            self.second_fetched(addr & PROG_MASK, n as u32);
        }
        n
    }

    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        if self.second.is_some() {
            return self.second_node_read(word, at);
        }
        // a private run (`crate::dsps_apart`) stops before a read the bus would count, refuse or stall
        if self.apart.on && self.dsp_read_refused(word) {
            return Err(self.apart_meet(Meet::Read));
        }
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
        if self.second.is_some() {
            return self.second_node_write(word, value, at);
        }
        // a first run apart journals a plain write and stops before any other; a second run logs the writes the first
        // could read (`crate::dsps_apart`)
        if self.apart.on {
            self.apart_write(word)?;
        } else if self.apart.second {
            self.apart_seen(word);
            self.apart.copies.a_committed = true;
        }
        if in_sdram(words::byte_of(word)) {
            return self.sdram_write(word, value, at);
        }
        if past_reach(word) {
            self.past_reach(word, true, at.pc);
        }
        let k = self.dsp_index();
        let (before, touched) = (self.dsps[k].events, self.cx.fx.touched());
        lead3::write(self, word, value, at)?;
        // a write another master sees touched the step alone: put back where its row is quiet (`crate::quiet_writes`)
        if !touched && self.dsps[k].events != before && self.cx.fx.touched() {
            self.quiet_write(k, word, before);
        }
        if in_shared(word) {
            self.peer_wrote(k, word);
        }
        Ok(())
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        // a first run apart passes its own latch's cells and stops before every other port
        if self.apart.on {
            let v = self.apart_port(port, None, at.pc)?;
            lead3::io_read_done(self, port, v);
            return Ok(v);
        }
        // beside a window, the A-DSP waits for what the C-DSP's private run changed, or falls back
        // (`crate::dsps_apart::devices`)
        let fell_back = self.apart.second && self.apart_reach(port)?;
        let v = self.dsp_port(port, None, at.pc).ok_or(BusFault::Unmapped)?;
        self.apart_made(fell_back);
        let v = if self.second.is_some() {
            self.second_access(crate::second::Kind::PortRead, u32::from(port), v, at.pc)
        } else {
            v
        };
        lead3::io_read_done(self, port, v);
        Ok(v)
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        if self.apart.on {
            self.apart_port(port, Some(value), at.pc)?;
            lead3::io_write_done(self, port, value);
            return Ok(());
        }
        let fell_back = self.apart.second && self.apart_reach(port)?;
        // an acknowledgement beside a window, kept for the C-DSP's run again (`crate::dsps_apart::devices`)
        let ack = if self.apart.second {
            self.apart_ack_before(port)
        } else {
            None
        };
        self.dsp_port(port, Some(value), at.pc).ok_or(BusFault::Unmapped)?;
        if let Some(a) = ack {
            self.apart_ack_after(a);
        }
        self.apart_made(fell_back);
        if self.second.is_some() {
            let _ = self.second_access(crate::second::Kind::PortWrite, u32::from(port), value, at.pc);
            self.xfer_started(at.pc);
        }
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

    fn pass_moves(&mut self) -> bool {
        self.levers.dsp_moves
    }

    /// The timing engine's counter alone, read by the C-DSP (`crate::dsps_apart::devices::waits`).
    fn port_steady(&mut self, port: u16) -> Option<(u16, u64)> {
        self.counter_steady(port)
    }

    fn pass_port_reads_at(&mut self, port: u16, pc: u32, n: u64, at: &dyn Fn(u64) -> u64) {
        self.counter_reads(port, pc, n, at);
    }

    fn fetch_wait(&mut self, addr: u32, len: u32) -> u64 {
        lead3::fetch_wait(self, addr, len)
    }

    /// The granules a first run in its blocks saved since its translator last asked (`crate::dsps_apart`).
    fn take_saved(&mut self, saved: &mut dyn FnMut(u32)) {
        self.apart_take_saved(saved);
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

    /// In a private run every bundle may stall: its start noted for the stall's undoing; beside one, the A-DSP's while
    /// what the private run changed stands (`crate::dsps_apart::devices`).
    fn may_stall(&mut self) -> bool {
        if self.apart.on {
            self.apart_bundle();
            return true;
        }
        if self.apart.second {
            self.apart.copies.a_committed = false;
            if self.apart.copies.changed() != 0 {
                return true;
            }
        }
        lead3::may_stall(self)
    }

    /// The A-DSP's hardware extensions for image and video (`ngfxe_ip_tiku::hwe`), which its video encoder and player
    /// drive \[C:fw: 05.50's A-DSP code, the DCT/IDCT, motion estimation and pixel interpolation routines at
    /// 0x817DC5-0x81A568 and 0x823175\]; the C-DSP has none \[S: its code has no `copr()`\], so it stops at one.
    fn copr(&mut self, op: &CoprOp) -> Option<CoprResult> {
        if self.running != 2 {
            return None;
        }
        if self.apart.second {
            self.apart.copies.a_committed = true;
        }
        use ngfxe_cpu_c55x::copr::Shape;
        use ngfxe_ip_tiku::hwe::Flow;
        let flow = match op.shape {
            None => {
                self.d.hwe.nop();
                return Some(CoprResult::default());
            }
            Some(Shape::Xy) => Flow::Xy,
            Some(Shape::Dual) => Flow::Dual,
            Some(Shape::Acc) => Flow::Acc,
            Some(Shape::Long) => Flow::Long,
        };
        let out = self.d.hwe.run(&ngfxe_ip_tiku::hwe::Op {
            code: op.code,
            flow,
            acx: op.acx,
            acy: op.acy,
            mem: op.mem,
        });
        Some(CoprResult {
            acx: out.acx,
            acy: out.acy,
        })
    }

    /// A private run's stall puts back the bundle's writes first, and what its passed accesses to the devices changed
    /// (`crate::dsps_apart`).
    fn undoes_writes(&self) -> bool {
        self.apart.on
    }

    /// A line of the machine's: a first run apart ends before the packet, which the batch's step runs, and the A-DSP's
    /// second node sends its core home, for the machine's to take the step.
    fn bus_error(&mut self, e: &BusError) -> Result<(), BusFault> {
        if self.apart.on {
            return Err(self.apart_meet(Meet::Read));
        }
        if self.second.is_some() {
            self.second_home(crate::second::Why::Access, e.pc);
            return Ok(());
        }
        let k = self.dsp_index();
        self.dsps[k].bus_error(&mut self.cx.fx, crate::AGENTS[1 + k], e);
        Ok(())
    }

    /// A line of the machine's too, by the same way home; told nothing, the core stops there. In a vector's slot no run
    /// can end before the instruction, so a first run apart says it itself.
    fn reads_on(&mut self, f: &LaterForm) -> Result<bool, BusFault> {
        if self.apart.on && !f.at_entry {
            return Err(self.apart_meet(Meet::Read));
        }
        if self.second.is_some() {
            self.second_home(crate::second::Why::Access, f.pc);
            return Ok(true);
        }
        let k = self.dsp_index();
        Ok(self.dsps[k].later_form(&mut self.cx.fx, crate::AGENTS[1 + k], f))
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

    /// A DSP's run ahead (`crate::dsp_batch`): the steps to the one holding `local` pass where the one in progress is
    /// pure ([`lead3::step_pure`]), the node's count and clock with them.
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
