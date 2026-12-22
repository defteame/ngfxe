// SPDX-License-Identifier: MPL-2.0

//! The MCU's code translated: `ngfxe-xlat-arm`'s blocks run from the plain batch's step top wherever the steps ahead
//! are plain MCU steps with agent 1 gated, and leave the core, the clock and every count as the interpreter's steps
//! would. Natively the desktop executor makes and compiles the blocks on its threads, in the browser the run-time wasm
//! executor; elsewhere the interpreter runs ([`McuXlatMode`]; the speed switch `mcu-xlat`). Only in LLE mode's one
//! fabric ([`UppNode::set_mcu_xlat`]).
//!
//! On as built natively: measured against off, ahead or level on all 18 benchmark classes (up to ×1.19 by the wall).
//! On as built in the browser too, with the levers its executor needs ([`WASM_DECLINE`], [`WASM_START`]): ahead on
//! every class in Chrome; in Linux WebKit calls and rings run a few per cent behind.
//!
//! A run starts when none of the reasons in [`NO`] holds. It ends by the batch's bound and the step before the next
//! device phase's due (or past the quiet phases `crate::phases` predicts, each taken in its place when the run lands),
//! and at any waiting loop head the recognition knows.
//!
//! Memory: a soft TLB maps 4 KiB pages of plain memory in the MCU's arena for reads and, where `source`'s `fill`
//! allows, for writes; a miss leaves the instruction to the interpreter. The pages the blocks span, plus two words, are
//! marked as code ([`Arm7tdmi::mark_code`]) and never mapped for writes; a write that reaches one drops the blocks over
//! it at the next run's top ([`Arm7tdmi::take_code_writes`]). Code is read only from a store whose every write reaches
//! the code pages (`CodeReach::ok`).
//!
//! [`Arm7tdmi::mark_code`]: ngfxe_cpu_arm::mgba::Arm7tdmi::mark_code
//! [`Arm7tdmi::take_code_writes`]: ngfxe_cpu_arm::mgba::Arm7tdmi::take_code_writes
//!
//! The lockstep ([`McuXlatMode::Check`]): a run's blocks journal each write in pages the TLB maps in the arena's tail;
//! the run is undone and the interpreter runs the same steps. At the run's end the core, its counts and memory are
//! compared, and every write the interpreter logged must be among the run's. Each block's top journals a hop record
//! (its key, the run's steps before it, the register file), so at every hop's step of a chained run the interpreter's
//! core is held to the record, the dispatcher's entry rules must hold, and the run must be within its budget. While a
//! check is pending the waiting loop's recognition is blind (`McuWait::set_blind`), so the interpreter runs a chained
//! run's loop iterations for real.
//!
//! Not state: the blocks, the TLB, the marks and the counts are this process's; the state at every step's top is the
//! same with the translator on, off or checking.
//!
//! This file holds the types, the switches and the executor; the behaviour is in private parts:
//!
//! - `source`: the front end's view of the machine, the soft TLB's fills, memory read and written by address
//! - `run`: why no run may start, the translated run, the core's landing, a check set pending
//! - `check`: the lockstep's comparison

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, CYCLE_REBASE_AT, Landing};
use ngfxe_cpu_arm::{Arm7tdmiBe32, WaitStates, psr};
use ngfxe_emu_bus::kind;
use ngfxe_emu_core::{StoreId, Width};
use ngfxe_xlat::mem::TlbEntry;
use ngfxe_xlat_arm::copies::{CODE_PAGE, CodePage, Copier};
use ngfxe_xlat_arm::dispatch::{DispatchOptions, Dispatcher, Probe, Ran, key};
use ngfxe_xlat_arm::front::{Src, Window};
use ngfxe_xlat_arm::guest::{ARENA, Arm7, JENTRY, JHOP, JPAGES, JVA, PAGE, Regs, TLB_BITS, TLB_N};

use crate::fabric::{Fab, in_rom};
use crate::node::UppNode;

mod check;
mod run;
mod source;

pub use crate::mcu_xlat_setup::{McuXlatMode, McuXlatSetup};

/// The executor: the desktop's (Cranelift), or the browser's (wasm made at run time).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type Exec = ngfxe_xlat_native::Native<Arm7>;
/// See above.
#[cfg(target_arch = "wasm32")]
pub(crate) type Exec = ngfxe_xlat_wasm::exec::WasmExec<Arm7, ngfxe_xlat_wasm::js::JsHost<Arm7>>;

