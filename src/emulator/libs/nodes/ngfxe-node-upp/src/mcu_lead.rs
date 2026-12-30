// SPDX-License-Identifier: MPL-2.0

//! The MCU lead (`docs/architecture/machine.md#where-it-lives`): LLE mode's interleaved batch (`crate::plain`) runs the
//! MCU alone over a pure stretch of steps, whose instructions reach nothing the DSP or a device sees and read nothing
//! they write, then runs the DSP through the same steps at once, with run-ahead and its translated code.
//!
//! Interleaved one step at a time, the DSP runs 3–5 instructions a step, interpreted, and these runs are the search's
//! and the boot's largest cost. Most MCU steps outside waiting loops are pure \[C: the search's non-virtual steps
//! 97.8 % pure, the boot's 96.5 %\].
//!
//! Over steps `s..=e` where every MCU instruction is pure and no device phase falls, neither processor sees what the
//! other did, so the MCU's instructions first and the DSP's parts after give the interleaved result step for step. If
//! the DSP's part ends early, at the step `t` of its first event (an I/O access, a shared store's write) or its `IDLE`,
//! `t`'s end may run a device phase the MCU's next instruction must see. The MCU is then set back to where its
//! instruction of step `t` left it, from a mark taken after each instruction (`ngfxe_cpu_arm::mgba::LeadMark`), never
//! by running anything again.
//!
//! While the lead runs (`LeadWatch`), these are refused before they act, and the instruction is not kept: an MCU access
//! of a device, a read of a store another master shares (the API RAM), a write outside the MCU's own plain memory, a
//! device's or shared fetch window, a tripwire's first execution. Nor is an instruction kept that took an exception
//! (`Arm7tdmi::lead_events`), moved the I or F bit while interrupts are delivered, latched a prefetch abort, entered
//! the boot ROM or wrote a watched store. The lead also stops before a step that is not plain, at an instruction the
//! poll detector has not seen (`PollDet::counts_only`), and where the waiting loop would act (`McuWait::lead_stop`).
//! The MCU's writes to its own memory are journaled (`Undo`) and put back when it is set back past them.
//!
//! A bank of the DSP's RAM the MCU holds (`crate::fabric`'s `held`) is read in a lead as the MCU's own memory, though the
//! DSP can write there. That write is an event and touches its step `t`, so it ends the DSP's part, and the lead, in
//! that step. The MCU's reads up to step `t` came before it, as they do interleaved. Its instructions of the steps
//! after `t` may have read the bank as it was before the write: none of them is kept. The MCU is set back to where its
//! instruction of step `t` left it and runs those steps again over what the DSP wrote. The same holds where the DSP
//! takes the bank (a port's write). No other master or device writes a bank inside a lead, which holds no device phase.
//! A write of the MCU's to a bank still ends its lead: the DSP could read it too early.
//!
//! A lead starts at the top of an interleaved step whose DSP runs, when `lead_calm` holds, and covers at most the
//! steps to the next device phase's due, the batch's bound, the NOR die's next edge and an adaptive cap (`lead_adapt`).
//!
//! While the die programs, erases or is suspended, its driver runs in the MCU's RAM and reads the die's status until the
//! work is done. Up to the die's next edge its answers move by commands alone, but for the toggle bits its reads move
//! (`ngfxe_part_mem::nor::Nor::poll_key`), and the DSP reads the array beside the device, never the status. So a lead
//! starts beside the busy die too and keeps the MCU's reads of it (`Fab::lead_chip`): the toggle bits and the reads'
//! counts are put back at a set-back past them, and the poll detector is told of the reads kept at the lead's end. A
//! command is a write to a device and ends the lead, refused. Where that edge is no further than the longest lead, leads
//! hold the whole wait (`UppNode::lead_holds_the_wait`): no waiting loop is recorded there, and none ends a lead.
//!
//! Not state: the marks, the journal and the counts are this process's, and every lead leaves the MCU where the steps
//! it passed leave it, before the step's end. The switch is `UppNode::set_mcu_lead` (on as built).

