// SPDX-License-Identifier: MPL-2.0

//! The MCU ahead of the DSP and the devices: with the switch `mcu-lead` on ([`crate::levers`]), the steps in which it runs
//! are taken as a lead of many: the MCU's batch runs through them first (`crate::node`'s `plain`, with its stretches and
//! its waiting loops), the DSP and the devices after it, as they would run by turns.
//!
//! By turns, a step is the MCU's instructions, the DSP's, then the device phase, each core for a few instructions.
//! Neither sees the other but through an access: the MCU through one of the bus's full path, the DSP through a port,
//! a write the MCU can read or the SDRAM. So the MCU's own work of many steps may come first, as long as
//!
//! - its access of the full path finds everything as the steps before it leave it: the DSP and the devices run, *live*,
//!   from where they stand to the end of the step before the access, then the access acts ([`Fab::lead_settle`]). The
//!   step goes on by turns;
//! - nothing that happens in those steps would have reached the MCU's later instructions. Where something does, the
//!   DSP and the devices stop there, and the MCU is set back to the end of that step's part of its own.
//!
//! What does ([`Why`]): an interrupt line that differs from the lead's first step on at a step's end; a controller's
//! source that the MCU read empty in the lead and that is no longer; the machine's own ends (a stop, an abort, the
//! power, a report); a device phase that moves the MCU's memory (the memory card's block, the camera's picture, a
//! transfer of the DSP's own DMA to or from the SDRAM), before it; the DSP's write into the SDRAM, before it; its read of
//! a word there the MCU wrote in the lead, before it (it fetches no code there, `crate::dsp_views`).
//! The DSP stops *before* such an access with its bundle undone ([`BusFault::Stall`]): what the bundle wrote is put
//! back, and the ports it had reached answer it again as they did when it runs once more ([`Bundle`]).
//!
//! The set-back is the MCU's core as it was at the lead's top (`ngfxe_cpu_arm::arch::Ti915tSave`), what its writes
//! replaced ([`Journal`]), its bus counts, and the same instructions again up to the step.
//! Nothing it reads there differs: its memory is as it was, and an empty source answers empty again.
//!
//! The interpreter notes each write before it ([`Fab::lead_write`]). With `mcu-lead.blocks` translated code runs in a lead
//! too ([`crate::mcu_xlat`]): each run's writes are noted when it ends, before anything else happens. No rule above ends a
//! lead inside a block: they are looked at in the DSP's half, which runs in an access of the interpreter's or after the
//! MCU's last instruction.
//!
//! Beside a DSP that idles no lead starts: the MCU has the steps to the devices' next due to itself there, with nothing to
//! undo. One in which the DSP goes idle runs on to its end, and the next is no longer than twice what the DSP was awake.
//!
//! While the MCU is ahead the node's clock is the MCU's; the DSP's step stands in [`McuLead`]. Not state: a lead ends
//! before the machine looks.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_arm::Data;
use ngfxe_cpu_arm::arch::Ti915tSave;
use ngfxe_cpu_c55x::BusFault;
use ngfxe_emu_bus::words;
use ngfxe_emu_core::{IrqInputs, Origin, PowerMode, RunExit, StoreId, Time, Width};
use ngfxe_emu_instruments::polldet::ReadsMark;
use ngfxe_ip_wd2::sysicv::{BANK, FIQ_BASE, IRQ_BASE};
use ngfxe_subsys_lead3::instance::MEM;

use crate::dsp::DspAgent;
use crate::dsp_views::in_sdram;
use crate::fabric::{Fab, ticks};
use crate::node::stretch::Leave;

/// The least and the most steps a lead covers.
const CAP_MIN: u64 = 16;
const CAP_MAX: u64 = 4096;

/// Why the MCU was set back.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// An interrupt line moved.
    Line,
    /// A source the MCU read empty.
    Source,
    /// The machine's own end: a stop, an abort, the power, a report.
    End,
    /// A device phase that moves the MCU's memory.
    Memory,
    /// The DSP's read of a word the MCU wrote.
    Read,
    /// The DSP's write into the SDRAM.
    Write,
    /// For the tests.
    Test,
}

