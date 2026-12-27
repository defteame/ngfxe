// SPDX-License-Identifier: MPL-2.0

//! The MCU's lead: with the switch `mcu-lead` on (`crate::levers`), the plain batch (`crate::plain`) takes the steps in
//! which the MCU and one DSP run too, and over a pure stretch of them runs the MCU alone first, then the DSP through the
//! same steps at once, across their ends, as the DSP batch runs a DSP alone (`crate::dsp_batch`), with its translated
//! code.
//!
//! Interleaved a step at a time, the DSP runs a step's few instructions interpreted. In the start and the menu walk the
//! steps in which both run are about half of the core worker's time \[C:run: 52.6 % and 48.2 % in Chrome, on 10.1 % and
//! 2.95 % of the steps\].
//!
//! Over steps `s..=e` in which no MCU instruction reaches anything but the MCU's own plain memory and no device phase
//! falls due, neither processor sees what the other did, so the MCU's instructions first and the DSP's part after give
//! the interleaved result step for step. If the DSP's part ends early, at the step `t` of its first event, `t`'s end may
//! run a device phase or raise a line the MCU's next instruction must see, and a DSP's write the MCU reads lands in `t`:
//! the MCU is set back to the top of step `t + 1`, never by running anything again. Where the DSP's part ends in its
//! `IDLE` with nothing to do at the step's end, the steps after it hold the MCU's instructions alone, and they are kept,
//! unless that part wrote into the SDRAM: with `quiet-writes.sdram` (`crate::quiet_writes`) such a write leaves the
//! step's end nothing to do, and the MCU's steps after it, run before it, may have read the word.
//!
//! While the MCU runs ahead (the fabric's watch in its lead mode, `crate::watch`), these are refused before they act,
//! and the step holding the instruction is not kept: an access through the full path (a device, the API RAM, the NAND,
//! anything not plain; with `mcu-lead.quiet-devices` the quiet ones `crate::lead_device` names are kept), a plain write
//! the DSPs can read (the SDRAM their window shows; the windows onto their blocks never take the plain path), a fetch
//! that faults. Nor is a step kept whose instruction moved an event (an exception, the mode, the wait, a coprocessor
//! write: `ngfxe_cpu_arm::arch::ArchEvents`), or after whose instruction an interrupt line that is up would be taken:
//! the core's lines are held down while it runs ahead, and no interrupt is entered in a lead.
//!
//! The MCU's part does not move the node's clock; the DSP's part runs from the lead's first step with its own
//! (`TikuNode::run_dsp_to`). A set-back puts the core back from its whole at the lead's start (`ArchSave`) and its mark
//! at the step's top (`ArchMark`), the MCU view's two counts from the record beside the mark, and the plain writes' old
//! bytes from the journal, newest first. A write into the MCU's translated code was noted at its step's end
//! (`crate::code`); undone, its blocks are dropped all the same, which costs time only.
//!
//! A lead starts at the top of a step in which the MCU and exactly one DSP run and nothing waits, and covers at most
//! the steps to the quiet window's end, the batch's bound, the NOR's next edge and an adaptive cap of 8 to 512 steps.
//! With `mcu-lead.always-back` the DSP's part stops a step short of the MCU's and the MCU is set back there, so every
//! lead's set-back runs (for the tests).
//!
//! With `mcu-lead.xlat` on, the MCU's part runs the translator's blocks where it can (`crate::mcu_xlat`, its `lead`
//! part): they journal their writes, and the node marks where each run starts, not each step's top inside it (on the
//! PLL a top falls every few instructions): the tops a run crosses take one mark, their counts even. A set-back to a
//! top inside a run puts the core back at the run's start and runs the MCU again to that top. Before the DSP's part
//! that is the same run; after it, the only thing the MCU could read differently in the DSP's part's last step `t` is
//! what the DSP wrote there that the MCU can read (every such write is an event, which ends the DSP's part in its step,
//! so none comes earlier): the DSP's writes into its SDRAM window during the lead's DSP part are kept with their old
//! bytes, set back while the MCU runs again, and put back after it, the DSP's write coming after the MCU's part of its
//! step. A step's top falls every `step` eighths of the core's cycle, a whole number (on the PLL 38), else the lead
//! runs interpreted. An instruction the blocks leave to the interpreter runs as above, its accesses watched.
//!
//! Not state: the marks, the journal and the counts are this process's, and every lead leaves the machine where its
//! steps leave it, at a step's top.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_arm::arch::{ArchCountLoop, ArchMark, ArchSave};
use ngfxe_cpu_arm::{FIQ_LINE, IRQ_LINE, psr};
use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::{AgentId, IrqInputs, Node, Processor, RunExit, StoreId, Time};

use crate::dsp_views::{SDRAM_WINDOW_AT, SDRAM_WINDOW_BYTES};
use crate::fabric::{Fab, ticks};
use crate::node::TikuNode;
use crate::run_ends::End;
use crate::watch::WatchMode;

/// The longest lead, in steps.
pub const LEAD_MAX: u64 = 512;
/// The shortest lead worth taking, and the least the cap falls to.
pub const LEAD_MIN: u64 = 8;

/// A write the lead made: the store, the offset, the width, the bytes it replaced.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Undo {
    store: StoreId,
    off: u32,
    n: u8,
    old: [u8; 4],
}

impl Undo {
    /// A translated write of `n` bytes at `off` in `store`, the value there before it `old` (little-endian).
    #[cfg_attr(
        not(any(mcu_xlat, test)),
        expect(dead_code, reason = "a translated write: the translator's and the tests' alone")
    )]
    pub(crate) fn of(store: StoreId, off: u32, n: u8, old: u32) -> Undo {
        Undo {
            store,
            off,
            n,
            old: old.to_le_bytes(),
        }
    }

    /// An entry with nothing to put back, in `store`: the place of a device access (`crate::lead_device`).
    pub(crate) const fn nothing(store: StoreId) -> Undo {
        Undo {
            store,
            off: 0,
            n: 0,
            old: [0; 4],
        }
    }

    /// The bytes it replaced put back.
    pub(crate) fn put_back(&self, stores: &mut Stores) {
        let at = self.off as usize;
        if let Some(dst) = stores.bytes_mut(self.store).get_mut(at..at + usize::from(self.n)) {
            dst.copy_from_slice(&self.old[..usize::from(self.n)]);
        }
    }

    /// The bytes it replaced put back ahead of the journal's undoing, as a device's write (code decoded from them must
    /// go), and nothing left to put back (a write into the window the lead's DSP part put back,
    /// `crate::lead_window::LeadWindow::undo_after`).
    pub(crate) fn take_back(&mut self, stores: &mut Stores) {
        self.put_back(stores);
        stores.mark_dirty(self.store, self.off, u32::from(self.n));
        self.n = 0;
    }
}

/// The MCU view's reads and writes and the journal's length beside a mark.
type Side = (u64, u64, usize);

/// The core at the top of one of the lead's steps.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Mark {
    /// Taken from the core, beside its [`Side`].
    Core(ArchMark, Side),
    /// Inside a translated run: the run's start (`McuLead::starts`, by index) and the count at the top.
    #[cfg_attr(
        not(mcu_xlat),
        allow(dead_code, reason = "no run is translated without the translator")
    )]
    Rerun(u32, u64),
    /// Inside a counted loop taken in closed form: the loop (`McuLead::counts`, by index) and the count at the top, where
    /// the core stands as the loop leaves it at the first boundary at or past that count.
    Count(u32, u64),
}

/// The core at the tops of `n` of the lead's steps in a row, from its step `j` on. One where a mark was taken from the
/// core; inside one translated run or one counted loop, as many as it crosses, `step` counts apart.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Tops {
    j: u64,
    n: u64,
    /// The first one's.
    mark: Mark,
    step: u64,
}

impl Tops {
    /// The one top of step `j`.
    const fn one(j: u64, mark: Mark) -> Self {
        Self::run(j, 1, mark, 0)
    }

    /// The `n` tops from step `j`'s on, `step` counts apart, inside the run or the loop of the first one's `mark`.
    const fn run(j: u64, n: u64, mark: Mark, step: u64) -> Self {
        Self { j, n, mark, step }
    }

    /// The mark `k` tops on from the first.
    const fn at(&self, k: u64) -> Mark {
        match self.mark {
            Mark::Core(..) => self.mark,
            Mark::Rerun(si, to) => Mark::Rerun(si, to + k * self.step),
            Mark::Count(ci, to) => Mark::Count(ci, to + k * self.step),
        }
    }
}

/// The mark at the top of the lead's step `j` in `marks`, which hold every step's from 0 on in order; `None` past the
/// last.
fn mark_of(marks: &[Tops], j: u64) -> Option<Mark> {
    let t = &marks[marks.partition_point(|t| t.j <= j).checked_sub(1)?];
    let k = j - t.j;
    (k < t.n).then(|| t.at(k))
}

/// Where every step of a lead is the same whole number of the core's eighths: the count at the lead's first step's top,
/// and that number.
#[derive(Copy, Clone, Debug)]
struct Even {
    c0: u64,
    step: u64,
}