use alloc::vec::Vec;

use ngfxe_cpu_arm::StepResult;
use ngfxe_cpu_arm::mgba::{Binding, LeadMark};
use ngfxe_emu_bus::kind;
use ngfxe_emu_core::{Access, AccessKind, AgentId, Origin, RunExit, StepNode, StoreId, Time, Width};
use ngfxe_emu_instruments::polldet::PollRead;
use ngfxe_emu_instruments::probe::Probe;
use ngfxe_part_mem::nor::ReadMark;

use crate::devs::id;
use crate::fabric::{Fab, Moved, in_rom};
use crate::node::{UppNode, ticks};

/// The longest lead, in steps.
pub(crate) const LEAD_MAX: u64 = 512;
/// The shortest lead worth taking, and the least the cap falls to.
pub(crate) const LEAD_MIN: u64 = 8;

/// A write the lead made: the store, the offset, the width, the bytes it replaced.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Undo {
    store: StoreId,
    off: u32,
    n: u8,
    old: [u8; 4],
}

/// A read of the busy NOR die a lead made: what it moved, as it was before it, and the read as the poll detector is told
/// of it.
#[derive(Copy, Clone, Debug)]
struct ChipRead {
    before: ReadMark,
    read: PollRead,
}

/// The fabric's part of the lead, on while the MCU runs ahead. Not state.
#[derive(Clone, Debug, Default)]
pub(crate) struct LeadWatch {
    /// The lead runs: the MCU's impure accesses are refused.
    pub(crate) on: bool,
    /// An impure access was refused.
    pub(crate) foul: bool,
    /// The bytes the lead's writes replaced, oldest first.
    pub(crate) journal: Vec<Undo>,
    /// The NOR die is busy past the lead's end, and the MCU's reads of it are kept.
    busy: bool,
    /// Those reads, oldest first.
    chip: Vec<ChipRead>,
    /// The last region found readable: its base and size (a cache).
    rd: Option<(u32, u32)>,
    /// The last region found writable plain memory: its base and size, its backing's store and the offset of its base.
    wr: Option<(u32, u32, StoreId, u32)>,
}

impl LeadWatch {
    /// Starts a lead, `busy` beside the busy NOR die, forgetting the caches (the view may have changed since).
    pub(crate) fn begin(&mut self, busy: bool) {
        self.on = true;
        self.foul = false;
        self.journal.clear();
        self.busy = busy;
        self.chip.clear();
        self.rd = None;
        self.wr = None;
    }
}

impl Fab {
    /// The lead's plain read of `pa`: `true` unless the region is one another master shares (`notify`: the API RAM) or
    /// a device's, which fouls the lead; a bank the MCU holds, behind the banks' window, is neither. The view's own
    /// shortcut refuses the rest (aliases, the unmapped).
    #[inline(always)]
    pub(crate) fn lead_read_ok(&mut self, pa: u32) -> bool {
        if let Some((b, n)) = self.lead.rd
            && pa.wrapping_sub(b) < n
        {
            return true;
        }
        self.lead_read_slow(pa)
    }

    #[cold]
    #[inline(never)]
    fn lead_read_slow(&mut self, pa: u32) -> bool {
        let r = self.view.region_at(pa).and_then(|i| self.view.region(i));
        match r {
            Some(r) if !r.notify && r.kind != kind::MMIO => {
                self.lead.rd = Some((r.base, r.size));
                true
            }
            // the full path keeps it (`Fab::lead_chip`)
            Some(r) if self.lead.busy && r.kind == kind::MMIO && r.dev == Some(id::NOR) => true,
            // not kept in the cache: the window shows banks the DSP holds beside it
            Some(_) if self.held_banks().is_some() && self.held_at(pa).is_some() => true,
            Some(_) => {
                self.lead.foul = true;
                false
            }
            // the view's shortcut declines it: the full path refuses it
            None => true,
        }
    }