/// Where the lockstep's journal lies in the arena: its last 64 KiB (the UPP's arena holds its stores below 19 MiB).
const JPHYS: usize = ARENA - 0x1_0000;

impl Default for McuXlatSetup {
    fn default() -> McuXlatSetup {
        McuXlatSetup {
            hot: DispatchOptions::default().hot,
            here: false,
            clock: None,
            clean: true,
            widths: None,
            rounds: false,
            cranelift: (None, None),
            phases: true,
            arena: None,
            follow: 2,
            split: false,
            resumes: true,
            decline: if cfg!(target_arch = "wasm32") { WASM_DECLINE } else { 0 },
            wasm_interpret_waiting: false,
            wasm_batch: None,
            wasm_flush_after: None,
            wasm_regroup_after: None,
            start: if cfg!(target_arch = "wasm32") { WASM_START } else { 0 },
            heads: true,
        }
    }
}

/// The decline bar in the browser ([`McuXlatSetup::decline`]): a key whose runs make under 16 steps each is declined.
/// A run costs the browser executor some 1 µs of dispatch while a translated step saves a few ns, so short runs do not
/// pay (headless Chrome, the 3220's boot against the translator off: ×0.925 with none declined, ×1.028 at 16).
/// Natively none.
pub const WASM_DECLINE: u16 = 16;

/// The step the translator starts at in the browser ([`McuXlatSetup::start`]): a boot's first two guest seconds run
/// interpreted (in the 3220's first guest second the translator made 137 blocks for 4.2 steps a run). Natively from
/// the first step.
pub const WASM_START: u64 = 52_000_000;

/// The reasons a run is not tried, in [`XStats::no`]'s order.
pub const NO: [&str; 13] = [
    "agent 1 runs",
    "a waiting loop recording",
    "the step's end has work",
    "the die not answering its array",
    "an interrupt line up and unmasked",
    "the I-bit observer's last look",
    "a prefetch abort or an injection",
    "the tripwire's C taint",
    "the cycles near an event or the rebase",
    "the CPSR's middle bits or N and Z both",
    "fewer steps than a block before the device phase",
    "the fetch window's wait states or its prefetch",
    "a check pending",
];

/// What the translator did and why it did not (this process's counts, never state).
#[derive(Clone, Debug, Default)]
pub struct XStats {
    /// Runs that were not tried, by reason ([`NO`]).
    pub no: [u64; NO.len()],
    /// Tries with no block ready (not hot, not made, made away and not back).
    pub cold: u64,
    /// Tries at a declined key (`ngfxe_xlat_arm::dispatch::DispatchOptions::decline`), left to the interpreter.
    pub declined: u64,
    /// Runs that left at their first instruction's side exit.
    pub first_side: u64,
    /// TLB fills.
    pub fills: u64,
    /// Fills refused (the address not plain memory of the arena, a page not whole in its region).
    pub unmapped: u64,
    /// Code writes that reached marked pages.
    pub code_writes: u64,
    /// Flushes.
    pub flushes: u64,
    /// Code epochs moved: code that may have changed with no write to show where (a load, a power-on, a region
    /// changed, the pages dropped whole), the blocks kept and checked by content at their next entry.
    pub revalidations: u64,
    /// Stop sets taken from the waiting loop's recognition.
    pub stop_sets: u64,
    /// Quiet device phases runs went past, taken in their places.
    pub phases: u64,
    /// Of them, the screen refresh's units (`crate::phases`' last part).
    pub lcd_units: u64,
    /// TLB write entries refused for the run's crossed units' bytes.
    pub lcd_refused: u64,
    /// How the runs that ran ended: at a chain point no link or lookup took on, at their budget's end, at a stop (a
    /// head the waiting loop's recognition knows), at another recheck, at a side exit.
    pub ended: [u64; 5],
    /// Runs that began at the step the run before them ended at: no step interpreted between them.
    pub back_to_back: u64,
    /// What bounded the runs that ran: the batch's end, the next due (no phase predicted quiet), a due past predicted
    /// quiet ones.
    pub bounds: [u64; 3],
    /// The step the last run ended at.
    last_end: u64,
    /// With the runs' census on (`UppNode::set_run_census`): what the device phase after a run that took its whole
    /// budget served, by kind (`crate::census`).
    pub(crate) after_budget: Vec<(crate::census::RunWhy, u64)>,
    /// A run took its whole budget and the census is on: the next try counts the phase after it.
    budget_end: bool,
}