/// Their names, in order.
const WHYS: [&str; 7] = [
    "a line",
    "a source",
    "an end",
    "a device's block",
    "the DSP's read",
    "the DSP's write",
    "a test",
];

/// Where the DSP and the devices stand in the step in progress when the MCU has to be set back to the end of its part of
/// it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// In the DSP's run, before a bundle.
    Dsp,
    /// Before the device phase.
    Phase,
    /// After it: the step is over.
    Over,
}

/// The MCU's writes in a lead, oldest first: their place in the arena of its stores, how many bytes, and the bytes there
/// before.
#[derive(Default)]
pub(crate) struct Journal {
    writes: Vec<(u32, u8, [u8; 4])>,
    /// The region the last one lay in: its first address, its size, and what an address there takes to its place.
    region: (u32, u32, u32),
}

impl Journal {
    /// Notes the write of `n` bytes at place `at` of `arena`; `false` for one that lies not whole in it.
    #[inline]
    fn note(&mut self, arena: &[u8], at: u32, n: u8) -> bool {
        let Some(b) = arena.get(at as usize..at as usize + usize::from(n)) else {
            return false;
        };
        let mut old = [0; 4];
        old[..b.len()].copy_from_slice(b);
        self.writes.push((at, n, old));
        true
    }

    /// Notes a block's write at place `at` of the arena, `n` bytes that were the first of `old` (`crate::mcu_xlat`).
    #[cfg(mcu_xlat)]
    pub(crate) fn made(&mut self, at: u32, n: u8, old: [u8; 4]) {
        self.writes.push((at, n, old));
    }

    fn clear(&mut self) {
        self.writes.clear();
    }

    /// Whether one of them met a byte of `at..at + n`.
    fn met(&self, at: u32, n: u32) -> bool {
        self.writes.iter().any(|w| w.0 < at + n && at < w.0 + u32::from(w.1))
    }

    /// Undoes them, the last first, and forgets them.
    fn put_back(&mut self, arena: &mut [u8]) {
        while let Some((at, n, old)) = self.writes.pop() {
            if let Some(dst) = arena.get_mut(at as usize..at as usize + usize::from(n)) {
                dst.copy_from_slice(&old[..usize::from(n)]);
            }
        }
    }
}

/// The live DSP's bundle in progress, for its undoing.
#[derive(Default)]
struct Bundle {
    /// The words it wrote: the store, the offset, the bytes there before, oldest first.
    writes: Vec<(StoreId, u32, [u8; 2])>,
    /// The memory view's counts at its start.
    counts: (u64, u64),
    /// Its port accesses, oldest first: what each answered and the waits it cost. The first `replay` of them were made
    /// before the bundle was undone; the next access is the `next`-th.
    ports: Vec<(u16, u64)>,
    replay: usize,
    next: usize,
    /// The next bundle is the one that was undone.
    again: bool,
}

/// What the leads did since the node was built (this process's work, not state).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct LeadStats {
    /// Leads taken, the steps the MCU ran in them, and those that ended at the MCU's own access.
    pub leads: u64,
    /// ... the steps.
    pub steps: u64,
    /// ... at an access.
    pub accesses: u64,
    /// The set-backs, by `Why`.
    pub back: [u64; 7],
    /// The steps the MCU ran again, and those dropped.
    pub again: u64,
    /// ... dropped.
    pub dropped: u64,
    /// The live DSP's runs, the device phases, the steps passed with the DSP idle.
    pub runs: u64,
    /// ... the phases.
    pub phases: u64,
    /// ... the steps passed.
    pub passed: u64,
    /// The MCU's writes undone.
    pub undone: u64,
    /// The DSP's port accesses answered again, and its interrupts' entries undone.
    pub replayed: u64,
    /// ... the entries.
    pub entries: u64,
    /// Step tops with both running where no lead was taken.
    pub no: u64,
    /// The MCU's translated runs in the leads, their instructions and the writes they noted.
    pub blocks: u64,
    /// ... the instructions.
    pub insns: u64,
    /// ... the writes.
    pub noted: u64,
}