    /// The lead's plain write of `value` (`w` wide) at `pa`, through the view's shortcut with the old bytes journaled,
    /// when the region is the MCU's own plain memory (`View::write_plain`: no device, no `notify`, writable, no alias,
    /// backed). Otherwise `false`, nothing done, and the full path refuses it.
    #[inline(always)]
    pub(crate) fn lead_write(&mut self, pa: u32, w: Width, value: u32) -> bool {
        let n = w.bytes();
        let a = pa & !(u32::from(n) - 1);
        let hit = match self.lead.wr {
            Some((b, size, store, off)) if a.wrapping_sub(b) < size && a.wrapping_sub(b) + u32::from(n) <= size => {
                Some((store, off.wrapping_add(a.wrapping_sub(b))))
            }
            _ => self.lead_write_slow(a, n),
        };
        let Some((store, off)) = hit else { return false };
        let at = off as usize;
        let Some(now) = self.stores.bytes(store).get(at..at + usize::from(n)) else {
            return false;
        };
        let mut old = [0u8; 4];
        old[..usize::from(n)].copy_from_slice(now);
        if !(self.plain_store() && self.view.write_plain(&mut self.stores, pa, w, value)) {
            return false;
        }
        self.lead.journal.push(Undo { store, off, n, old });
        true
    }

    #[cold]
    #[inline(never)]
    fn lead_write_slow(&mut self, a: u32, n: u8) -> Option<(StoreId, u32)> {
        let r = self.view.region(self.view.region_at(a)?)?;
        let plain = r.kind != kind::MMIO
            && r.kind != kind::UNMAPPED
            && r.dev.is_none()
            && r.writable
            && r.alias_delta == 0
            && !r.notify;
        let b = r.backing?;
        if !plain || a.wrapping_sub(r.base) + u32::from(n) > r.size {
            return None;
        }
        self.lead.wr = Some((r.base, r.size, b.store, b.offset));
        Some((b.store, b.offset.wrapping_add(a.wrapping_sub(r.base))))
    }

    /// The lead's read of `w` at `pa` through the full path, `ctx` its origin: made and kept where the NOR die answers it
    /// and is busy past the lead's end. `None` for any other access, and where a probe looks at such reads or the poll
    /// detector may have a line to say, which belongs to the read's own step.
    #[inline(never)]
    pub(crate) fn lead_chip(&mut self, pa: u32, w: Width, ctx: &Origin) -> Option<u32> {
        if !self.lead.busy {
            return None;
        }
        let r = self.view.region(self.view.region_at(pa)?)?;
        let n = u32::try_from(self.lead.chip.len()).ok()?.saturating_add(1);
        if r.kind != kind::MMIO
            || r.dev != Some(id::NOR)
            || !r.accepts(w)
            || self.obs.probe.get().is_some_and(Probe::wants_mmio)
            || !self.obs.poll.read_may_wait(ctx.pc, pa, n)
        {
            return None;
        }
        let a = Access::new(
            &self.cpu_ac(ctx),
            self.view.space(),
            pa.wrapping_sub(r.base),
            w,
            AccessKind::Read,
        );
        let before = self.d.nor.read_mark();
        // the lead's start is the read's time: the die answers the same at any before its next edge
        let value = self.d.nor.read(&a, &self.stores, &mut self.cx.fx) & w.value_mask();
        self.view.counters_mut().n_reads += 1;
        self.lead.chip.push(ChipRead {
            before,
            read: PollRead {
                pc: ctx.pc,
                addr: pa,
                value,
                size: w.bytes(),
            },
        });
        Some(value)
    }

    /// Takes back the lead's reads of the die down to `len`.
    fn lead_chip_undo(&mut self, len: usize) {
        if let Some(r) = self.lead.chip.get(len) {
            let before = r.before;
            self.d.nor.take_back(&before);
            self.lead.chip.truncate(len);
        }
    }