/// A hop's record from the journal (`ngfxe_xlat_arm::guest::JHOP`): where a chained run entered a block (its key, the
/// run's steps before it) and the register file there.
#[derive(Clone, Debug)]
struct Hop {
    steps: u64,
    key: u32,
    r: [u32; 15],
    nz: u32,
    /// C bit 0, V bit 1.
    cv: u32,
    so: u32,
    sco: u32,
}

/// A check pending ([`McuXlatMode::Check`]): where the translated run began and what it left.
struct Check {
    /// The step the run began at.
    start: u64,
    /// Its hops' records past its first block's (each checked at its step against the interpreter), and the next to
    /// check.
    hops: Vec<Hop>,
    next: usize,
    /// What differs so far (the run's own rules at its end, the hops checked).
    diff: String,
    target: u64,
    pc: u32,
    thumb: bool,
    steps: u64,
    gprs: [u32; 15],
    cpsr: u32,
    so: u32,
    sco: i32,
    cycles: i32,
    land: (u32, bool),
    trip: (u64, u64),
    view: (u64, u64),
    /// BRAIN's units moved before the run (both channels): each unit the interpreter takes in the run's steps (the
    /// screen refresh's the run went past) is one more read and write of the view.
    units: u64,
    seen: u64,
    /// The run's writes: each address, width, and the value memory held there after it.
    mem: Vec<(u32, u8, u32)>,
}

/// The translator's part of the node. Not state.
pub struct McuXlat {
    /// The dispatcher.
    pub(crate) dispatcher: Dispatcher<Exec>,
    mode: McuXlatMode,
    /// The arena's owner (the NOR).
    owner: StoreId,
    /// The view's generation and regions the blocks and the TLB rest on.
    view_gen: u64,
    shape: Vec<ngfxe_emu_bus::Region>,
    /// The code pages' marks the TLB's write tags were last looked at for
    /// ([`ngfxe_cpu_arm::mgba::Arm7tdmi::code_marks`]).
    marks: u64,
    /// The banks the MCU held as the TLB was filled ([`Fab::held_banks`]).
    banks: Option<u16>,
    /// The pages of those banks the TLB may write.
    held: HeldPages,
    /// The waiting loop's stops' generation taken last.
    stops_gen: u64,
    /// Runs go past the quiet device phases ([`McuXlatSetup::phases`]).
    phases: bool,
    /// No run starts; the code written is still noted.
    paused: bool,
    /// A run offered only at a head ([`McuXlatSetup::heads`]).
    heads: bool,
    /// Its blocks made away from the machine's thread (the executor's threads, the browser's second worker): which
    /// steps run translated follows their timing.
    away: bool,
    /// The counts.
    pub stats: XStats,
    /// The run whose steps the interpreter is running (a check).
    pending: Option<Box<Check>>,
    /// Checks made, failed, gone stale.
    pub checks: (u64, u64, u64),
    /// The hops checked in them.
    pub hops_checked: u64,
    /// The first differences.
    pub first: Vec<String>,
    /// A buffer of the waiting loop's stops.
    stop_buf: Vec<u32>,
    /// The step it starts making blocks at ([`McuXlatSetup::start`]).
    start: u64,
    /// It holds blocks made before the code epoch last moved by a load or a carry, or a store's: those run before the
    /// start too.
    carried: bool,
}

/// The pages of the banks the MCU holds that a TLB entry wrote since the TLB was emptied, as one stretch of their
/// store: what the DSP is owed after a run, since a translated store tells no one what it wrote.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct HeldPages(Option<(StoreId, u32, u32)>);

impl HeldPages {
    /// Notes the page at offset `off` of `store`.
    fn note(&mut self, store: StoreId, off: u32) {
        let end = off + (1 << PAGE);
        self.0 = Some(match self.0 {
            Some((s, lo, hi)) if s == store => (s, lo.min(off), hi.max(end)),
            _ => (store, off, end),
        });
    }
}