/// The MCU's lead. Not state.
pub(crate) struct McuLead {
    /// One of the three below: what the MCU's bus looks at first.
    pub(crate) busy: bool,
    /// The MCU is ahead; the DSP is here.
    pub(crate) on: bool,
    /// The MCU has to be set back: nothing it does from here on counts.
    pub(crate) dead: bool,
    /// It runs its instructions again.
    pub(crate) again: bool,
    /// The DSP and the devices run after it.
    pub(crate) live: bool,
    dsp: DspAgent,
    /// The DSP's step and the node's count at its top.
    pub(crate) at: (u64, u64),
    /// The devices' quiet window at the lead's top.
    quiet: u64,
    /// At the lead's top: the core's lines, the watchdog's starvations, the MCU's bus counts, the ROM's calls, its core.
    lines: IrqInputs,
    starved: u64,
    counts: (u64, u64),
    rom_calls: [u64; crate::rom::ENTRIES.len()],
    pub(crate) save: Option<Ti915tSave>,
    /// The banks whose source the MCU read empty in the lead: the IRQ controller's, then the FIQ controller's.
    polled: u8,
    /// The poll detector before the first of those reads.
    polls: ReadsMark,
    pub(crate) journal: Journal,
    /// The steps the MCU has begun: one below it is over for the MCU, and it is past its end.
    begun: u64,
    bundle: Bundle,
    /// What the DSP's bundle met.
    met: Option<Why>,
    /// Where the DSP and the devices stopped.
    cut: Option<(Stage, Why)>,
    /// How the DSP's run ended where the machine has to know.
    pub(crate) halt: Option<RunExit>,
    /// The MDI's bracket's first half, of a DSP's run that goes on after the MCU's set-back.
    pub(crate) bracket: Option<(u16, u16)>,
    /// The end of the last step the live DSP ran in.
    ran: u64,
    /// The most steps the next lead covers.
    cap: u64,
    /// For the tests: the step to set the MCU back in, and where; the accesses of the DSP's let go by in it first.
    forced: Option<(u64, Stage)>,
    skip: u8,
    seed: u64,
    pub(crate) stats: LeadStats,
}

impl Default for McuLead {
    fn default() -> McuLead {
        McuLead {
            busy: false,
            on: false,
            dead: false,
            again: false,
            live: false,
            dsp: DspAgent::none(),
            at: (0, 0),
            quiet: 0,
            lines: IrqInputs::NONE,
            starved: 0,
            counts: (0, 0),
            rom_calls: [0; crate::rom::ENTRIES.len()],
            save: None,
            polled: 0,
            polls: ReadsMark::default(),
            journal: Journal::default(),
            begun: 0,
            bundle: Bundle::default(),
            met: None,
            cut: None,
            halt: None,
            bracket: None,
            ran: 0,
            cap: CAP_MIN,
            forced: None,
            skip: 0,
            seed: 0x9E37_79B9_7F4A_7C15,
            stats: LeadStats::default(),
        }
    }
}

impl McuLead {
    /// The live DSP's bundle stopped before an access of the SDRAM's.
    #[inline]
    pub(crate) const fn met(&self) -> bool {
        self.met.is_some()
    }

    /// The MCU has run past the end of its part of step `t`.
    #[inline]
    const fn past(&self, t: u64) -> bool {
        t + 1 < self.begun
    }

    /// The next step to set the MCU back in and where, over `n` steps from `s` on.
    fn force(&mut self, s: u64, n: u64) {
        // xorshift64
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        let stage = match self.seed >> 60 & 3 {
            0 => Stage::Phase,
            1 => Stage::Over,
            _ => Stage::Dsp,
        };
        // every fourth time the step after the devices' first due, where an interrupt's entry is
        let due = self.seed >> 54 & 3 == 0 && (s..s + n).contains(&self.quiet);
        let t = if due {
            self.quiet
        } else {
            s + (self.seed >> 8) % n.max(1)
        };
        self.forced = Some((t, stage));
        self.skip = (self.seed >> 56 & 3) as u8;
    }
}