    /// The lead's reads of the die as its steps leave them: the poll detector told, and counted as the quiet reads they
    /// are. Returns how many.
    fn lead_chip_end(&mut self) -> u64 {
        let n = self.lead.chip.len() as u64;
        for i in 0..self.lead.chip.len() {
            let r = self.lead.chip[i].read;
            // it says nothing, by the check before the read was made
            self.obs.poll.read(&mut self.cx.fx, r.pc, r.addr, r.value, r.size, 0);
        }
        self.lead.chip.clear();
        self.mcu_quiet_reads += n;
        n
    }

    /// Puts the journal back down to `len` entries, newest first.
    fn lead_undo(&mut self, len: usize) {
        while self.lead.journal.len() > len {
            let Some(u) = self.lead.journal.pop() else { break };
            let at = u.off as usize;
            if let Some(dst) = self.stores.bytes_mut(u.store).get_mut(at..at + usize::from(u.n)) {
                dst.copy_from_slice(&u.old[..usize::from(u.n)]);
            }
        }
    }
}

/// What the lead did (this process's work, not state).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct McuLeadStats {
    /// Leads taken.
    pub leads: u64,
    /// MCU instructions run in them (those set back included).
    pub insns: u64,
    /// Instructions kept: the steps the leads covered.
    pub steps: u64,
    /// Leads ended by an instruction not kept (an impure access refused, an exception, …).
    pub impure: u64,
    /// Leads ended by their bound (the device phase's due, the batch's bound, the cap).
    pub bound: u64,
    /// Leads ended before a step they could not take (a landmark, a new poll block, a waiting loop's head, …).
    pub stopped: u64,
    /// Leads none of whose instructions could be kept.
    pub empty: u64,
    /// The DSP's runs in leads.
    pub runs: u64,
    /// Leads whose MCU was set back before their last step (the DSP's part ended early).
    pub set_back: u64,
    /// Instructions those set-backs dropped.
    pub dropped: u64,
    /// Leads beside the busy NOR die.
    pub busy: u64,
    /// The steps they covered.
    pub busy_steps: u64,
    /// The MCU's reads of the die kept in them.
    pub chip_reads: u64,
}

/// The MCU lead. Not state.
#[derive(Clone, Debug)]
pub(crate) struct McuLead {
    /// The binding at the lead's start.
    start: Binding,
    /// The marks: `marks[0]` the core at the lead's start, `marks[i]` after its `i`-th instruction.
    marks: Vec<LeadMark>,
    /// Beside each mark: the MCU view's reads and writes, the journal's length, the reads of the die kept.
    side: Vec<(u64, u64, usize, usize)>,
    /// The poll detector at the start: its blocks seen, asleep.
    poll: (u64, bool),
    /// The view's reads and writes when the MCU stopped.
    end: (u64, u64),
    /// The longest lead (adaptive).
    cap: u64,
    /// A lead may start beside the busy NOR die ([`UppNode::set_mcu_lead_busy_chip`]).
    busy_chip: bool,
    /// The counts.
    pub stats: McuLeadStats,
}

impl Default for McuLead {
    fn default() -> Self {
        Self {
            start: Binding::default(),
            marks: Vec::new(),
            side: Vec::new(),
            poll: (0, false),
            end: (0, 0),
            cap: 64,
            busy_chip: true,
            stats: McuLeadStats::default(),
        }
    }
}

/// How the MCU's run alone ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Stop {
    /// Its last instruction was not kept.
    Impure,
    /// At the lead's bound.
    Bound,
    /// Before a step it could not take.
    Before,
}

/// What a lead left the batch to do.
pub(crate) enum Lead {
    /// No lead: the batch runs the step as usual.
    No,
    /// The batch goes on from the next step's top.
    Continue,
    /// The batch ends after the lead's last step (its tail with it, when `true`).
    End(bool),
}