impl Even {
    /// The `kk` steps from the one whose top is at the count `c0` on, the next one's at `c1` and the last one's end at
    /// `end`, where each is the same whole number of eighths: where the first one's times `kk` are them all. The tops'
    /// counts are the whole part of a value that grows evenly, so with both ends even each top between lies a step after
    /// the last.
    fn of(c0: u64, c1: u64, end: u64, kk: u64) -> Option<Self> {
        let step = c1.wrapping_sub(c0);
        (step != 0 && u32::try_from(step).is_ok() && end.wrapping_sub(c0) == kk * step).then_some(Self { c0, step })
    }

    /// The count at the top of the lead's step `j`.
    const fn top(self, j: u64) -> u64 {
        self.c0 + j * self.step
    }

    /// The steps that end at the count `at` or before it.
    const fn whole(self, at: u64) -> u64 {
        at.saturating_sub(self.c0) / self.step
    }
}

/// A counted delay loop the lead took in closed form ([`TikuNode::lead_count`]): the loop at its head, and the [`Side`]
/// there, which holds across it (it reads and writes nothing).
#[derive(Copy, Clone, Debug, PartialEq)]
struct CountAt {
    l: ArchCountLoop,
    side: Side,
}

impl CountAt {
    /// The core and its side at the count `to` inside the loop.
    fn at(&self, to: u64) -> (ArchMark, Side) {
        let m = self.l.boundary(to.saturating_sub(self.l.base().since));
        (self.l.mark_after(m), self.side)
    }
}

/// How a counted loop at the core's pc went ([`TikuNode::lead_count`]).
enum Counted {
    /// None there, or not to be taken.
    No,
    /// Taken to its exit inside the step the lead stands in.
    Exit,
    /// Taken to the lead's end.
    Bound,
}

/// A mark's core and side: taken from the core, or worked out from a counted loop of `counts`; a translated run's has
/// none (it is run again).
#[cfg(mcu_xlat)]
fn mark_core(m: &Mark, counts: &[CountAt]) -> Option<(ArchMark, Side)> {
    match *m {
        Mark::Core(a, s) => Some((a, s)),
        Mark::Count(ci, to) => counts.get(ci as usize).map(|c| c.at(to)),
        Mark::Rerun(..) => None,
    }
}

/// Where a translated run in a lead started: the core's mark and its [`Side`].
#[derive(Copy, Clone, Debug, PartialEq)]
struct RunStart {
    mark: ArchMark,
    side: Side,
}

impl Fab {
    /// The lead's plain write of `n` bytes at `pa`, before it acts: `false` where the DSPs can read the place (the SDRAM
    /// their window shows), else `true` with the bytes it replaces journaled. A place the view's shortcut declines is
    /// left to it (the full path then refuses the access).
    pub(crate) fn lead_write(&mut self, pa: u32, n: u8) -> bool {
        let a = pa & !(u32::from(n) - 1);
        let Some(r) = self.view.region_at(a).and_then(|i| self.view.region(i)) else {
            return true;
        };
        let Some(b) = r.backing else { return true };
        let off = b.offset.wrapping_add(a.wrapping_sub(r.base));
        // the SDRAM the DSPs' window shows: refused, unless the lead keeps such a write with its step
        // (`crate::lead_window`)
        let window = b.store == self.ids.sdram && off.wrapping_sub(SDRAM_WINDOW_AT) < SDRAM_WINDOW_BYTES;
        if window && !self.lead_window_on {
            return false;
        }
        let at = off as usize;
        if let Some(now) = self.stores.bytes(b.store).get(at..at + usize::from(n)) {
            let mut old = [0u8; 4];
            old[..usize::from(n)].copy_from_slice(now);
            if window {
                let j = self.watch.journal.len() as u32;
                self.lead_window.keep(j, off, n, self.lead_now);
            }
            self.watch.journal.push(Undo {
                store: b.store,
                off,
                n,
                old,
            });
        }
        true
    }

    /// The watch in its lead mode, nothing fouled or journaled (`on`), or off.
    fn watch_lead(&mut self, on: bool) {
        if on {
            self.watch.start(WatchMode::Lead);
            self.watch.journal.clear();
        } else {
            self.watch.stop();
        }
    }

    /// The watch in its lead mode again, nothing fouled, the journal kept (a set-back's run, `TikuNode::lead_rerun`).
    fn watch_lead_on(&mut self) {
        self.watch.start(WatchMode::Lead);
    }

    /// The DSP's writes the MCU can read, kept during the lead's DSP part: their old bytes back, newest first (`new`
    /// false), or their new ones, oldest first, each one's old bytes taken again from what lies beneath it then. A
    /// set-back between may have changed those (the MCU's later writes into the window put back beneath,
    /// `crate::lead_window`), so a later setting aside puts back what lies beneath now, not the MCU's later value.
    fn dsp_writes_set(&mut self, new: bool) {
        let sdram = self.ids.sdram;
        let bytes = self.stores.bytes_mut(sdram);
        if new {
            for (off, old, now) in &mut self.dsp_writes {
                if let Some(b) = bytes.get_mut(*off as usize..*off as usize + 2) {
                    old.copy_from_slice(b);
                    b.copy_from_slice(now);
                }
            }
        } else {
            for &(off, old, _) in self.dsp_writes.iter().rev() {
                if let Some(b) = bytes.get_mut(off as usize..off as usize + 2) {
                    b.copy_from_slice(&old);
                }
            }
        }
        for &(off, ..) in &self.dsp_writes {
            self.stores.mark_dirty(sdram, off, 2);
        }
    }

    /// Puts the journal back down to `len` entries, newest first. The window's writes the lead kept past it are marked
    /// changed (a DSP or the MCU may have decoded code from them since) and forgotten (`crate::lead_window`), its device
    /// accesses undone (`crate::lead_device`).
    pub(crate) fn lead_undo(&mut self, len: usize) {
        self.lead_devices_undo(len);
        while self.watch.journal.len() > len {
            let Some(u) = self.watch.journal.pop() else { break };
            u.put_back(&mut self.stores);
        }
        if !self.lead_window.writes.is_empty() {
            let sdram = self.ids.sdram;
            for w in self.lead_window.writes.iter().rev() {
                if (w.journal as usize) < len {
                    break;
                }
                if !w.undone {
                    self.stores.mark_dirty(sdram, w.off, u32::from(w.n));
                }
            }
            self.lead_window.truncate(len);
        }
    }

    /// [`Fab::lead_undo`] beneath the DSP's writes kept in the lead's DSP part: where the lead kept writes into the
    /// window, which the DSP's part may have written over after them (it ran after the MCU's), its writes are set aside
    /// first (newest first) and put back after (oldest first), so the bytes come out as the machine's order leaves them.
    /// Elsewhere the two touch no byte in common.
    fn lead_undo_beneath(&mut self, len: usize) {
        let beneath = !self.lead_window.writes.is_empty() && !self.dsp_writes.is_empty();
        if beneath {
            self.dsp_writes_set(false);
        }
        self.lead_undo(len);
        if beneath {
            self.dsp_writes_set(true);
        }
    }

    /// The running DSP's data read (`fetch` false) or fetch of the SDRAM window's bytes `off..off + n` (SDRAM offsets)
    /// at its step `d`, in the lead's DSP part with the MCU's window writes kept (`mcu-lead.window-writes`). Where a page
    /// of them holds a kept write of a step after `d`, the MCU's kept writes of the steps after `d` are put back first,
    /// beneath the DSP's kept writes, so the access sees the bytes the steps one by one show it; and it counts as an
    /// event, which ends the DSP's part at the end of `d`. There the MCU is set back to the top of `d + 1`, where putting
    /// those writes back again changes nothing, and its steps after `d` run again. Whether it met one.
    pub(crate) fn lead_window_meet(&mut self, off: u32, n: u32, fetch: bool) -> bool {
        let d = self.cx.now;
        let last = off.wrapping_add(n.saturating_sub(1));
        let later = |o: u32| self.lead_window.latest_at(o).is_some_and(|w| w > d);
        if !(later(off) || (last >> 12 != off >> 12 && later(last))) {
            return false;
        }
        self.dsp_writes_set(false);
        self.lead_window
            .undo_after(d, &mut self.stores, &mut self.watch.journal);
        self.dsp_writes_set(true);
        let k = self.dsp_index();
        self.dsps[k].events += 1;
        self.lead_meets[usize::from(fetch)] += 1;
        true
    }
}

/// The MCU's accesses its leads refused, by kind (this process's work, not state): a write into the SDRAM window the
/// DSPs read (with `mcu-lead.window-writes` kept, so none then), a full access's read, its write (a device, a window onto a
/// DSP's memory, the API RAM), the MMU's walk leaving the plain path, a fetch that faulted; and the full accesses by their
/// 4 KiB page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeadRefusals {
    /// By kind: window writes, full reads, full writes, walks, fetches.
    pub kinds: [u64; 5],
    /// The full accesses by page (the physical address's top 20 bits).
    pub pages: alloc::collections::BTreeMap<u32, u64>,
}