/// The bit of the controllers' source register at `pa` in [`McuLead::polled`]: the FIQ controller lies behind the IRQ's.
const fn source_bit(pa: u32) -> u8 {
    const _: () = assert!(FIQ_BASE == IRQ_BASE + 3 * BANK);
    1 << (pa.wrapping_sub(IRQ_BASE) / BANK) as u8
}

// The MCU's side of the bus in a lead.
impl Fab {
    /// The MCU's read of the full path while it is ahead, to be set back or runs again; `None`: the access acts, by
    /// turns from here on. An empty source answers in the lead: nothing of the controller moves with it, and it is
    /// looked at again after each step the devices run.
    #[inline(never)]
    pub(crate) fn lead_read(&mut self, pa: u32, w: Width, ctx: &Origin) -> Option<Data> {
        if self.lead.dead {
            return Some(Data::ok(0));
        }
        if self.lead.again {
            if !self.is_source(pa, w) && self.stop.is_none() {
                self.stop = Some(format!(
                    "the MCU's instructions run again met an access at 0x{pa:08X} (pc 0x{:08X}) they had not made",
                    ctx.pc
                ));
            }
            return Some(self.lead_source(pa, ctx));
        }
        if self.quiet_poll(pa, w) && self.lead_empty(source_bit(pa)) && self.obs.poll.read_is_quiet(ctx.pc, pa) {
            if self.lead.polled == 0 {
                self.obs.poll.mark_reads(&mut self.lead.polls);
            }
            self.lead.polled |= source_bit(pa);
            let d = self.lead_source(pa, ctx);
            self.empty_source(ctx.pc, pa);
            return Some(d);
        }
        self.lead_settle(true);
        self.lead.dead.then(|| Data::ok(0))
    }

    /// The empty answer of a source, counted as the bus counts it.
    fn lead_source(&mut self, pa: u32, ctx: &Origin) -> Data {
        self.view.counters_mut().n_reads += 1;
        let _ = self.obs.poll.read(&mut self.cx.fx, ctx.pc, pa, 0, 4, 0);
        Data::ok(0)
    }

    /// Whether the sources `bits` ([`source_bit`]) are empty.
    fn lead_empty(&self, bits: u8) -> bool {
        (0..3).all(|b| {
            (bits >> b & 1 == 0 || self.d.icv.source(b) == 0)
                && (bits >> (b + 3) & 1 == 0 || self.d.ficv.source(b) == 0)
        })
    }

    /// The MCU's other access of the full path in a lead: whether it acts.
    #[inline(never)]
    pub(crate) fn lead_access(&mut self) -> bool {
        if self.lead.on {
            self.lead_settle(true);
        } else if self.lead.again && self.stop.is_none() {
            self.stop = Some(String::from(
                "the MCU's instructions run again met an access they had not made",
            ));
        }
        !(self.lead.dead || self.lead.again)
    }

    /// Before the MCU's plain write of `n` bytes at `pa` in a lead: what it replaces noted. `false` leaves the write to
    /// the full path.
    #[inline]
    pub(crate) fn lead_write(&mut self, pa: u32, n: u8) -> bool {
        if !self.lead.on {
            return !self.lead.dead;
        }
        // where the view puts it
        let pa = pa & !(u32::from(n) - 1);
        let (base, size, _) = self.lead.journal.region;
        if pa.wrapping_sub(base) >= size
            && let Err(plain) = self.lead_region(pa)
        {
            return plain;
        }
        let at = pa.wrapping_add(self.lead.journal.region.2);
        let owner = self.mem.owner();
        self.lead.journal.note(self.mem.stores.arena(owner), at, n)
    }