impl UppNode {
    /// Turns LLE mode's MCU lead on (as built) or off (`crate::mcu_lead`). Off, the interleaved batch runs the MCU and
    /// the DSP one step at a time outside the waiting loop's virtual MCU. A run-time switch, not state: the state at
    /// every step's top is the same either way.
    pub fn set_mcu_lead(&mut self, on: bool) {
        self.mcu_lead_on = on;
    }

    /// Lets the MCU lead start beside the busy NOR die (as built), or not. A run-time switch, not state.
    pub fn set_mcu_lead_busy_chip(&mut self, on: bool) {
        self.mcu_lead.busy_chip = on;
    }

    /// Turns the MCU's decoded block cache on or off (`ngfxe_cpu_arm::mgba::blocks`; off as built), only where every
    /// write to the MCU's code reaches the core (LLE mode's one fabric, `CodeReach::ok`). A run-time switch, not
    /// state.
    pub fn set_mcu_blocks(&mut self, on: bool) {
        let ok = !self.fab.code.ok.is_empty();
        self.cpu.set_blocks(on && ok);
    }

    /// What the MCU's decoded block cache did since the node was built. Not state.
    #[must_use]
    pub fn mcu_block_stats(&self) -> ngfxe_cpu_arm::mgba::blocks::BlockStats {
        self.cpu.block_stats()
    }

    /// What the MCU's code pages saw since the node was built. Not state.
    #[must_use]
    pub fn mcu_code_stats(&self) -> ngfxe_cpu_arm::mgba::code::CodeStats {
        self.cpu.code_stats()
    }

    /// What the MCU lead did since the node was built. Not state.
    #[must_use]
    pub fn mcu_lead_stats(&self) -> McuLeadStats {
        self.mcu_lead.stats
    }

    /// Whether a lead may start at this step's top (the in-line part): its DSP runs.
    #[inline(always)]
    pub(crate) fn lead_may(&mut self) -> bool {
        self.agents[1].domain.gate.is_open()
    }