impl LeadRefusals {
    /// Counts a refusal of kind `k` (as [`LeadRefusals::kinds`]) at physical address `pa`.
    pub(crate) fn note(&mut self, k: usize, pa: u32) {
        self.kinds[k] += 1;
        if k == 1 || k == 2 {
            *self.pages.entry(pa & !0xFFF).or_default() += 1;
        }
    }

    /// The report's line: the kinds, then the eight pages most refused.
    #[must_use]
    pub fn line(&self) -> String {
        let mut p: Vec<(u32, u64)> = self.pages.iter().map(|(&a, &n)| (a, n)).collect();
        p.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let top = p
            .iter()
            .take(8)
            .map(|(a, n)| format!("0x{a:08X} {n}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "mcu-lead  the accesses refused: window writes {}, full reads {}, full writes {}, walks {}, fetches {}; the \
             full accesses' pages most refused: {}",
            self.kinds[0],
            self.kinds[1],
            self.kinds[2],
            self.kinds[3],
            self.kinds[4],
            if top.is_empty() { "none" } else { top.as_str() }
        )
    }
}

/// What the MCU's leads did since the node was built (this process's work, not state).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct McuLeadStats {
    /// Leads taken.
    pub leads: u64,
    /// The MCU's instructions run in them, those set back included.
    pub insns: u64,
    /// The steps they covered, kept.
    pub steps: u64,
    /// Leads whose MCU met an instruction not kept, by why: an access the watch refused, an event (an exception, the
    /// mode, the wait, a coprocessor write), an interrupt it would take after it, anything else (a stop, stale lines, the
    /// head of the waiting loop the rule holds, where the DSP's batch takes the steps with the MCU virtual).
    pub refused: [u64; 4],
    /// The events among them, by kind: an SWI, another exception, a mode change, a coprocessor write, the wait, a write
    /// to another mode's registers.
    pub events: [u64; 6],
    /// Steps kept in leads with coprocessor writes in them that left CP15's and the MMU's registers as the lead's start
    /// had them.
    pub cp_kept: u64,
    /// Leads whose MCU ran to their bound.
    pub bound: u64,
    /// Those by the bound: the batch's, the quiet window's end, the NOR's next edge, the cap.
    pub bounds: [u64; 4],
    /// Leads none of whose steps could be kept.
    pub empty: u64,
    /// Leads whose DSP's part ended before their last step, the MCU set back.
    pub set_back: u64,
    /// The steps those set-backs dropped.
    pub dropped: u64,
    /// Leads whose DSP went idle before their last step, the MCU's steps after it kept.
    pub idle: u64,
    /// Leads whose DSP went idle before their last step after a write into the SDRAM, the MCU set back all the same
    /// (among [`McuLeadStats::set_back`]).
    pub idle_wrote: u64,
    /// The DSP's runs in leads.
    pub runs: u64,
    /// Steps at whose top no lead was taken, the MCU and one DSP running: the bound below [`LEAD_MIN`] (the quiet
    /// window's end, the batch's bound, the NOR's next edge or the cap), the MCU waiting or an interrupt due to it,
    /// something waiting at the step's end or an instrument, the NOR not answering its array, the DSP behind the clock.
    pub no: [u64; 5],
    /// Step tops where the lines a device access left stale were worked out for a lead.
    pub synced: u64,
    /// Step tops in the batch where both DSPs ran beside the MCU, which no lead takes (`mcu-lead.dsps` off).
    pub both: u64,
    /// Leads over both DSPs (`mcu-lead.dsps`).
    pub both_leads: u64,
    /// The steps their windows ran both DSPs through.
    pub both_steps: u64,
    /// Translated runs in leads (`mcu-lead.xlat`).
    pub xlat_runs: u64,
    /// Their instructions (among [`McuLeadStats::insns`]).
    pub xlat_insns: u64,
    /// The writes their blocks journaled.
    pub xlat_writes: u64,
    /// Set-backs to a top inside a translated run, the MCU run again from the run's start.
    pub reruns: u64,
    /// The DSP's writes the MCU can read set aside for them (the DSP's part's last step's).
    pub set_aside: u64,
    /// The MCU's writes into the window kept in leads (`mcu-lead.window-writes`): the writes, the leads that kept any,
    /// and the pages they lay in, summed over those leads.
    pub window_kept: u64,
    /// See `window_kept`.
    pub window_leads: u64,
    /// See `window_kept`.
    pub window_pages: u64,
    /// Counted delay loops the MCU's part took in closed form (`mcu-lead.closed-loops`), the steps they covered and the
    /// instructions they passed over.
    pub closed: u64,
    /// See `closed`.
    pub closed_steps: u64,
    /// See `closed`.
    pub closed_insns: u64,
    /// The step tops the MCU's parts marked, and the marks they took: one for all the tops a translated run or a loop
    /// in closed form crosses.
    pub tops: u64,
    /// See `tops`.
    pub marks: u64,
    /// The lockstep over leads (the MCU's translator checking, `mcu-lead.xlat` on): leads whose MCU part ran blocks
    /// run again interpreted, and set-backs run again from a run's start against the interpreted run's mark, checked;
    /// those that differ.
    pub checks: (u64, u64),
    /// The DSP parts' data reads and fetches of the SDRAM window that met a kept MCU write of a later step
    /// (`mcu-lead.window-writes`), each taken back first (`Fab::lead_window_meet`).
    pub window_meets: [u64; 2],
    /// The MCU's quiet device accesses kept in leads (`mcu-lead.quiet-devices`): the interrupt controllers' reads
    /// (those of dropped steps among them), their depths written, the trace window's writes, the MCU timer's reads, the
    /// serial bus's status reads, the busy NOR die's reads (`mcu-lead.busy-chip`).
    pub devices: [u64; 6],
}

impl McuLeadStats {
    /// The run report's lines.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let s = self;
        alloc::vec![
            format!(
                "mcu-lead  {} lead(s) over {} step(s), {} MCU instruction(s) run in them; no lead at {} step top(s): its \
                 bound short {}, the MCU waiting or an interrupt due {}, something waiting at the step's end {}, the NOR \
                 busy {}, the DSP behind {}; stale lines worked out for a lead {}; step tops with both DSPs beside the \
                 MCU and no lead {}; leads over both DSPs {}, their windows over {} step(s)",
                s.leads,
                s.steps,
                s.insns,
                s.no.iter().sum::<u64>(),
                s.no[0],
                s.no[1],
                s.no[2],
                s.no[3],
                s.no[4],
                s.synced,
                s.both,
                s.both_leads,
                s.both_steps
            ),
            format!(
                "mcu-lead  the MCU's part: {} to its bound (the batch's {}, the quiet window's end {}, the NOR's edge {}, \
                 the cap {}), {} to an instruction not kept (an access refused {}, an event {}, an interrupt {}, else {}; \
                 {} keeping no step); the events: an SWI {}, another exception {}, a mode change {}, a coprocessor write \
                 {}, the wait {}, another mode's registers {}; steps kept with coprocessor writes {}",
                s.bound,
                s.bounds[0],
                s.bounds[1],
                s.bounds[2],
                s.bounds[3],
                s.refused.iter().sum::<u64>(),
                s.refused[0],
                s.refused[1],
                s.refused[2],
                s.refused[3],
                s.empty,
                s.events[0],
                s.events[1],
                s.events[2],
                s.events[3],
                s.events[4],
                s.events[5],
                s.cp_kept
            ),
            format!(
                "mcu-lead  the DSP's part: {} run(s), {} ended early with the MCU set back ({} step(s) dropped; {} idle \
                 after a write into the SDRAM), {} idle with the MCU's steps kept",
                s.runs, s.set_back, s.dropped, s.idle_wrote, s.idle
            ),
            format!(
                "mcu-lead  translated: {} run(s) over {} instruction(s), {} write(s) journaled; {} set-back(s) run \
                 again from a run's start, {} DSP write(s) set aside for them; lockstep: {} check(s), {} differ",
                s.xlat_runs, s.xlat_insns, s.xlat_writes, s.reruns, s.set_aside, s.checks.0, s.checks.1
            ),
            format!(
                "mcu-lead  the window's writes kept: {} in {} lead(s), {} page(s) touched over them",
                s.window_kept, s.window_leads, s.window_pages
            ),
            format!(
                "mcu-lead  the DSP's part met the MCU's kept writes into the SDRAM window of a later step: reads {}, \
                 fetches {}",
                s.window_meets[0], s.window_meets[1]
            ),
            format!(
                "mcu-lead  counted loops in closed form: {} over {} step(s), {} instruction(s) passed over; {} step \
                 top(s) in {} mark(s)",
                s.closed, s.closed_steps, s.closed_insns, s.tops, s.marks
            ),
            format!(
                "mcu-lead  quiet device accesses kept: {} read(s) of an interrupt controller, {} depth(s) written, {} \
                 write(s) into the trace window, {} read(s) of the MCU timer, {} of the serial bus's status, {} of \
                 the busy NOR",
                s.devices[0], s.devices[1], s.devices[2], s.devices[3], s.devices[4], s.devices[5]
            ),
        ]
    }
}