    /// The region that holds `pa` taken up for the journal. `Err` where it is no memory of the MCU's stores' arena:
    /// `true` for one with nothing behind it or that reads alone, as a die's does, whose write is not plain in any case.
    #[cold]
    fn lead_region(&mut self, pa: u32) -> Result<(), bool> {
        let r = self.view.region_at(pa).and_then(|i| self.view.region(i));
        let r = r.filter(|r| r.writable).ok_or(true)?;
        let (base, size, b) = (r.base, r.size, r.backing.ok_or(true)?);
        let (o, at) = self.mem.stores.locate(b.store).ok_or(false)?;
        if o != self.mem.owner() {
            return Err(false);
        }
        self.lead.journal.region = (base, size, (at as u32).wrapping_add(b.offset).wrapping_sub(base));
        Ok(())
    }
}

// The live DSP's side of the bus.
impl Fab {
    /// Before a bundle of the live DSP: where an undoing of it goes back to.
    pub(crate) fn lead_bundle(&mut self) {
        let counts = self.dsp.as_deref().map_or((0, 0), |d| {
            let c = d.views[MEM].counters();
            (c.n_reads, c.n_writes)
        });
        let b = &mut self.lead.bundle;
        b.writes.clear();
        b.counts = counts;
        if !core::mem::take(&mut b.again) {
            b.ports.clear();
        }
        b.replay = b.ports.len();
        b.next = 0;
    }

    /// Undoes the bundle so far and ends the DSP's run before it.
    fn lead_meet(&mut self, why: Why) -> BusFault {
        while let Some((store, off, old)) = self.lead.bundle.writes.pop() {
            let at = off as usize;
            if let Some(dst) = self.mem.stores.bytes_mut(store).get_mut(at..at + 2) {
                dst.copy_from_slice(&old);
            }
        }
        if let Some(d) = self.dsp.as_deref_mut() {
            let c = d.views[MEM].counters_mut();
            (c.n_reads, c.n_writes) = self.lead.bundle.counts;
        }
        self.lead.bundle.again = true;
        self.lead.met = Some(why);
        BusFault::Stall
    }

    /// Whether the tests want the DSP stopped before an access of this step.
    #[inline]
    pub(crate) fn lead_forced(&self) -> bool {
        matches!(self.lead.forced, Some((t, Stage::Dsp)) if t == self.cx.now) && self.lead.past(self.cx.now)
    }

    /// ... before this one.
    #[inline]
    fn lead_forced_here(&mut self) -> bool {
        if !self.lead_forced() {
            return false;
        }
        let l = &mut self.lead.skip;
        *l = l.wrapping_sub(1);
        *l == u8::MAX
    }

    /// Whether the DSP's access of the SDRAM's program byte `b` has to wait for the MCU: a write always, a read where the
    /// MCU wrote its word in the lead.
    pub(crate) fn lead_waits(&self, b: u32, write: bool) -> bool {
        self.lead.past(self.cx.now)
            && (write
                || self
                    .dsp_place(b)
                    .and_then(|(store, off)| Some((self.mem.stores.locate(store)?.1 as u32).wrapping_add(off)))
                    .is_none_or(|at| self.lead.journal.met(at, 2)))
    }

    /// The live DSP's data read at `word`, before it acts.
    #[inline]
    pub(crate) fn lead_dsp_read(&mut self, word: u32) -> Result<(), BusFault> {
        let b = words::byte_of(word);
        if in_sdram(b) && self.lead_waits(b, false) {
            return Err(self.lead_meet(Why::Read));
        }
        if self.lead_forced_here() {
            return Err(self.lead_meet(Why::Test));
        }
        Ok(())
    }

    /// The live DSP's data write at `word`, before it acts: what it replaces, for the bundle's undoing.
    #[inline]
    pub(crate) fn lead_dsp_write(&mut self, word: u32) -> Result<(), BusFault> {
        let b = words::byte_of(word);
        if in_sdram(b) && self.lead_waits(b, true) {
            return Err(self.lead_meet(Why::Write));
        }
        if self.lead_forced_here() {
            return Err(self.lead_meet(Why::Test));
        }
        if let Some((store, off)) = self.dsp_place(b)
            && let Some(&[hi, lo]) = self.mem.stores.bytes(store).get(off as usize..off as usize + 2)
        {
            self.lead.bundle.writes.push((store, off, [hi, lo]));
        }
        Ok(())
    }