    /// A lead from the current step's top, within the batch's bound `until_step`; the caller has made the step's top
    /// checks. `n` counts the steps, `halt` takes the DSP's stop, `wd0` is the watchdog's starvation count at the
    /// batch's start.
    pub(crate) fn mcu_lead_step<const WAIT: bool>(
        &mut self,
        until_step: u64,
        wd0: u64,
        events: &[u16],
        n: &mut u64,
        halt: &mut Option<(AgentId, RunExit)>,
    ) -> Lead {
        let busy = !self.fab.d.nor.transparent() || self.fab.nor_busy();
        if (busy && !self.lead_beside_busy_chip())
            || !self.lead_calm(events, busy)
            || (WAIT && self.mcu_wait.recording())
        {
            return Lead::No;
        }
        let f = &*self.fab;
        let (s, now) = (f.cx.steps, f.cx.now);
        // the steps s..s+k-1: no device phase due at the end of any but the last, below the batch's bound, the die
        // steady through them
        let edge = f.d.nor.nor.next_edge(now).map_or(u64::MAX, |e| e.saturating_sub(now));
        let k = until_step
            .saturating_sub(s)
            .min(f.st.quiet_until.saturating_sub(now))
            .min(edge)
            .min(self.mcu_lead.cap);
        if k < LEAD_MIN {
            return Lead::No;
        }
        let through = busy && edge <= LEAD_MAX;
        let (led, stop) = self.lead_mcu::<WAIT>(k, busy, through);
        let st = &mut self.mcu_lead.stats;
        st.leads += 1;
        match stop {
            Stop::Impure => st.impure += 1,
            Stop::Bound => st.bound += 1,
            Stop::Before => st.stopped += 1,
        }
        if led == 0 {
            st.empty += 1;
            self.lead_set_back(s, 0);
            return Lead::No;
        }
        // the DSP's part of the steps s..=e
        let e = s + led - 1;
        let mut t;
        loop {
            let cur = self.fab.cx.steps;
            if self.agents[1].domain.gate.is_open() {
                self.fab.cx.steps = cur + 1;
                let b = self.step_boundary();
                let h = Time(b.0.saturating_add(ticks(e - cur)));
                let crossed = self.run_lle_ahead(b, h, crate::census::RunWhy::McuLead, halt);
                self.mcu_lead.stats.runs += 1;
                *n += crossed;
                t = cur + crossed;
            } else {
                // the DSP gated: only the count and the clock move in these steps (no device phase due before e's
                // end, nothing touched), but the repeated-NOP wait's gate may fall due sooner (`crate::lle`): go up to
                // the step whose end holds it, as `crate::mcu_wait`'s gated steps do
                let f = &mut *self.fab;
                let d = (e - cur).min(f.st.quiet_until.saturating_sub(f.cx.now.saturating_add(1)));
                f.cx.steps = cur + d + 1;
                f.cx.now = f.cx.now.wrapping_add(d);
                *n += d;
                t = cur + d;
            }
            if t == e {
                break;
            }
            // the DSP's part ended early (its idle, a cut with nothing touched): a step whose end has nothing to do
            // just moves the count and the clock, and the DSP goes on; one with work is the lead's last
            let f = &*self.fab;
            let quiet = !(f.cx.fx.touched()
                || f.cx.now.wrapping_add(1) >= f.st.quiet_until
                || halt.is_some()
                || f.cx.fx.pending_abort().is_some()
                || f.cx.fx.has_diags()
                || !f.d.lines.is_empty());
            if !quiet {
                break;
            }
            let f = &mut *self.fab;
            f.cx.now = f.cx.now.wrapping_add(1);
            *n += 1;
        }
        // the MCU where its instruction of step t left it, and the lead's cap from what the DSP used
        let kept = t - s + 1;
        if kept < led || stop == Stop::Impure {
            self.lead_set_back(s, kept);
        }
        if busy {
            let n = self.fab.lead_chip_end();
            let st = &mut self.mcu_lead.stats;
            st.busy += 1;
            st.busy_steps += kept;
            st.chip_reads += n;
        }
        if kept < led {
            let st = &mut self.mcu_lead.stats;
            st.set_back += 1;
            st.dropped += led - kept;
        }
        self.lead_adapt(kept, led, k);
        self.mcu_lead.stats.steps += kept;
        self.cpu.set_steps(self.fab.cx.steps);
        // the step t's end, as in the interleaved batch (`crate::plain`)
        let f = &mut *self.fab;
        f.cx.now = f.cx.now.wrapping_add(1);
        let moved = f.cx.fx.touched() || f.cx.now >= f.st.quiet_until;
        let mut by = Moved::Any;
        if moved {
            by = f.device_phase(false);
            if WAIT {
                self.mcu_wait.external();
            }
        }
        *n += 1;
        let f = &*self.fab;
        if f.tail_due(moved, wd0, true) || in_rom(self.cpu.exec_pc()) {
            return Lead::End(true);
        }
        if f.cx.fx.has_diags() || !f.d.lines.is_empty() {
            return Lead::End(false);
        }
        if moved {
            self.refresh_after(by);
        }
        if halt.is_some() {
            return Lead::End(false);
        }
        Lead::Continue
    }

    /// Whether a lead may start while the NOR die is out of its array: its answers move by its reads and its next edge
    /// alone, and those reads are quiet (`crate::quiet`).
    fn lead_beside_busy_chip(&self) -> bool {
        let f = &*self.fab;
        let die = &f.d.nor.nor;
        self.mcu_lead.busy_chip
            && f.quiet_ports
            && !matches!(f.d.dsp, crate::slot::DspSlot::Shadow(_))
            && die.poll_key().is_some()
            && die.next_edge(f.cx.now).is_none_or(|e| e > f.cx.now)
    }