/// The MCU's lead. Not state.
#[derive(Clone, Debug)]
pub(crate) struct McuLead {
    /// The core whole at the lead's start.
    save: ArchSave,
    /// The core at the top of each of the lead's steps, from its first on, in order ([`mark_of`]).
    marks: Vec<Tops>,
    /// The translated runs' starts, by index (`Mark::Rerun`).
    starts: Vec<RunStart>,
    /// The counted loops taken in closed form, by index (`Mark::Count`).
    counts: Vec<CountAt>,
    /// In a check: the translated run's marks and starts, beside the interpreted run's that stand.
    check: Option<(Vec<Tops>, Vec<RunStart>)>,
    /// The MCU view's reads and writes when the MCU's part ended.
    end: (u64, u64),
    /// The longest lead (adaptive).
    cap: u64,
    /// The counts.
    pub(crate) stats: McuLeadStats,
    /// The lockstep's first differences.
    first: Vec<String>,
}

impl Default for McuLead {
    fn default() -> Self {
        Self {
            save: ArchSave::default(),
            marks: Vec::new(),
            starts: Vec::new(),
            counts: Vec::new(),
            check: None,
            end: (0, 0),
            cap: 64,
            stats: McuLeadStats::default(),
            first: Vec::new(),
        }
    }
}

/// How the MCU's part ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Stop {
    /// An instruction not kept, in the step after its last kept one, and why ([`McuLeadStats::refused`]'s index).
    Refused(usize),
    /// At the lead's bound.
    Bound,
}

/// What a lead did.
pub(crate) enum Lead {
    /// No lead: the batch runs the step as usual.
    No,
    /// The lead ran its steps and its last step's end: the steps it covered.
    Ran(u64),
}

impl TikuNode {
    /// What the MCU's leads did since the node was built. Not state.
    #[must_use]
    pub fn mcu_lead_stats(&self) -> McuLeadStats {
        McuLeadStats {
            window_meets: self.fab.lead_meets,
            devices: self.fab.lead_devices.counts,
            ..self.mcu_lead.stats
        }
    }

    /// The leads' report: their counts' lines ([`McuLeadStats::lines`]) and the lockstep's first differences.
    #[must_use]
    pub fn mcu_lead_lines(&self) -> Vec<String> {
        let mut out = self.mcu_lead_stats().lines();
        out.push(self.fab.lead_refusals.line());
        out.extend(self.mcu_lead.first.iter().map(|d| format!("mcu-lead    {d}")));
        out
    }

    /// The one DSP that runs beside the MCU, by index, where exactly one does.
    fn lead_dsp(&self) -> Option<usize> {
        match (self.agents[1].gate().is_open(), self.agents[2].gate().is_open()) {
            (true, false) => Some(0),
            (false, true) => Some(1),
            _ => None,
        }
    }

    /// Whether the NOR die, answering something else than its array, answers as it does now until its next edge, which
    /// bounds a lead (`mcu_lead_step`) and a window of the two DSPs (`crate::dsps_apart`): its answers move by commands
    /// alone, but for the toggle bits its reads move (`ngfxe_part_mem::nor::Nor::poll_key`). A command is a write to a
    /// device, which no lead keeps and no DSP makes; a DSP reads the array beside the device, and where that is refused
    /// its private run ends before it. `false` with [`crate::levers::MCU_LEAD_BUSY_CHIP`] off.
    pub(crate) fn chip_stays_busy(&self) -> bool {
        let f = &*self.fab;
        let die = &f.d.nor.nor;
        f.levers.lead_busy_chip && die.poll_key().is_some() && die.next_edge(f.cx.now).is_none_or(|e| e > f.cx.now)
    }

    /// Whether a lead may start while the NOR die answers something else than its array: the lead's steps meet the die
    /// as its first step does ([`TikuNode::chip_stays_busy`]), and so do the DSPs after them. Each window must send data
    /// accesses to the device: a status read is kept as one (`crate::lead_device`), and a table walk stops the lead. The
    /// MCU fetches from the executable backing as in any step.
    fn lead_beside_busy_chip(&self) -> bool {
        use ngfxe_emu_bus::kind;

        let f = &*self.fab;
        let flash = &f.d.nor;
        if !self.chip_stays_busy() {
            return false;
        }
        let device = |id: ngfxe_emu_core::RegionId| {
            f.view.region(id.0).is_some_and(|r| {
                r.kind == kind::MMIO
                    && r.dev == Some(flash.dev())
                    && !r.writable
                    && r.backing.is_some_and(|b| b.store == f.ids.nor)
            })
        };
        let (main, alias) = flash.kinds();
        main == kind::MMIO
            && flash.region().is_some_and(device)
            && flash.alias().is_none_or(|id| alias == kind::MMIO && device(id))
    }

    /// Why a lead may not start at this step's top, by [`McuLeadStats::no`]'s index past the bound's; `None` where it may:
    /// the MCU runs and no interrupt is due to it (1), nothing waits at the step's end and no instrument looks at a step
    /// (2), the NOR answers its array or `lead_beside_busy_chip` holds (3), the DSP is not behind the clock (4)
    /// (`run_dsp_to`). Stale lines were worked out at this top, as the MCU's run would first.
    fn lead_calm(&self, k: usize) -> Option<usize> {
        let (cpu, f) = (&*self.cpu, &*self.fab);
        let fx = &f.cx.fx;
        if cpu.waiting() || cpu.takes_interrupt() {
            return Some(1);
        }
        if cpu.has_breakpoints()
            || f.lines_stale
            || f.stop.is_some()
            || f.long
            || fx.touched()
            || fx.tracing()
            || fx.has_diags()
            || fx.pending_abort().is_some()
            || !f.d.lines.is_empty()
            || f.d.latch.pending
            || f.dr4t.is_some()
            || f.run.per_insn
            || f.run.guard.armed()
            || f.stores.has_hits()
            || f.watch.mode != WatchMode::Off
        {
            return Some(2);
        }
        if !f.d.nor.transparent() && !self.lead_beside_busy_chip() {
            return Some(3);
        }
        (self.dsp_step(k) < f.cx.now).then_some(4)
    }