    /// The live DSP's port access, before it acts: the answer it had before its bundle was undone, if it had one.
    pub(crate) fn lead_port(&mut self) -> Result<Option<u16>, BusFault> {
        let b = &mut self.lead.bundle;
        if b.next < b.replay {
            let (v, wait) = b.ports[b.next];
            b.next += 1;
            if let Some(d) = self.dsp.as_deref_mut() {
                d.wait += wait;
            }
            self.lead.stats.replayed += 1;
            return Ok(Some(v));
        }
        if self.lead_forced_here() {
            return Err(self.lead_meet(Why::Test));
        }
        Ok(None)
    }

    /// ... and after it: what it answered, the waits it cost since `before`.
    pub(crate) fn lead_port_done(&mut self, v: u16, before: u64) {
        let now = self.dsp.as_deref().map_or(0, |d| d.wait);
        let b = &mut self.lead.bundle;
        b.ports.push((v, now.wrapping_sub(before)));
        b.next = b.ports.len();
    }
}

impl Fab {
    /// The waits the DSP's bus holds for the core.
    #[inline]
    pub(crate) fn lead_wait(&self) -> u64 {
        self.dsp.as_deref().map_or(0, |d| d.wait)
    }

    /// The DSP's run goes on with the bundle that was undone: its ports answer again as they did, and nothing waits.
    pub(crate) fn lead_goes_on(&mut self) -> Option<(u16, u16)> {
        self.lead.live = true;
        self.lead.begun = 0;
        self.lead.bracket.take()
    }
}

// The lead's course.
impl Fab {
    /// The DSP and the devices live through the steps from where they stand to the end of the one before the step in
    /// progress, in which the MCU is about to access something (`inside`), or which it has not begun. The lead is over,
    /// or `dead` where the MCU has to be set back.
    #[cold]
    pub(crate) fn lead_settle(&mut self, inside: bool) {
        let (now, steps) = (self.cx.now, self.cx.steps);
        self.note_code();
        let mut dsp = core::mem::replace(&mut self.lead.dsp, DspAgent::none());
        (self.cx.now, self.cx.steps) = self.lead.at;
        self.quiet_until = self.lead.quiet;
        let long = core::mem::take(&mut self.long.on);
        let back = self.levers.lead_back;
        {
            let l = &mut *self.lead;
            l.forced = None;
            if back {
                l.force(l.at.0, now - l.at.0);
            }
            l.on = false;
            l.live = true;
            l.ran = l.at.0;
            l.begun = now + u64::from(inside);
            l.met = None;
            l.bundle.again = false;
            l.stats.steps += now - l.at.0;
            l.stats.accesses += u64::from(inside);
        }
        let cut = self.lead_live(&mut dsp, now);
        if long {
            // The lead is over, so the stretch ends with this instruction, whatever its access finds: an empty source read,
            // which leaves a stretch its course, would have the MCU run on with the DSP behind it. Set back, nothing the
            // stretch does from here on counts
            self.long.leave = Leave::Phase;
            // cut, the clock stays where the DSP and the devices stopped: the instruction's further accesses leave it there
            self.long.on = cut.is_none();
        }
        let idle = !dsp.lead3().is_some_and(|a| a.agent.gate().is_open());
        let l = &mut *self.lead;
        l.live = false;
        l.dsp = dsp;
        if let Some((stage, why)) = cut {
            l.cut = Some((stage, why));
            l.dead = true;
            let to = self.cx.now + u64::from(stage != Stage::Over);
            l.stats.back[why as usize] += 1;
            l.stats.again += to - l.at.0;
            l.stats.dropped += now + u64::from(inside) - to;
            l.cap = (2 * (to - l.at.0)).clamp(CAP_MIN, CAP_MAX);
        } else {
            debug_assert_eq!(
                (self.cx.now, self.cx.steps),
                (now, steps),
                "the live steps are the lead's"
            );
            l.journal.clear();
            l.busy = false;
            if idle {
                l.cap = (2 * (l.ran - l.at.0)).clamp(CAP_MIN, CAP_MAX);
            } else if !inside {
                l.cap = (2 * l.cap).min(CAP_MAX);
            }
        }
    }