    /// Whether leads hold the wait for the busy NOR die up to its next edge, so that no waiting loop is to be recorded in
    /// it (one whose recording is under way goes on).
    pub(crate) fn lead_holds_the_wait(&self) -> bool {
        let f = &*self.fab;
        f.d.nor
            .nor
            .next_edge(f.cx.now)
            .is_some_and(|e| e.saturating_sub(f.cx.now) <= LEAD_MAX)
            && self.lead_beside_busy_chip()
            && !self.mcu_wait.recording()
    }

    /// Whether a lead may start, `busy` beside the busy NOR die: run-ahead is on, nothing observes the DSP,
    /// `mcu_may_run_alone` holds, the fetch window is plain memory no other master writes, and no event point holds.
    fn lead_calm(&mut self, events: &[u16], busy: bool) -> bool {
        if !self.run_ahead || self.lle.as_deref().is_some_and(|a| a.observer.is_some()) {
            return false;
        }
        // the lines read by the cache's own reader, as the next step's delivery reads them
        if self.mcu_may_run_alone(busy, Fab::lines).is_err() {
            return false;
        }
        let own = self
            .cpu
            .fetch_region()
            .and_then(|r| self.fab.view.region(r.id as u8))
            .is_some_and(|r| r.kind != kind::MMIO && !r.notify);
        own && !events.iter().any(|&e| StepNode::event_now(&*self, e))
    }

    /// Whether the MCU may run on its own from this step's top: `Err` with the first reason it may not, as an index
    /// into `crate::mcu_xlat`'s `NO` (2 [`Fab::nothing_waits`] fails, 3 the die is out of its array and not `busy`, a
    /// caller that sees to it, 4 an interrupt
    /// line is up and unmasked, 5 the I-bit observer's last look is not the I bit as it stands, 6 a prefetch abort is
    /// latched or an injection due). `lines` reads the lines: [`Fab::lines`], or one that leaves the cache as it is
    /// (the lockstep's look at a hop).
    #[inline(always)]
    pub(crate) fn mcu_may_run_alone(
        &mut self,
        busy: bool,
        lines: impl FnOnce(&mut Fab) -> (bool, bool),
    ) -> Result<(), usize> {
        let f = &mut *self.fab;
        if !f.nothing_waits() {
            return Err(2);
        }
        if !busy && (!f.d.nor.transparent() || f.nor_busy()) {
            return Err(3);
        }
        let (irq, fiq) = lines(f);
        let cpsr = self.cpu.cpsr();
        if f.sw.irq_deliver {
            if (irq && cpsr & ngfxe_cpu_arm::psr::I == 0) || (fiq && cpsr & ngfxe_cpu_arm::psr::F == 0) {
                return Err(4);
            }
            if f.run.i_prev != i32::from(cpsr & ngfxe_cpu_arm::psr::I != 0) {
                return Err(5);
            }
        }
        let b = self.cpu.binding();
        if b.pending_pabt || b.inject_dabt_at != 0 || b.inject_pabt_at != 0 {
            return Err(6);
        }
        Ok(())
    }