    /// A lead from the current step's top, below the batch's bound `until_step` ([`crate::mcu_lead`]); a DSP's stop it
    /// met goes to `halt`. `direct` belongs to this plain batch alone. It asks for one ordinary step where the last
    /// lead refused an access. The DSP may have changed what the MCU will do there, so the step runs in full.
    pub(crate) fn mcu_lead_step(
        &mut self,
        until_step: u64,
        halt: &mut Option<(AgentId, RunExit)>,
        direct: &mut bool,
    ) -> Lead {
        let take_step = core::mem::take(direct);
        // the one DSP that runs beside the MCU, or with `mcu-lead.dsps` both (`None`)
        let k = match self.lead_dsp() {
            Some(k) => Some(k),
            None if self.fab.levers.lead_dsps && self.agents[1].gate().is_open() && self.agents[2].gate().is_open() => {
                None
            }
            None => {
                self.mcu_lead.stats.both += 1;
                return Lead::No;
            }
        };
        let f = &*self.fab;
        let (s, n0) = (f.cx.steps, f.cx.now);
        // the steps s..s+kk-1: no device phase due at the end of any but the last, the NOR steady through them
        let steady = f.d.nor.nor.next_edge(n0).map_or(u64::MAX, |e| e.saturating_sub(n0));
        // which bound is the least: the batch's, the quiet window's end, the NOR's next edge, the cap
        let terms = [
            until_step.saturating_sub(s),
            f.quiet_until.saturating_sub(n0),
            steady,
            self.mcu_lead.cap,
        ];
        let (src, kk) = terms
            .iter()
            .copied()
            .enumerate()
            .min_by_key(|&(_, t)| t)
            .unwrap_or((3, 0));
        if kk < LEAD_MIN {
            self.mcu_lead.stats.no[0] += 1;
            return Lead::No;
        }
        // the lines a device access left stale, worked out as the MCU's run of this step works them out first
        // (`Node::run_agent`), the clock's stop with them
        if self.fab.lines_stale {
            self.sync();
            self.take_idle_stop();
            self.mcu_lead.stats.synced += 1;
        }
        let calm = match k {
            Some(k) => self.lead_calm(k),
            None => self.lead_calm(0).or_else(|| self.lead_calm(1)),
        };
        if let Some(why) = calm {
            self.mcu_lead.stats.no[why] += 1;
            return Lead::No;
        }
        if take_step {
            return Lead::No;
        }
        // the window's writes kept in a lead beside one DSP (`crate::lead_window`), refused in one over both
        self.fab.lead_window.clear();
        self.fab.lead_window_on = self.fab.levers.window_writes && k.is_some();
        // the quiet device accesses kept in either (`crate::lead_device`)
        self.fab.lead_devices_start(self.fab.levers.lead_devices);
        let (led, stop) = self.lead_mcu(kk);
        #[cfg(mcu_xlat)]
        let (led, stop) = self.lead_check((led, stop), kk);
        let st = &mut self.mcu_lead.stats;
        st.leads += 1;
        match stop {
            Stop::Refused(why) => st.refused[why] += 1,
            Stop::Bound => {
                st.bound += 1;
                st.bounds[src] += 1;
            }
        }
        // the step holding the instruction not kept is the MCU's no more
        if stop != Stop::Bound {
            self.lead_set_back(led);
        }
        if led == 0 {
            self.mcu_lead.stats.empty += 1;
            self.fab.watch.journal.clear();
            self.lead_window_end();
            self.fab.lead_devices_end();
            self.mcu_lead.check = None;
            return Lead::No;
        }
        // the DSP's part of the steps s..=e (one short where the set-back is forced), the node's count as the MCU's
        // run of step s leaves it
        let back = self.fab.levers.lead_back && led > 1;
        let want = led - u64::from(back);
        let e = n0 + want - 1;
        // Only keeping all led steps leaves the MCU at the top of the step that contained the access.
        let refused = self.fab.levers.lead_direct_step && stop == Stop::Refused(0);
        let Some(k) = k else {
            let result = self.lead_both(until_step, led, want, kk, halt);
            *direct = refused && matches!(result, Lead::Ran(n) if n == led);
            return result;
        };
        self.fab.cx.steps = s + 1;
        self.refresh_agents();
        self.fab.ends.bound = End::Lead;
        // the DSP's writes the MCU can read, kept for a set-back that runs the MCU again (`lead_rerun`)
        self.fab.dsp_writes.clear();
        self.fab.dsp_writes_kept = true;
        let exit = self.run_dsp_to(k, Time(ticks(n0 + 1)), Time(ticks(e + 1)));
        self.fab.dsp_writes_kept = false;
        self.mcu_lead.stats.runs += 1;
        match exit {
            RunExit::Limit | RunExit::Yield | RunExit::Gated => {}
            exit => {
                halt.get_or_insert((AgentId(1 + k as u8), exit));
            }
        }
        // ended early in its IDLE with nothing to do at the step's end, the other DSP still gated: the steps after it
        // are the MCU's alone, and nothing falls due in them
        let mut t = self.fab.cx.now;
        debug_assert!(t <= e, "the DSP's part past the lead");
        let other = 1 - k;
        if t < e
            && exit == RunExit::Gated
            && halt.is_none()
            && self.fab.step_quiet()
            && !self.agents[1 + other].gate().is_open()
        {
            // unless its part wrote into the SDRAM (which leaves the step's end nothing to do with `quiet-writes`): the
            // MCU's steps after the write ran before it, and may have read what it wrote
            if self.fab.dsp_writes.is_empty() {
                let d = e - t;
                let f = &mut *self.fab;
                f.cx.now += d;
                f.cx.steps += d;
                t = e;
                self.mcu_lead.stats.idle += 1;
            } else {
                self.mcu_lead.stats.idle_wrote += 1;
            }
        }
        // the MCU at the top of step t + 1: set back where the DSP's part ended before the MCU's
        let kept = t - n0 + 1;
        *direct = refused && kept == led;
        if kept < led {
            self.lead_set_back(kept);
        }
        self.fab.watch.journal.clear();
        self.lead_window_end();
        self.fab.lead_devices_end();
        self.fab.dsp_writes.clear();
        self.mcu_lead.check = None;
        if kept < want {
            let st = &mut self.mcu_lead.stats;
            st.set_back += 1;
            st.dropped += want - kept;
        }
        self.lead_adapt(kept, want, kk);
        self.mcu_lead.stats.steps += kept;
        // the rest of step t as the batch takes it (`crate::plain`): the item 16b of the DSP after it by index, where
        // its run opened that one's gate, then the device phase
        let b = Time(ticks(t + 1));
        if other > k && self.agents[1 + other].gate().is_open() {
            let id = AgentId(1 + other as u8);
            match Node::run_agent(self, id, b) {
                RunExit::Limit | RunExit::Yield | RunExit::Gated => {}
                exit => {
                    halt.get_or_insert((id, exit));
                }
            }
        }
        Node::device_phase(self, b);
        Lead::Ran(kept)
    }

    /// The DSPs' part of a lead over both (`mcu-lead.dsps`), the MCU's `led` steps from the current step's top run and
    /// `want` of them to be kept (`kk` its bound): both DSPs through a window apart over those steps
    /// (`crate::dsps_apart`), the C-DSP first and privately, the A-DSP beside it; each DSP's slice of a step comes after
    /// the MCU's, which read nothing either DSP could write. The lead ends at `t`, the first step the window left either
    /// DSP short of: the MCU keeps its slices through `t` and is set back to the top of `t + 1`, then the rest of `t` as
    /// the batch takes it (each DSP's slice not done, the C-DSP first, then the device phase). A window that ran all
    /// `want` steps leaves only the last one's device phase.
    fn lead_both(
        &mut self,
        until_step: u64,
        led: u64,
        want: u64,
        kk: u64,
        halt: &mut Option<(AgentId, RunExit)>,
    ) -> Lead {
        let f = &*self.fab;
        let (s, n0) = (f.cx.steps, f.cx.now);
        let e = n0 + want - 1;
        self.refresh_agents();
        self.fab.ends.bound = End::Lead;
        // the DSPs' writes the MCU can read, kept for a set-back that runs the MCU again (`lead_rerun`)
        self.fab.dsp_writes.clear();
        self.fab.dsp_writes_kept = true;
        let done = self.dsps_apart_to(until_step, Some(e));
        self.fab.dsp_writes_kept = false;
        let st = &mut self.mcu_lead.stats;
        st.both_leads += 1;
        st.both_steps += done;
        let t = n0 + done;
        let (last, kept) = if t > e { (e, want) } else { (t, t - n0 + 1) };
        if kept < led {
            self.lead_set_back(kept);
        }
        self.fab.watch.journal.clear();
        self.lead_window_end();
        self.fab.lead_devices_end();
        self.fab.dsp_writes.clear();
        self.mcu_lead.check = None;
        if kept < want {
            let st = &mut self.mcu_lead.stats;
            st.set_back += 1;
            st.dropped += want - kept;
        }
        self.lead_adapt(kept, want, kk);
        self.mcu_lead.stats.steps += kept;
        // step `last` in progress: where the window left it open, each DSP's slice not done, by index; its end
        let f = &mut *self.fab;
        (f.cx.now, f.cx.steps) = (last, s + (last - n0) + 1);
        let b = Time(ticks(last + 1));
        if t <= e {
            for k in 0..2 {
                if !self.agents[1 + k].gate().is_open() {
                    continue;
                }
                let id = AgentId(1 + k as u8);
                match Node::run_agent(self, id, b) {
                    RunExit::Limit | RunExit::Yield | RunExit::Gated => {}
                    exit => {
                        halt.get_or_insert((id, exit));
                    }
                }
            }
        }
        Node::device_phase(self, b);
        Lead::Ran(kept)
    }