    /// The live steps before `until`; where they stop for the MCU, the step in progress's stage and why.
    fn lead_live(&mut self, dsp: &mut DspAgent, until: u64) -> Option<(Stage, Why)> {
        let forced = self.lead.forced;
        while self.cx.now < until {
            let t = self.cx.now;
            // by turns the DSP was sampled after the MCU's part, which touched nothing it sees
            self.cx.steps += 1;
            // the last step the DSP's run may reach into: its end neither due, nor the lead's, nor the tests'
            let runs = dsp.lead3().is_some_and(|a| a.agent.gate().is_open());
            let mut last = self.last_quiet(until - 1 - t, runs);
            if let Some((f, _)) = forced
                && f >= t
            {
                last = last.min(f);
            }
            if runs {
                self.lead.stats.runs += 1;
                let exit = dsp.run_to(self, Time(ticks(t + 1)), Time(ticks(last + 1)));
                if let Some(why) = self.lead.met.take() {
                    return Some((Stage::Dsp, why));
                }
                if !matches!(exit, RunExit::Limit | RunExit::Yield | RunExit::Gated) {
                    self.lead.halt = Some(exit);
                }
                if !dsp.held(self) {
                    dsp.sample(self);
                }
                self.lead.ran = self.cx.now + 1;
            } else if !self.cx.fx.touched() {
                self.lead.stats.passed += last - t;
                self.cx.steps += last - t;
                self.cx.now = last;
            }
            let t = self.cx.now;
            let end = t + 1;
            let past = self.lead.past(t);
            let phase = end >= self.quiet_until || self.cx.fx.touched();
            if past && phase && self.moves_memory(end) {
                return Some((Stage::Phase, Why::Memory));
            }
            if past && forced == Some((t, Stage::Phase)) {
                return Some((Stage::Phase, Why::Test));
            }
            self.cx.now = end;
            if phase {
                self.lead.stats.phases += 1;
                self.device_phase(false);
                if !dsp.held(self) {
                    dsp.sample(self);
                }
            }
            if past {
                if let Some(why) = self.lead_broken() {
                    return Some((Stage::Over, why));
                }
                if forced == Some((t, Stage::Over)) {
                    return Some((Stage::Over, Why::Test));
                }
            }
        }
        None
    }

    /// Whether the device phase at `now` may move the MCU's memory itself: the card's block, the camera's picture, a
    /// transfer of the DSP's own DMA there. That one's reads count too: the MCU may have written the words in the lead.
    fn moves_memory(&self, now: u64) -> bool {
        self.d.slot.run.due() <= now
            || self.d.camera.as_deref().is_some_and(|c| c.due() <= now)
            || self.dma_meets_sdram(now)
    }

    /// Whether the MCU's next instruction would have seen the step that just ended.
    #[inline]
    fn lead_broken(&self) -> Option<Why> {
        let fx = &self.cx.fx;
        if self.lines() != self.lead.lines {
            Some(Why::Line)
        } else if self.lead.polled != 0 && !self.lead_empty(self.lead.polled) {
            Some(Why::Source)
        } else if self.halted()
            || self.lead.halt.is_some()
            || fx.pending_abort().is_some()
            || fx.has_diags()
            || fx.has_trace()
            || fx.is_live()
            || self.d.uem.power_state() != PowerMode::On
            || self.d.uem.power_mode() != ngfxe_pmic_uem::mode::PWR_ON
            || self.d.uem.n_wd_starvations != self.lead.starved
            || self.mem.stores.has_hits()
        {
            Some(Why::End)
        } else {
            None
        }
    }