    /// Runs the MCU alone from the current step, `k` steps at most, with a mark after each kept instruction; returns
    /// the steps kept and how it stopped. The node's count and time do not move; the MCU's own count does. `busy`: the
    /// NOR die is out of its array, its reads kept; `through`: no waiting loop's head ends it.
    fn lead_mcu<const WAIT: bool>(&mut self, k: u64, busy: bool, through: bool) -> (u64, Stop) {
        let (cpu, f) = (&mut self.cpu, &mut *self.fab);
        let l = &mut *self.mcu_lead;
        let s = f.cx.steps;
        l.start.clone_from(cpu.binding());
        l.poll = (f.obs.poll.n_blocks_seen, f.obs.poll.asleep);
        if l.marks.len() < (LEAD_MAX + 1) as usize {
            l.marks.resize((LEAD_MAX + 1) as usize, LeadMark::default());
        }
        l.side.clear();
        cpu.lead_mark(&mut l.marks, 0);
        let c = f.view.counters();
        l.side.push((c.n_reads, c.n_writes, 0, 0));
        f.lead.begin(busy);
        let ev0 = cpu.lead_events();
        const IF: u32 = ngfxe_cpu_arm::psr::I | ngfxe_cpu_arm::psr::F;
        let masks = cpu.cpsr() & IF;
        let mut j = 0u64;
        let stop = loop {
            if j == k {
                break Stop::Bound;
            }
            let n = s + j;
            let pc = cpu.exec_pc();
            if j != 0 && (f.panic.at(pc) || cpu.pabt_due(n)) {
                break Stop::Before;
            }
            if !f.obs.poll.counts_only(pc) || (WAIT && !through && self.mcu_wait.lead_stop(cpu, f, pc)) {
                break Stop::Before;
            }
            f.obs.poll.block(pc);
            cpu.trip_insn(f, n);
            let r = cpu.step(f, n);
            if r != StepResult::Ran
                || f.lead.foul
                || cpu.lead_events() != ev0
                || cpu.binding().pending_pabt
                || in_rom(cpu.exec_pc())
                || f.stores.has_hits()
                || (f.sw.irq_deliver && cpu.cpsr() & IF != masks)
            {
                l.stats.insns += 1;
                // put its writes back now and forget their watch hits (none was waiting at the start): the DSP's
                // part runs before the MCU is set back (which takes its reads of the die back: the DSP sees none)
                f.lead_undo(l.side[j as usize].2);
                if f.stores.has_hits() {
                    f.stores.take_hits(|_| {});
                }
                break Stop::Impure;
            }
            if WAIT {
                self.mcu_wait.after(pc, cpu.exec_pc());
            }
            cpu.set_steps(n + 1);
            j += 1;
            cpu.lead_mark(&mut l.marks, j as usize);
            let c = f.view.counters();
            l.side
                .push((c.n_reads, c.n_writes, f.lead.journal.len(), f.lead.chip.len()));
        };
        f.lead.on = false;
        l.stats.insns += j;
        let c = f.view.counters();
        l.end = (c.n_reads, c.n_writes);
        (j, stop)
    }

    /// Sets the MCU back to where `kept` instructions of the lead from step `s` left it: the core and its binding from
    /// the marks, the view's and the poll detector's counts less what the dropped instructions added, and the journal
    /// put back past them. No kept or dropped instruction wrote a watched byte (such a write is not kept).
    fn lead_set_back(&mut self, s: u64, kept: u64) {
        let (cpu, f) = (&mut self.cpu, &mut *self.fab);
        let l = &*self.mcu_lead;
        let i = kept as usize;
        cpu.lead_set(&l.start, &l.marks, i, (s + kept).wrapping_sub(1));
        let (r, w, jlen, chip) = l.side[i];
        let v = f.view.counters_mut();
        v.n_reads = v.n_reads.wrapping_sub(l.end.0.wrapping_sub(r));
        v.n_writes = v.n_writes.wrapping_sub(l.end.1.wrapping_sub(w));
        let p = &mut f.obs.poll;
        if p.enabled {
            p.n_blocks_seen = l.poll.0.wrapping_add(kept);
            p.asleep = if kept == 0 { l.poll.1 } else { false };
        }
        f.lead_undo(jlen);
        f.lead_chip_undo(chip);
        f.lead.journal.clear();
    }

    /// Sets the cap from what the DSP's part used: twice the steps kept when it stopped early (at least
    /// [`LEAD_MIN`]), doubled when the stretch was used whole and the cap bound it. No pause after a short lead:
    /// pausing 64 steps measured dearer than the leads it saved (without it the 3220's ring runs 3.7 % fewer
    /// instructions).
    fn lead_adapt(&mut self, kept: u64, led: u64, k: u64) {
        let l = &mut *self.mcu_lead;
        if kept < led {
            l.cap = (kept * 2).clamp(LEAD_MIN, LEAD_MAX);
        } else if led == k && k == l.cap {
            l.cap = (l.cap * 2).min(LEAD_MAX);
        }
    }
}