impl McuXlat {
    /// A translator over the node's arena in `mode` (not [`McuXlatMode::Off`]), its blocks made and compiled by `exec`.
    ///
    /// # Errors
    ///
    /// No arena of the MCU's stores of the guest's span, or one whose tail holds a store (the journal's place).
    fn new(f: &mut Fab, exec: Exec, mode: McuXlatMode, setup: &McuXlatSetup) -> Result<McuXlat, String> {
        let owner = f.ids.nor;
        let a = f
            .stores
            .arena_of(owner)
            .ok_or_else(|| String::from("no arena of the MCU's stores"))?;
        let end = a.parts.iter().map(|p| p.1 + p.2).max().unwrap_or(0);
        if a.owner != owner || a.span != ARENA || end > JPHYS {
            return Err(String::from("the MCU's arena is not the translator's span"));
        }
        let journal = mode == McuXlatMode::Check;
        let widths = setup
            .widths
            .unwrap_or_else(|| ngfxe_xlat::exec::Executor::caps(&exec).widths);
        let opts = DispatchOptions {
            hot: setup.hot.max(1),
            journal,
            clean: setup.clean,
            widths,
            rounds: setup.rounds,
            follow: setup.follow,
            split: setup.split,
            resumes: setup.resumes,
            decline: setup.decline,
            makings: ngfxe_xlat::exec::MAKINGS,
        };
        let mut x = McuXlat {
            dispatcher: Dispatcher::new(exec, opts),
            mode,
            owner,
            view_gen: f.view.generation(),
            shape: f.view.regions().to_vec(),
            marks: 0,
            banks: f.held_banks(),
            held: HeldPages::default(),
            stops_gen: u64::MAX,
            phases: setup.phases,
            paused: false,
            heads: setup.heads,
            away: false,
            stats: XStats::default(),
            pending: None,
            checks: (0, 0, 0),
            hops_checked: 0,
            first: Vec::new(),
            stop_buf: Vec::new(),
            start: setup.start,
            carried: false,
        };
        x.map_journal();
        Ok(x)
    }

    /// A load: blocks it holds are kept, checked by content at their next entry, and run before the start.
    pub(crate) fn loaded(&mut self) {
        self.carried |= !self.dispatcher.is_empty();
    }

    /// Whether it works at step `s`: from its start ([`McuXlatSetup::start`]), and before it where it holds blocks
    /// carried in or kept across a load (they run; nothing is made before the start).
    #[inline(always)]
    pub(crate) const fn live_at(&self, s: u64) -> bool {
        s >= self.start || self.carried
    }

    /// Takes the place of `own`, this node's translator, as another machine's translator carried in: its blocks kept,
    /// each checked by content at its next entry, and run before the start; what it followed of its machine (the view,
    /// the code pages' marks, the stops, the TLB) read again from this one; set as `own` was. `false`, nothing changed,
    /// where its blocks cannot run here (another mode, another arena) or a check is pending.
    fn carried_in(&mut self, own: &McuXlat, f: &Fab) -> bool {
        if self.mode != own.mode
            || self.owner != own.owner
            || self.dispatcher.opts.journal != own.dispatcher.opts.journal
            || self.pending.is_some()
        {
            return false;
        }
        self.dispatcher.opts = own.dispatcher.opts;
        self.start = own.start;
        self.phases = own.phases;
        self.heads = own.heads;
        self.away = own.away;
        self.paused = own.paused;
        self.dispatcher.carried_in();
        self.carried = true;
        self.view_gen = f.view.generation();
        self.shape = f.view.regions().to_vec();
        self.marks = 0;
        self.stops_gen = u64::MAX;
        self.stop_buf.clear();
        self.clear_tlb();
        true
    }

    /// Whether a run is offered only at a head ([`McuXlatSetup::heads`]).
    #[inline(always)]
    pub(crate) const fn heads(&self) -> bool {
        self.heads
    }

    /// The journal's pages in the TLB (a check's).
    fn map_journal(&mut self) {
        if self.mode != McuXlatMode::Check {
            return;
        }
        for p in 0..JPAGES {
            let va = JVA + (p << PAGE);
            self.dispatcher.regs.tlb[tlb_index(va)] = TlbEntry {
                read: u64::from(va),
                write: u64::from(va),
                addend: (JPHYS as u64 + (u64::from(p) << PAGE)).wrapping_sub(u64::from(va)),
            };
        }
    }

    /// Whether TLB entry `i` is the journal's.
    fn journal_entry(&self, i: usize) -> bool {
        let j0 = tlb_index(JVA);
        self.mode == McuXlatMode::Check && i >= j0 && i < j0 + JPAGES as usize
    }

    /// Makes no TLB entry write `[lo, hi)`'s pages (the screen refresh's bytes a run's crossed units read): a store
    /// there misses at its instruction's side exit, and the entry is filled again after.
    fn refuse_writes(&mut self, (lo, hi): (u32, u32)) {
        let mut page = lo & !((1 << PAGE) - 1);
        while page < hi {
            let e = &mut self.dispatcher.regs.tlb[tlb_index(page)];
            if e.write == u64::from(page) {
                e.write = TlbEntry::NONE;
                self.stats.lcd_refused += 1;
            }
            match page.checked_add(1 << PAGE) {
                Some(p) => page = p,
                None => break,
            }
        }
    }