    /// The lead's top: the DSP handed over, everything the MCU's set-back needs, the MCU's quiet window the lead's `n`
    /// steps.
    pub(crate) fn lead_begin(&mut self, dsp: DspAgent, save: Ti915tSave, n: u64) {
        let c = self.view.counters();
        let (counts, lines) = ((c.n_reads, c.n_writes), self.lines());
        let (s, n0) = (self.cx.now, self.cx.steps);
        let l = &mut *self.lead;
        l.busy = true;
        l.on = true;
        l.dsp = dsp;
        l.at = (s, n0);
        l.quiet = self.quiet_until;
        l.lines = lines;
        l.starved = self.d.uem.n_wd_starvations;
        l.counts = counts;
        l.rom_calls = self.rom_calls;
        l.save = Some(save);
        l.polled = 0;
        l.halt = None;
        l.bracket = None;
        l.journal.clear();
        l.stats.leads += 1;
        self.quiet_until = s + n + 2;
    }

    /// The MCU's memory, its bus counts and its polls as at the lead's top, for its core's set-back; then its
    /// instructions run again until [`Fab::lead_over`].
    pub(crate) fn lead_undo(&mut self) -> (Stage, Option<Ti915tSave>) {
        let owner = self.mem.owner();
        self.lead.stats.undone += self.lead.journal.writes.len() as u64;
        // the stores note nothing of what goes back, and a block may hold code there ([`crate::code`])
        for &(at, n, _) in &self.lead.journal.writes {
            self.code.wrote(at, at + u32::from(n));
        }
        self.lead.journal.put_back(self.mem.stores.arena_mut(owner));
        let c = self.view.counters_mut();
        (c.n_reads, c.n_writes) = self.lead.counts;
        self.rom_calls = self.lead.rom_calls;
        if self.lead.polled != 0 {
            self.obs.poll.set_reads(&self.lead.polls);
        }
        let l = &mut *self.lead;
        l.dead = false;
        l.again = true;
        (l.cut.take().map_or(Stage::Over, |c| c.0), l.save.take())
    }

    /// The MCU stands where the DSP and the devices do.
    pub(crate) fn lead_over(&mut self) {
        self.lead.again = false;
        self.lead.busy = false;
    }

    /// The DSP's agent back from the lead, if it is there.
    #[inline]
    pub(crate) fn lead_dsp(&mut self) -> Option<DspAgent> {
        let l = &mut *self.lead;
        (!l.on && l.dsp.lead3().is_some()).then(|| core::mem::replace(&mut l.dsp, DspAgent::none()))
    }

    /// The most steps a lead covers now.
    #[inline]
    pub(crate) fn lead_cap(&self) -> u64 {
        self.lead.cap
    }
}

impl McuLead {
    /// The counts as lines, once a lead was taken.
    pub(crate) fn lines(&self) -> Vec<String> {
        let s = &self.stats;
        if s.leads == 0 {
            return Vec::new();
        }
        let backs: u64 = s.back.iter().sum();
        let mut why = String::new();
        for (name, n) in WHYS.iter().zip(s.back).filter(|w| w.1 != 0) {
            why.push_str(&format!(" {name} {n},"));
        }
        alloc::vec![
            format!(
                "mcu-lead  {} lead(s) over {} step(s), {} to the MCU's access; {backs} set back:{} {} step(s) run again, {} \
                 dropped, {} write(s) undone; no lead at {} step top(s)",
                s.leads, s.steps, s.accesses, why, s.again, s.dropped, s.undone, s.no
            ),
            format!(
                "mcu-lead  after it: {} run(s) of the DSP, {} device phase(s), {} step(s) with the DSP idle",
                s.runs, s.phases, s.passed
            ),
            format!(
                "mcu-lead  in blocks: {} run(s) over {} instruction(s), {} write(s) noted",
                s.blocks, s.insns, s.noted
            ),
        ]
    }
}