    /// Runs the MCU alone from the current step, `kk` steps at most, with a mark at each step's top; returns the steps
    /// it ran whole and how it stopped. The node's count and clock do not move; the MCU's own count does. Where the
    /// waiting rule holds a loop (`crate::mcu_wait`), it stops before the loop's head, where the DSP's batch takes the
    /// steps with the MCU virtual; each branch it runs goes to the rule's candidates.
    fn lead_mcu(&mut self, kk: u64) -> (u64, Stop) {
        let n0 = self.fab.cx.now;
        let held = self.mcu_wait_on() && self.mcu_wait.holds();
        {
            let (cpu, f, l) = (&*self.cpu, &*self.fab, &mut *self.mcu_lead);
            l.save = cpu.save();
            l.marks.clear();
            l.starts.clear();
            l.counts.clear();
            let c = f.view.counters();
            l.marks
                .push(Tops::one(0, Mark::Core(cpu.mark(), (c.n_reads, c.n_writes, 0))));
        }
        let even = self.lead_even(n0, kk);
        // a counted delay loop looked for at the lead's start, at a known head a translated run ended at (the waiting
        // rule's, the translator's stops) and after an interpreted branch back over at most two instructions
        let closed = self.fab.levers.closed_loops;
        let mut probe = closed;
        // the translator and the lead's steps, where its runs may use it (none runs beside a busy NOR die:
        // `crate::mcu_xlat`)
        #[cfg(mcu_xlat)]
        let mut xl = if self.fab.d.nor.transparent() {
            self.lead_xlat(even)
        } else {
            None
        };
        // a run offered before the next instruction: at the lead's start, at a branch's target, after a run, and after
        // the one instruction a run left to the interpreter
        #[cfg(mcu_xlat)]
        let (mut offer, mut retry) = (true, false);
        // the lines held down while it runs ahead; one that is up stops it before an instruction after which the core
        // would take it
        let lines = self.cpu.irq_lines();
        let (fiq, irq) = (lines.any(FIQ_LINE), lines.any(IRQ_LINE));
        Processor::set_irq_inputs(&mut *self.cpu, IrqInputs::NONE);
        self.fab.watch_lead(true);
        let mut ev0 = self.cpu.events();
        let mut j = 0u64;
        let mut insns = 0u64;
        let stop = 'steps: loop {
            if j == kk {
                break Stop::Bound;
            }
            let last = self.lead_top(even, n0, j + 1);
            while self.cpu.count() < last {
                if held && self.wait_lead_stop() {
                    break 'steps Stop::Refused(3);
                }
                if probe {
                    probe = false;
                    match self.lead_count(even, &mut j, kk, (fiq, irq)) {
                        Counted::No => {}
                        Counted::Exit => {
                            #[cfg(mcu_xlat)]
                            {
                                offer = true;
                            }
                            continue 'steps;
                        }
                        Counted::Bound => break 'steps Stop::Bound,
                    }
                }
                // a translated run to the lead's end, its start marked and the tops it crosses marked by it; none in a
                // step an event met (its end decides)
                #[cfg(mcu_xlat)]
                if offer
                    && let Some((x, even)) = xl.as_mut()
                    && self.cpu.events() == ev0
                {
                    let (cpu, f, l) = (&*self.cpu, &*self.fab, &mut *self.mcu_lead);
                    let c = f.view.counters();
                    l.starts.push(RunStart {
                        mark: cpu.mark(),
                        side: (c.n_reads, c.n_writes, f.watch.journal.len()),
                    });
                    let r = self.xlat_lead_run(x, even.top(kk));
                    let l = &mut *self.mcu_lead;
                    let si = (l.starts.len() - 1) as u32;
                    if let Some(r) = r {
                        retry = r.side;
                        if r.insns != 0 {
                            insns += r.insns;
                            // the tops it came to or past, to the lead's end at most
                            let to = even.whole(self.cpu.count()).min(kk);
                            if to > j {
                                let mark = Mark::Rerun(si, even.top(j + 1));
                                l.marks.push(Tops::run(j + 1, to - j, mark, even.step));
                                j = to;
                            }
                            offer = !r.side;
                            probe = closed && !r.side && x.is_stop(self.cpu.pc(), self.cpu.is_thumb());
                            self.fab.note_code();
                            continue 'steps;
                        }
                    }
                    l.starts.pop();
                }
                let (cpu, f) = (&mut *self.cpu, &mut *self.fab);
                let (pc, width) = (cpu.pc(), if cpu.is_thumb() { 2 } else { 4 });
                f.lead_now = n0 + j;
                cpu.run_step(f);
                insns += 1;
                #[cfg(mcu_xlat)]
                {
                    offer = core::mem::take(&mut retry);
                }
                let cpsr = cpu.cpsr();
                let why = if f.watch.foul {
                    0
                } else if (fiq && cpsr & psr::F == 0) || (irq && cpsr & psr::I == 0) {
                    2
                } else if f.stop.is_some() || f.lines_stale {
                    3
                } else {
                    let now = cpu.pc();
                    if now != pc.wrapping_add(width) {
                        probe = closed && pc.wrapping_sub(now).wrapping_sub(1) < 2 * width;
                        self.mcu_wait.after(pc, now, cpu.is_thumb());
                        #[cfg(mcu_xlat)]
                        {
                            offer = true;
                        }
                    }
                    continue;
                };
                break 'steps Stop::Refused(why);
            }
            // the step's events, once at its end: the step is kept or dropped whole, and every instruction after an event
            // in it is the core's alone, its accesses still watched. A coprocessor write that leaves CP15's and the MMU's
            // registers as the lead's start had them (a cache's or the TLB's operation) moves nothing a set-back puts
            // back: kept.
            let e = self.cpu.events();
            if e != ev0 {
                if (e.exceptions, e.bank_mode, e.waiting, e.bank_writes)
                    == (ev0.exceptions, ev0.bank_mode, ev0.waiting, ev0.bank_writes)
                    && self.cpu.coprocessors_as(&self.mcu_lead.save)
                {
                    ev0 = e;
                    self.mcu_lead.stats.cp_kept += 1;
                } else {
                    let kind = if e.exceptions[1] != ev0.exceptions[1] {
                        0
                    } else if e.exceptions != ev0.exceptions {
                        1
                    } else if e.bank_mode != ev0.bank_mode {
                        2
                    } else if e.waiting != ev0.waiting {
                        4
                    } else if e.bank_writes != ev0.bank_writes {
                        5
                    } else {
                        3
                    };
                    self.mcu_lead.stats.events[kind] += 1;
                    break 'steps Stop::Refused(1);
                }
            }
            // the writes that met translated code, noted now so the DSP may cross this step's end
            self.fab.note_code();
            j += 1;
            let (cpu, f, l) = (&*self.cpu, &*self.fab, &mut *self.mcu_lead);
            let c = f.view.counters();
            l.marks.push(Tops::one(
                j,
                Mark::Core(cpu.mark(), (c.n_reads, c.n_writes, f.watch.journal.len())),
            ));
        };
        #[cfg(mcu_xlat)]
        if let Some((x, _)) = xl {
            self.mcu_xlat = Some(x);
        }
        let f = &mut *self.fab;
        f.watch_lead(false);
        f.note_code();
        // a stop the dropped instruction raised is dropped with it (none stood at the lead's start)
        f.stop = None;
        Processor::set_irq_inputs(&mut *self.cpu, lines);
        let l = &mut *self.mcu_lead;
        l.stats.insns += insns;
        l.stats.tops += j + 1;
        l.stats.marks += l.marks.len() as u64;
        let c = self.fab.view.counters();
        l.end = (c.n_reads, c.n_writes);
        (j, stop)
    }

    /// The window's writes the lead kept counted and forgotten, at its end (`crate::lead_window`).
    fn lead_window_end(&mut self) {
        let w = &mut self.fab.lead_window;
        if !w.writes.is_empty() {
            let st = &mut self.mcu_lead.stats;
            st.window_kept += w.writes.len() as u64;
            st.window_leads += 1;
            st.window_pages += w.pages() as u64;
        }
        w.clear();
        self.fab.lead_window_on = false;
    }

    /// Sets the MCU back to the top of the lead's step `kept`: the core from the save and that step's mark, the MCU view's
    /// counts less what the dropped instructions added, and the journal undone past the mark beneath the DSP's writes
    /// ([`Fab::lead_undo_beneath`]); or, a top inside a translated run, from the run's start, the MCU run again to the top
    /// ([`TikuNode::lead_rerun`]).
    fn lead_set_back(&mut self, kept: u64) {
        #[cfg(mcu_xlat)]
        if let Some((marks, starts)) = self.mcu_lead.check.take() {
            self.lead_set_back_checked(kept, &marks, &starts);
            self.mcu_lead.check = Some((marks, starts));
            return;
        }
        let Some(mark) = mark_of(&self.mcu_lead.marks, kept) else {
            unreachable!("a step kept past the lead's last")
        };
        match mark {
            Mark::Core(m, (r, w, len)) => {
                let (cpu, f, l) = (&mut *self.cpu, &mut *self.fab, &mut *self.mcu_lead);
                cpu.restore(&l.save);
                cpu.set_mark(&m);
                let v = f.view.counters_mut();
                v.n_reads = v.n_reads.wrapping_sub(l.end.0.wrapping_sub(r));
                v.n_writes = v.n_writes.wrapping_sub(l.end.1.wrapping_sub(w));
                l.end = (r, w);
                f.lead_undo_beneath(len);
            }
            Mark::Rerun(si, to) => {
                let s = self.mcu_lead.starts[si as usize];
                self.lead_rerun(s, to);
            }
            Mark::Count(ci, to) => {
                let (cpu, f, l) = (&mut *self.cpu, &mut *self.fab, &mut *self.mcu_lead);
                let (m, (r, w, len)) = l.counts[ci as usize].at(to);
                cpu.restore(&l.save);
                cpu.set_mark(&m);
                let v = f.view.counters_mut();
                v.n_reads = v.n_reads.wrapping_sub(l.end.0.wrapping_sub(r));
                v.n_writes = v.n_writes.wrapping_sub(l.end.1.wrapping_sub(w));
                l.end = (r, w);
                // the window's writes the lead kept after the loop's exit may lie beneath the DSP's (`crate::lead_window`)
                f.lead_undo_beneath(len);
            }
        }
    }

    /// A counted delay loop at the core's pc ([`ArchCountLoop`]) taken in closed form over the lead's steps from step
    /// `j` on (`mcu-lead.closed-loops`), as the waiting rule's stretch takes it (`crate::mcu_wait`): to its exit inside
    /// a step, or to the lead's end at its step `kk`, each step's top it crosses marked where the interpreter would stand
    /// there, the first boundary at or past the top's count ([`Mark::Count`]). Not where a line the lead holds down is
    /// up that the core leaves unmasked (the lead stops after the next instruction), nor in the boot ROM (the waiting
    /// rule's limit too). The loop reads and writes nothing and nothing else runs meanwhile, so no access, event or
    /// interrupt falls in it, and every step it crosses ends as its instructions leave it.
    fn lead_count(&mut self, even: Option<Even>, j: &mut u64, kk: u64, (fiq, irq): (bool, bool)) -> Counted {
        let cpsr = self.cpu.cpsr();
        if (fiq && cpsr & psr::F == 0)
            || (irq && cpsr & psr::I == 0)
            || self.cpu.pc().wrapping_sub(crate::map::ROM_BASE) < crate::build::ROM_BYTES
        {
            return Counted::No;
        }
        let Some(even) = even else { return Counted::No };
        let Some(cl) = self.cpu.count_loop(&mut self.fab) else {
            return Counted::No;
        };
        // the step's writes so far noted, as at its end (the loop's steps write nothing)
        self.fab.note_code();
        let c = self.fab.view.counters();
        let at = CountAt {
            l: cl,
            side: (c.n_reads, c.n_writes, self.fab.watch.journal.len()),
        };
        let (cpu, l) = (&mut *self.cpu, &mut *self.mcu_lead);
        let ci = l.counts.len() as u32;
        l.counts.push(at);
        // the steps that end at the loop's exit or before it are crossed whole, to the lead's end at most
        let (exit, j0) = (cl.mark_after(cl.insns()), *j);
        *j = even.whole(exit.since).clamp(j0, kk);
        if *j > j0 {
            l.marks
                .push(Tops::run(j0 + 1, *j - j0, Mark::Count(ci, even.top(j0 + 1)), even.step));
        }
        let (out, m) = if *j < kk {
            // past its exit inside the next step: that goes on from there
            cpu.set_mark(&exit);
            (Counted::Exit, cl.insns())
        } else {
            let m = cl.boundary(even.top(kk).saturating_sub(cl.base().since));
            cpu.set_mark(&cl.mark_after(m));
            (Counted::Bound, m)
        };
        let st = &mut l.stats;
        st.closed += 1;
        st.closed_steps += *j - j0;
        st.closed_insns += m;
        out
    }

    /// Sets the MCU back to the count `to` through the run start `s`: the core from the save and the start's mark, the
    /// MCU view's counts and the journal as they were there, then the MCU run again to `to` as it ran there. The DSP's
    /// writes the MCU can read, kept during the lead's DSP part, are set aside meanwhile (their old bytes back, newest
    /// first) and put back after it (oldest first): they fall in the DSP's part's last step, after the MCU's part of it,
    /// and none earlier (each is an event). They are set aside before the journal is undone, as they came after the
    /// MCU's writes, and may lie where it wrote into the window (`crate::lead_window`). The window's writes the run makes
    /// again are kept with the step the run left last: the lead ends here, and nothing reads their steps.
    fn lead_rerun(&mut self, s: RunStart, to: u64) {
        let (cpu, f, l) = (&mut *self.cpu, &mut *self.fab, &mut *self.mcu_lead);
        cpu.restore(&l.save);
        cpu.set_mark(&s.mark);
        let v = f.view.counters_mut();
        (v.n_reads, v.n_writes) = (s.side.0, s.side.1);
        let aside = !f.levers.lead_bare;
        if aside {
            f.dsp_writes_set(false);
            l.stats.set_aside += f.dsp_writes.len() as u64;
        }
        f.lead_undo(s.side.2);
        self.lead_run_to(to);
        let f = &mut *self.fab;
        if aside {
            f.dsp_writes_set(true);
        }
        let c = f.view.counters();
        let l = &mut *self.mcu_lead;
        l.end = (c.n_reads, c.n_writes);
        l.stats.reruns += 1;
    }

    /// The MCU from here to the count `to` inside the lead, as its part ran there: translated where it can, its lines
    /// held down, its accesses watched and its writes journaled.
    fn lead_run_to(&mut self, to: u64) {
        let lines = self.cpu.irq_lines();
        Processor::set_irq_inputs(&mut *self.cpu, IrqInputs::NONE);
        self.fab.watch_lead_on();
        let devices = self.fab.lead_devices_pause();
        #[cfg(mcu_xlat)]
        let mut x = if self.fab.levers.lead_xlat {
            self.mcu_xlat.take()
        } else {
            None
        };
        #[cfg(mcu_xlat)]
        let (mut offer, mut retry) = (true, false);
        while self.cpu.count() < to {
            #[cfg(mcu_xlat)]
            if offer
                && let Some(x) = x.as_deref_mut()
                && let Some(r) = self.xlat_lead_run(x, to)
            {
                retry = r.side;
                if r.insns != 0 {
                    offer = !r.side;
                    continue;
                }
            }
            let (cpu, f) = (&mut *self.cpu, &mut *self.fab);
            #[cfg(mcu_xlat)]
            let (pc, width) = (cpu.pc(), if cpu.is_thumb() { 2 } else { 4 });
            cpu.run_step(f);
            #[cfg(mcu_xlat)]
            {
                offer = core::mem::take(&mut retry) || cpu.pc() != pc.wrapping_add(width);
            }
        }
        #[cfg(mcu_xlat)]
        if let Some(x) = x {
            self.mcu_xlat = Some(x);
        }
        let f = &mut *self.fab;
        f.lead_devices_resume(devices);
        f.watch_lead(false);
        f.note_code();
        f.stop = None;
        Processor::set_irq_inputs(&mut *self.cpu, lines);
    }

    /// The lead's `kk` steps from step `n0` on, where each is the same whole number of eighths of the core's cycle
    /// ([`Even::of`]), as on both of the MCU's clocks.
    fn lead_even(&self, n0: u64, kk: u64) -> Option<Even> {
        let c = |n: u64| self.cpu.count_by(Time(ticks(n)));
        Even::of(c(n0), c(n0 + 1), c(n0 + kk), kk)
    }

    /// The count at the top of step `j` of the lead from step `n0` on.
    #[inline]
    fn lead_top(&self, even: Option<Even>, n0: u64, j: u64) -> u64 {
        let by = |n| self.cpu.count_by(Time(ticks(n)));
        match even {
            Some(e) => {
                debug_assert_eq!(e.top(j), by(n0 + j), "an even lead's top");
                e.top(j)
            }
            None => by(n0 + j),
        }
    }

    /// The MCU's translator for a lead of `even` steps (`mcu-lead.xlat`), taken while the lead runs, with them; `None`,
    /// and the lead runs interpreted, with the switch off, no translator, or steps that are not even.
    #[cfg(mcu_xlat)]
    fn lead_xlat(&mut self, even: Option<Even>) -> Option<(alloc::boxed::Box<crate::mcu_xlat::McuXlat>, Even)> {
        if !self.fab.levers.lead_xlat {
            return None;
        }
        let even = even?;
        Some((self.mcu_xlat.take()?, even))
    }

    /// The lockstep over leads (the MCU's translator checking, `mcu-lead.xlat` on): a lead's MCU part `ran` that ran
    /// translated blocks is set back to its start and run again interpreted, and the two compared: how they ended, the
    /// mark at each top both took from the core, the core at the end, the bytes either wrote. The interpreter's run and
    /// its marks stand; the translated run's marks and starts are kept, so a set-back runs the MCU again from a start as
    /// the translated lead would and is compared with the interpreted run's mark (`lead_set_back_checked`).
    #[cfg(mcu_xlat)]
    fn lead_check(&mut self, ran: (u64, Stop), kk: u64) -> (u64, Stop) {
        if self.mcu_xlat_mode() != crate::mcu_xlat::McuXlatMode::Check
            || !self.fab.levers.lead_xlat
            || (self.mcu_lead.starts.is_empty() && self.mcu_lead.counts.is_empty())
        {
            return ran;
        }
        let l = &mut *self.mcu_lead;
        let (marks, starts) = (core::mem::take(&mut l.marks), core::mem::take(&mut l.starts));
        let counts = core::mem::take(&mut l.counts);
        let core = (self.cpu.save(), self.cpu.mark());
        let (wrote, devices) = (self.lead_bytes(), self.fab.lead_devices.kept.clone());
        // back to the lead's start (its first mark is the core's) and the MCU's part again, interpreted
        self.mcu_lead.marks = alloc::vec![marks[0]];
        self.lead_set_back(0);
        // the interpreter's run takes no loop in closed form: the closed forms' marks are checked against its own
        self.fab.levers.lead_xlat = false;
        let closed = core::mem::replace(&mut self.fab.levers.closed_loops, false);
        let again = self.lead_mcu(kk);
        self.fab.levers.closed_loops = closed;
        self.fab.levers.lead_xlat = true;
        let mut d = String::new();
        if again != ran {
            d.push_str(&format!(" ended {ran:?}/{again:?}"));
        }
        let l = &*self.mcu_lead;
        let both = (0..).map_while(|i| Some((i, mark_of(&marks, i)?, mark_of(&l.marks, i)?)));
        for (i, ours, theirs) in both {
            let ours = mark_core(&ours, &counts);
            if ours.is_some() && ours != mark_core(&theirs, &l.counts) {
                d.push_str(&format!(" the mark of step {i}: {ours:x?}/{theirs:x?}"));
                break;
            }
        }
        if core != (self.cpu.save(), self.cpu.mark()) {
            d.push_str(" the core at the end");
        }
        if self.lead_bytes_differ(&wrote) {
            d.push_str(" the bytes written");
        }
        if devices != self.fab.lead_devices.kept {
            d.push_str(" the device accesses");
        }
        self.lead_checked("the MCU's part", &d);
        self.mcu_lead.check = Some((marks, starts));
        again
    }

    /// A set-back to step `i` in a check: the interpreted run's mark sets the MCU back (the reference), then the
    /// translated run's way, from its run's start and run again where its mark is one (`Mark::Rerun`), and the two
    /// compared: the core, the view's counts, the journal's length and the bytes the MCU wrote from the start on and the
    /// DSP's set aside. The translated way's result stands.
    #[cfg(mcu_xlat)]
    fn lead_set_back_checked(&mut self, i: u64, marks: &[Tops], starts: &[RunStart]) {
        let Some(Mark::Core(m, (r, w, len))) = mark_of(&self.mcu_lead.marks, i) else {
            return;
        };
        {
            let (cpu, f, l) = (&mut *self.cpu, &mut *self.fab, &mut *self.mcu_lead);
            cpu.restore(&l.save);
            cpu.set_mark(&m);
            let v = f.view.counters_mut();
            v.n_reads = v.n_reads.wrapping_sub(l.end.0.wrapping_sub(r));
            v.n_writes = v.n_writes.wrapping_sub(l.end.1.wrapping_sub(w));
            l.end = (r, w);
            f.lead_undo_beneath(len);
        }
        let Some(Mark::Rerun(si, to)) = mark_of(marks, i) else {
            return;
        };
        let s = starts[si as usize];
        let places = self.lead_places(s.side.2);
        let reference = self.lead_now(&places);
        self.lead_rerun(s, to);
        let rerun = self.lead_now(&places);
        let d = if reference == rerun {
            String::new()
        } else {
            format!(" interpreted/run again: {reference:x?}/{rerun:x?}")
        };
        self.lead_checked("a set-back run again", &d);
    }

    /// The places the lead's journal holds from entry `from` on and the DSP's writes kept, by store, offset and width.
    #[cfg(mcu_xlat)]
    fn lead_places(&self, from: usize) -> Vec<(StoreId, u32, u8)> {
        let f = &*self.fab;
        let mut out: Vec<(StoreId, u32, u8)> = f.watch.journal[from.min(f.watch.journal.len())..]
            .iter()
            .map(|u| (u.store, u.off, u.n))
            .collect();
        out.extend(f.dsp_writes.iter().map(|w| (f.ids.sdram, w.0, 2)));
        out
    }

    /// The core, the MCU view's counts, the journal's length and the bytes at `places`, now.
    #[cfg(mcu_xlat)]
    #[allow(clippy::type_complexity, reason = "a check's snapshot, compared whole")]
    fn lead_now(&self, places: &[(StoreId, u32, u8)]) -> (ArchSave, ArchMark, (u64, u64), usize, Vec<Vec<u8>>) {
        let f = &*self.fab;
        let c = f.view.counters();
        let bytes = places
            .iter()
            .map(|&(s, o, n)| {
                f.stores
                    .bytes(s)
                    .get(o as usize..o as usize + usize::from(n))
                    .map_or_else(Vec::new, <[u8]>::to_vec)
            })
            .collect();
        (
            self.cpu.save(),
            self.cpu.mark(),
            (c.n_reads, c.n_writes),
            f.watch.journal.len(),
            bytes,
        )
    }

    /// A check counted, `d` its differences (none: empty), the first ones kept with `what` was checked.
    #[cfg(mcu_xlat)]
    fn lead_checked(&mut self, what: &str, d: &str) {
        let st = &mut self.mcu_lead.stats;
        st.checks.0 += 1;
        if !d.is_empty() {
            st.checks.1 += 1;
            if self.mcu_lead.first.len() < 16 {
                let step = self.fab.cx.steps;
                self.mcu_lead
                    .first
                    .push(format!("{what} at step {step}, translated/interpreted:{d}"));
            }
        }
    }

    /// The places the lead's journal holds and their bytes now (an entry for a device access holds none).
    #[cfg(mcu_xlat)]
    fn lead_bytes(&self) -> Vec<(StoreId, u32, u8, Vec<u8>)> {
        let f = &*self.fab;
        f.watch
            .journal
            .iter()
            .filter(|u| u.n != 0)
            .map(|u| {
                let at = u.off as usize..u.off as usize + usize::from(u.n);
                let b = f.stores.bytes(u.store).get(at).map_or_else(Vec::new, <[u8]>::to_vec);
                (u.store, u.off, u.n, b)
            })
            .collect()
    }

    /// Whether the bytes another run of the lead's MCU part left differ from these (`wrote`, as [`lead_bytes`] took
    /// them): at the places that run wrote, and where only this one wrote, from what was there before it.
    #[cfg(mcu_xlat)]
    fn lead_bytes_differ(&self, wrote: &[(StoreId, u32, u8, Vec<u8>)]) -> bool {
        let f = &*self.fab;
        let at = |s: StoreId, o: u32, n: u8| {
            f.stores
                .bytes(s)
                .get(o as usize..o as usize + usize::from(n))
                .map(<[u8]>::to_vec)
        };
        let theirs = |u: &Undo| !wrote.iter().any(|w| (w.0, w.1) == (u.store, u.off));
        wrote.iter().any(|(s, o, n, b)| at(*s, *o, *n).as_ref() != Some(b))
            || f.watch
                .journal
                .iter()
                .filter(|u| theirs(u))
                .any(|u| at(u.store, u.off, u.n).as_deref() != Some(&u.old[..usize::from(u.n)]))
    }

    /// Sets the cap from what the DSP's part used: twice the steps kept when it ended early (at least [`LEAD_MIN`]),
    /// doubled when the MCU's part ran to the cap and all of it was kept.
    fn lead_adapt(&mut self, kept: u64, led: u64, kk: u64) {
        let l = &mut *self.mcu_lead;
        if kept < led {
            l.cap = (kept * 2).clamp(LEAD_MIN, LEAD_MAX);
        } else if led == kk && kk == l.cap {
            l.cap = (l.cap * 2).min(LEAD_MAX);
        }
    }
}