    /// The TLB emptied (the journal's pages kept).
    fn clear_tlb(&mut self) {
        for e in self.dispatcher.regs.tlb.iter_mut() {
            *e = TlbEntry::EMPTY;
        }
        self.held = HeldPages::default();
        self.map_journal();
    }

    /// A page newly marked as code (the translator's mark or the decoded block cache's): no TLB entry writes there.
    fn retag(&mut self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>) {
        let m = cpu.code_marks();
        if m != self.marks {
            self.marks = m;
            for e in self.dispatcher.regs.tlb.iter_mut() {
                if e.write != TlbEntry::NONE && cpu.code_page(e.write as u32) {
                    e.write = TlbEntry::NONE;
                }
            }
        }
    }

    /// The counts as lines (`mcuxlat`).
    #[must_use]
    pub fn report(&self) -> String {
        let s = &self.dispatcher.stats;
        let x = &self.stats;
        let mut out = alloc::format!(
            "mcuxlat   {} block(s) made ({} away, {} instruction(s), {} of IR, {} round(s), {} entered at a resume point, {} put off, {} more with {} away at most, {} stale, {} refused), {} run(s) over {} \
             step(s), {} hop(s) ({} by the lookup), {} link(s), {} side exit(s) ({} at a run's first instruction), {} \
             dropped ({} through a new stop); {} cold, {} declined ({} decline(s) of a key whose runs made under {} step(s) each); TLB {} fill(s), {} refused; {} code write(s), {} flush(es), {} \
             code epoch(s) moved ({} block(s) checked by content, {} changed, {} held back, {} given up, {} carried in, {} \
             from a store), {} \
             stop set(s), {} quiet phase(s) gone past ({} the screen refresh's units, {} TLB write entries refused for their bytes); runs ended {} at a chain point, {} at the budget, {} at a stop, {} at another \
             recheck, {} at a side exit, {} back to back; bounded by the batch's end {}, the next due {}, a due past quiet ones \
             {}\nmcuxlat   not tried:",
            s.made,
            s.made_away,
            s.insns,
            s.ir,
            s.rounds,
            s.resumed,
            s.deferred,
            s.put_off,
            self.dispatcher.opts.makings,
            s.stale,
            s.failed,
            s.runs,
            s.steps,
            s.hops,
            self.dispatcher.looked(),
            s.links,
            s.sides,
            x.first_side,
            s.dropped,
            s.through_stop,
            x.cold,
            x.declined,
            s.declined,
            self.dispatcher.opts.decline,
            x.fills,
            x.unmapped,
            x.code_writes,
            x.flushes,
            x.revalidations,
            s.checked,
            s.changed,
            s.not_yet,
            s.given_up,
            s.carried,
            s.loaded,
            x.stop_sets,
            x.phases,
            x.lcd_units,
            x.lcd_refused,
            x.ended[0],
            x.ended[1],
            x.ended[2],
            x.ended[3],
            x.ended[4],
            x.back_to_back,
            x.bounds[0],
            x.bounds[1],
            x.bounds[2]
        );
        for (i, n) in x.no.iter().enumerate() {
            if *n != 0 {
                out.push_str(&alloc::format!(" {} {n};", NO[i]));
            }
        }
        if self.mode == McuXlatMode::Check {
            out.push_str(&alloc::format!(
                "\nmcuxlat   lockstep: {} run(s) checked ({} hop(s) in them), {} differ, {} stale",
                self.checks.0,
                self.hops_checked,
                self.checks.1,
                self.checks.2
            ));
            for l in &self.first {
                out.push_str("\nmcuxlat     ");
                out.push_str(l);
            }
        }
        if !x.after_budget.is_empty() {
            let mut a = x.after_budget.clone();
            a.sort_by_key(|e| core::cmp::Reverse(e.1));
            out.push_str("\nmcuxlat   after a budget's end:");
            for (ph, n) in a {
                out.push_str(&alloc::format!(" {ph}: {n};"));
            }
        }
        // the census: how much code the live blocks hold more than once (a block entered in the middle of another's
        // code repeats its tail): their spans' bytes against their union's
        {
            let mut spans: Vec<(u32, u32)> = self
                .dispatcher
                .all_spans()
                .flat_map(|(_, s)| s.iter().copied())
                .collect();
            let all: u64 = spans.iter().map(|&(lo, hi)| u64::from(hi.saturating_sub(lo))).sum();
            spans.sort_unstable();
            let (mut union, mut end) = (0u64, 0u32);
            for (lo, hi) in spans {
                let lo = lo.max(end);
                if hi > lo {
                    union += u64::from(hi - lo);
                    end = hi;
                }
            }
            out.push_str(&alloc::format!(
                "\nmcuxlat   the live blocks: {} byte(s) of code and literals, {} distinct ({} %)",
                all,
                union,
                all * 100 / union.max(1)
            ));
        }
        let mut ends: Vec<_> = self.dispatcher.ends.iter().collect();
        ends.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        out.push_str("\nmcuxlat   blocks ended by:");
        for (why, n) in ends {
            out.push_str(&alloc::format!(" {why} {n};"));
        }
        // the executor's own counts (in the browser: its modules, compiles and makings on the second worker), each
        // line under `mcuxlat`
        let mut exec = String::new();
        if ngfxe_xlat::exec::Executor::report(&self.dispatcher.exec, &mut exec).is_ok() {
            for l in exec.lines() {
                out.push_str("\nmcuxlat   exec: ");
                out.push_str(l.trim_start_matches("xlat").trim_start());
            }
        }
        out
    }
}

/// BRAIN's units moved so far, both channels' (each one read and one write of the view's).
fn brain_units(f: &Fab) -> u64 {
    f.brain.dma.iter().map(|d| d.n_units).sum()
}

/// The TLB's entry of `va`.
#[inline(always)]
const fn tlb_index(va: u32) -> usize {
    ((va >> PAGE) as usize) & (TLB_N - 1)
}

impl UppNode {
    /// Sets the MCU's translator to `mode` (a run-time switch, not state). Off drops it with the core's code pages; on
    /// or checking makes one if there is none, in LLE mode's one fabric only (`CodeReach::ok`). The same mode again
    /// unpauses it; a change between on and checking starts a new one.
    ///
    /// # Errors
    ///
    /// No executor for this host, no arena of the translator's span, or a fabric some of whose writes into the MCU's
    /// code would not reach its code pages (HLE mode).
    pub fn set_mcu_xlat(&mut self, mode: McuXlatMode) -> Result<(), String> {
        if let Some(x) = self.mcu_xlat.as_deref_mut()
            && x.mode == mode
        {
            x.paused = false;
            return Ok(());
        }
        self.set_mcu_xlat_with(mode, McuXlatSetup::default())
    }

    /// How the MCU's code runs now ([`McuXlatMode::Off`] with no translator).
    #[must_use]
    pub fn mcu_xlat_mode(&self) -> McuXlatMode {
        self.mcu_xlat.as_deref().map_or(McuXlatMode::Off, |x| x.mode)
    }

    /// The MCU's translator carried in from another machine (`crate::xlat_caches`) in place of this node's own, its
    /// blocks' pages marked afresh before any runs; whether it was taken.
    pub(crate) fn mcu_xlat_put(&mut self, mut x: Box<McuXlat>) -> bool {
        let Some(own) = self.mcu_xlat.as_deref() else {
            return false;
        };
        if !x.carried_in(own, &self.fab) {
            return false;
        }
        // the code pages dropped whole, the carried blocks' marked again at the next run's top
        self.cpu.drop_code();
        self.mcu_xlat = Some(x);
        true
    }

    /// The MCU's translator given up for another machine: the node interprets after, its code pages off.
    pub(crate) fn mcu_xlat_take(&mut self) -> Option<Box<McuXlat>> {
        let x = self.mcu_xlat.take()?;
        self.fab.xlat_ilog = None;
        self.mcu_wait.set_blind(false);
        self.cpu.set_code_pages(false);
        Some(x)
    }

    /// The blocks the MCU's translator holds.
    pub(crate) fn mcu_xlat_blocks(x: &McuXlat) -> usize {
        x.dispatcher.len()
    }

    /// The MCU's translator's makings and compiles in flight.
    pub(crate) fn mcu_xlat_queued(&self) -> usize {
        self.mcu_xlat
            .as_deref()
            .map_or(0, |x| ngfxe_xlat::exec::Executor::in_flight(&x.dispatcher.exec))
    }