impl Fab {
    /// Whether the end of the step in progress has nothing to do: nothing touched, no device due at it, no line or DSP
    /// input marked stale, nothing printed, no abort, no stop.
    fn step_quiet(&self) -> bool {
        let fx = &self.cx.fx;
        !(fx.touched()
            || self.cx.now.saturating_add(1) >= self.quiet_until
            || self.lines_stale
            || self.levers.dsp_stale
            || fx.has_diags()
            || fx.pending_abort().is_some()
            || !self.d.lines.is_empty()
            || self.stop.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::{Even, Mark, Tops, mark_of};

    /// The mark at each step's top out of marks for runs of steps: a step's own, or its run's or loop's at its count,
    /// the first and the last of each among them; none past the last step.
    #[test]
    fn each_step_s_top_is_found_in_its_run_s_mark() {
        let even = Even { c0: 1_000, step: 38 };
        let marks = [
            Tops::one(0, Mark::Rerun(9, 7)),
            Tops::run(1, 3, Mark::Rerun(0, even.top(1)), even.step),
            Tops::one(4, Mark::Count(5, 11)),
            Tops::run(5, 2, Mark::Count(1, even.top(5)), even.step),
        ];
        let want = [
            Mark::Rerun(9, 7),
            Mark::Rerun(0, 1_038),
            Mark::Rerun(0, 1_076),
            Mark::Rerun(0, 1_114),
            Mark::Count(5, 11),
            Mark::Count(1, 1_190),
            Mark::Count(1, 1_228),
        ];
        for (j, m) in (0..).zip(want) {
            assert_eq!(mark_of(&marks, j), Some(m), "step {j}");
        }
        assert_eq!(mark_of(&marks, 7), None);
        assert_eq!(mark_of(&[], 0), None);
    }

    /// The steps a count has passed whole: one that stands at a top has, an eighth before it hasn't.
    #[test]
    fn a_step_is_whole_at_its_end_s_count() {
        let even = Even { c0: 1_000, step: 38 };
        let whole = [999, 1_000, 1_037, 1_038, 1_075, 1_076].map(|at| even.whole(at));
        assert_eq!(whole, [0, 0, 0, 1, 1, 2]);
    }

    /// Steps are even where the last one's end lies as many of the first one's counts on as there are steps: 4 of 38 are,
    /// and 4 of 38.4, whose first is 38 too, are not; nor are steps that take no count at all.
    #[test]
    fn steps_are_even_where_the_last_one_s_end_says_so() {
        let of = |c1, end| Even::of(1_000, c1, end, 4).map(|e| (e.c0, e.step));
        assert_eq!(of(1_038, 1_152), Some((1_000, 38)));
        assert_eq!(of(1_038, 1_153), None);
        assert_eq!(of(1_000, 1_000), None);
    }
}