    /// Waits up to `budget_us` for the MCU's translator's makings in flight, takes back those done (their code checked
    /// against the memory as it stands); the makings still in flight.
    pub(crate) fn mcu_xlat_settle(&mut self, budget_us: u64) -> usize {
        let Some(x) = self.mcu_xlat.as_deref_mut() else {
            return 0;
        };
        let left = ngfxe_xlat::exec::Executor::settle(&mut x.dispatcher.exec, budget_us);
        let stops = core::mem::take(&mut x.stop_buf);
        x.dispatcher.collect(&source::NodeSrc {
            f: &self.fab,
            stops: &stops,
        });
        x.stop_buf = stops;
        left
    }

    /// The MCU's translator has its blocks made a few at a time from now on, or as many at once as are hot.
    pub(crate) fn mcu_xlat_makings(&mut self, on: bool) {
        if let Some(x) = self.mcu_xlat.as_deref_mut() {
            x.dispatcher.opts.makings = if on { ngfxe_xlat::exec::MAKINGS } else { 0 };
        }
    }

    /// The MCU's translator keeps a record of each block it makes from now on, for a store kept between runs (or
    /// stops).
    pub(crate) fn mcu_xlat_record(&mut self, on: bool) {
        if let Some(x) = self.mcu_xlat.as_deref_mut() {
            x.dispatcher.record(on);
        }
    }

    /// The MCU's translator's records for a store (the wire's version and the guest's tag first); `None` without a
    /// translator.
    pub(crate) fn mcu_xlat_store(&self) -> Option<Vec<u8>> {
        let x = self.mcu_xlat.as_deref()?;
        Some(ngfxe_xlat_arm::dispatch::records_bytes::<Arm7>(&x.dispatcher.records()))
    }

    /// How many records the MCU's translator holds for a store, counted without making them (0 without a translator).
    pub(crate) fn mcu_xlat_records(&self) -> usize {
        self.mcu_xlat.as_deref().map_or(0, |x| x.dispatcher.record_count())
    }

    /// Whether the MCU's translator reads a store's part `bytes` (the wire's version and the guest's tag, its records
    /// whole); true without a translator (the part is passed over).
    pub(crate) fn mcu_xlat_reads(&self, bytes: &[u8]) -> bool {
        self.mcu_xlat.is_none() || ngfxe_xlat_arm::dispatch::records_of::<Arm7>(bytes).is_some()
    }

    /// A store's records taken by the MCU's translator, each compiled between its runs and checked by content at its
    /// first entry; whether it read them (another build's or another guest's are refused whole).
    pub(crate) fn mcu_xlat_take_store(&mut self, bytes: &[u8]) -> bool {
        let Some(x) = self.mcu_xlat.as_deref_mut() else {
            return false;
        };
        match ngfxe_xlat_arm::dispatch::records_of::<Arm7>(bytes) {
            Some(recs) => {
                x.dispatcher.preload(recs);
                // its blocks run before the start, as carried ones do
                x.carried = true;
                true
            }
            None => false,
        }
    }

    /// [`UppNode::set_mcu_xlat`] with its blocks made as `setup` says (a new translator whatever there was).
    ///
    /// # Errors
    ///
    /// As [`UppNode::set_mcu_xlat`]'s.
    pub fn set_mcu_xlat_with(&mut self, mode: McuXlatMode, setup: McuXlatSetup) -> Result<(), String> {
        let spawn = self.spawn.clone();
        let spawn = if setup.here { None } else { spawn.as_ref() };
        self.mcu_xlat = None;
        self.xlat_refused = None;
        self.fab.xlat_ilog = None;
        // a check that was pending goes with it
        self.mcu_wait.set_blind(false);
        if mode == McuXlatMode::Off {
            self.cpu.set_code_pages(false);
            return Ok(());
        }
        if self.fab.code.ok.is_empty() {
            self.cpu.set_code_pages(false);
            return Err(String::from(
                "not every write into the MCU's code reaches its code pages here (HLE mode)",
            ));
        }
        let exec = match mcu_executor(spawn, &setup) {
            Ok(e) => e,
            Err(why) => {
                self.cpu.set_code_pages(false);
                self.xlat_refused = Some(why.clone());
                return Err(why);
            }
        };
        let mut x = McuXlat::new(&mut self.fab, exec, mode, &setup)?;
        // made away: on the executor's threads natively, on the browser's second worker
        x.away = spawn.is_some() || ngfxe_xlat::exec::Executor::caps(&x.dispatcher.exec).makes_away;
        // the code pages on, none marked: a new translator's blocks are its own
        self.cpu.set_code_pages(true);
        self.cpu.drop_code();
        self.mcu_xlat = Some(Box::new(x));
        Ok(())
    }

    /// Pauses the translator (no run starts) or resumes it. A run-time switch, not state.
    pub fn set_mcu_xlat_paused(&mut self, paused: bool) {
        if let Some(x) = self.mcu_xlat.as_deref_mut() {
            x.paused = paused;
        }
    }

    /// Offers a run only at a head, or at every plain step's top ([`McuXlatSetup::heads`]). A run-time switch, not
    /// state: it changes which steps run translated, not the machine's state.
    pub fn set_mcu_xlat_heads(&mut self, heads: bool) {
        if let Some(x) = self.mcu_xlat.as_deref_mut() {
            x.heads = heads;
        }
    }

    /// Whether a check waits for the interpreter's steps (the lockstep's).
    #[inline(always)]
    pub(crate) fn xlat_pending(&self) -> bool {
        self.mcu_xlat.as_ref().is_some_and(|x| x.pending.is_some())
    }

    /// Whether the translator's blocks are made away from the machine's thread, so which steps run translated follows
    /// their timing (never state).
    #[must_use]
    pub fn mcu_xlat_away(&self) -> bool {
        self.mcu_xlat.as_ref().is_some_and(|x| x.away)
    }

    /// The translator's counts as lines, when there is one.
    #[must_use]
    pub fn mcu_xlat_report(&self) -> Option<String> {
        self.mcu_xlat.as_deref().map(McuXlat::report)
    }

    /// The lockstep's verdict so far: runs checked, differing, gone stale (none without a checking translator).
    #[must_use]
    pub fn mcu_xlat_checks(&self) -> Option<(u64, u64, u64)> {
        self.mcu_xlat
            .as_deref()
            .filter(|x| x.mode == McuXlatMode::Check)
            .map(|x| x.checks)
    }
}

/// The native executor: blocks made and compiled on `spawn`'s threads (the host's thread starter the node was
/// built with) when given, else on the machine's; chained, a check's runs too.
#[cfg(not(target_arch = "wasm32"))]
fn mcu_executor(spawn: Option<&ngfxe_emu_core::build::Spawner>, setup: &McuXlatSetup) -> Result<Exec, String> {
    // no Cranelift optimisation passes by default (the blocks' IR comes cleaned up): measured, the process runs
    // 1.8-3.9 % fewer instructions; the register allocator stays (without it +2-3.5 %)
    let mut opts = ngfxe_xlat_native::NativeOptions {
        opt_level: "none",
        ..ngfxe_xlat_native::NativeOptions::default()
    };
    if let Some(o) = setup.cranelift.0 {
        opts.opt_level = o;
    }
    if let Some(r) = setup.cranelift.1 {
        opts.regalloc = r;
    }
    match setup.arena {
        Some("packed") => opts.arena = ngfxe_xlat_native::CodeArena::Packed,
        Some("off") => opts.arena = ngfxe_xlat_native::CodeArena::Off,
        Some("sealed") => opts.arena = ngfxe_xlat_native::CodeArena::Sealed,
        _ => {}
    }
    match spawn {
        Some(s) => ngfxe_xlat_native::Native::background(opts, setup.clock, &|job| s.spawn(job)),
        None => ngfxe_xlat_native::Native::new(opts),
    }
}

/// The browser's executor: the run-time wasm executor over the module's own memory. Blocks are compiled in the core's
/// worker and made on the second worker when the worker's script started one (as copies, `Executor::make_copied`; the
/// maker's side is the node's `XlatMaker`), else in the core's worker.
#[cfg(target_arch = "wasm32")]
fn mcu_executor(spawn: Option<&ngfxe_emu_core::build::Spawner>, setup: &McuXlatSetup) -> Result<Exec, String> {
    let _ = spawn;
    let host = ngfxe_xlat_wasm::js::JsHost::<Arm7>::new().map_err(|_| String::from("no WebAssembly here"))?;
    let mut o = ngfxe_xlat_wasm::exec::WasmOptions::default();
    if setup.wasm_interpret_waiting {
        o.waiting = ngfxe_xlat_wasm::exec::Waiting::Interpret;
    }
    if let Some(b) = setup.wasm_batch {
        o.batch = b.max(1);
    }
    if let Some(f) = setup.wasm_flush_after {
        o.flush_after = f;
    }
    if let Some(r) = setup.wasm_regroup_after {
        o.regroup_after = r;
    }
    Ok(ngfxe_xlat_wasm::exec::WasmExec::new(host, o))
}

const _: () = assert!(TLB_BITS as usize == TLB_N.trailing_zeros() as usize);
