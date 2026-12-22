// SPDX-License-Identifier: MPL-2.0

//! The MCU's code translated: `ngfxe-xlat-arm`'s blocks of the TI925T, run inside the MCU's stretches
//! (`crate::stretch`), where the node's steps have nothing to do at their ends, and leaving the core and every count as
//! the interpreter's instructions would. The speed switch [`crate::levers::MCU_XLAT`]; a run-time switch, never state.
//!
//! A run is offered at a stretch's start, at each branch's target and after each run. It ends by the stretch's end, and
//! at an instruction the blocks leave to the interpreter, which runs that one and offers the next.
//!
//! Memory: a soft TLB maps 4 KiB pages of virtual addresses to the arena of the NOR, the SDRAM and the on-chip RAM,
//! filled through the core's MMU with the current privilege ([`ngfxe_cpu_arm::SectionMmu::ask`]): plain memory for reads,
//! and for writes RAM that no device and no watch covers. A miss leaves the instruction to the interpreter. The TLB
//! empties when the MMU's regime or the privilege changes.
//!
//! Code: only megabytes that lie at their own address and may be fetched (`source::windows`), as every one of the
//! 6230's does. Their flatness rests on the MMU's regime and, where its TLB holds no entry, on the table in memory, whose
//! pages count as code: a write there looks at the windows again, and a window lost drops every block. The pages the
//! blocks span are marked ([`crate::code`]), so no TLB entry writes there, and a write that meets a block's halfwords
//! drops the blocks over it before the next run.
//!
//! The lockstep ([`McuXlatMode::Check`]): a run's blocks journal each write in the arena's tail and each block's entry;
//! the run is undone, the interpreter runs the same instructions, and the core at every entry and at the end, the
//! counts and the memory written are compared. The interpreter's result stands.
//!
//! Inside the MCU's lead (`crate::mcu_lead`, with `mcu-lead.xlat` on) a run writes the same journal's entries for its
//! writes, and a mark record at each step's top it crosses (`ngfxe_xlat_arm::ti925t::guest::Regs::top`): the lead's
//! set-back puts them back. The journal's pages are in the TLB for such a run only, and in such a run no TLB entry
//! writes into the SDRAM the DSPs' window shows (the lead's watch refuses those writes): those entries' writes are
//! masked as a lead run starts and put back before a run outside the lead (`mask`).
//!
//! Who reads or writes through the TLB: the blocks of a run alone, a lead's with the window's writes masked, every
//! other's with them put back first. The interpreter, the devices and the DSPs' accesses, a snapshot and every debug
//! read go through the core's MMU and the stores, never this TLB; the lockstep's check and the lead's drain read only an
//! entry's addend, which the masking never changes.
//!
//! Parts: `source` (the front end's view of the machine, the TLB's fills), `run` (the runs and their landing), `check`
//! (the lockstep), `lead` (the runs inside a lead), `mask` (the window's writes in a lead's runs).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_bus::Region;
use ngfxe_emu_core::StoreId;
use ngfxe_xlat::exec::Executor;
use ngfxe_xlat::mem::TlbEntry;
use ngfxe_xlat_arm::dispatch::{DispatchOptions, Dispatcher};
use ngfxe_xlat_arm::front::Window;
use ngfxe_xlat_arm::ti925t::guest::{ARENA, JPAGES, JVA, PAGE, TLB_N, Ti925t};

use crate::fabric::Fab;
use crate::node::TikuNode;

mod check;
mod lead;
mod mask;
mod run;
mod source;

pub use crate::mcu_xlat_setup::{MaskStats, McuXlatMode, McuXlatSetup};

/// The executor: the desktop's (Cranelift), or the browser's (wasm made at run time).
#[cfg(not(target_arch = "wasm32"))]
type Exec = ngfxe_xlat_native::Native<Ti925t>;
/// The executor: the desktop's (Cranelift), or the browser's (wasm made at run time).
#[cfg(target_arch = "wasm32")]
type Exec = ngfxe_xlat_wasm::exec::WasmExec<Ti925t, ngfxe_xlat_wasm::js::JsHost<Ti925t>>;

/// Where the lockstep's journal lies in the arena: its last 64 KiB (the node's stores end below 26 MiB).
const JPHYS: usize = ARENA - 0x1_0000;

/// The reasons a run is not tried, in [`XStats::no`]'s order.
pub const NO: [&str; 5] = [
    "an interrupt to take",
    "User mode",
    "the die not answering its array",
    "N and Z both set",
    "fewer instructions than a block needs",
];

/// What the translator did and why it did not (this process's counts, never state).
#[derive(Clone, Debug, Default)]
pub struct XStats {
    /// Runs not tried, by reason ([`NO`]).
    pub no: [u64; NO.len()],
    /// Tries with no block ready.
    pub cold: u64,
    /// Tries at a declined key.
    pub declined: u64,
    /// Runs that left at their first instruction's side exit.
    pub first_side: u64,
    /// TLB fills.
    pub fills: u64,
    /// Fills refused: a device, a hole, an address the MMU refuses.
    pub unmapped: u64,
    /// Fills for reads alone.
    pub read_only: u64,
    /// Writes that met a block's code.
    pub code_writes: u64,
    /// Every block dropped: the view or the windows changed.
    pub flushes: u64,
    /// The whole code changed with no write to show where (a load, a power-on, more writes than the pages keep): the
    /// blocks kept and checked by content at their next entry.
    pub revalidations: u64,
    /// The MMU's regimes met.
    pub regimes: u64,
    /// The TLB emptied.
    pub emptied: u64,
}

/// The translator's part of the node. Not state.
pub struct McuXlat {
    dispatcher: Dispatcher<Exec, Ti925t>,
    mode: McuXlatMode,
    /// The arena's owner (the NOR).
    owner: StoreId,
    /// The view's generation and regions the blocks and the TLB rest on.
    view_gen: u64,
    shape: Vec<Region>,
    /// The MMU's regime the windows and the TLB rest on (`None`: to be read).
    regime: Option<u32>,
    /// The executable windows.
    windows: Vec<Window>,
    /// The code pages' marks the TLB's write tags were last looked at for.
    marks: u64,
    /// The waiting loops' stops' generation taken last, and the stops (`crate::mcu_wait`).
    stops_gen: u64,
    stops: Vec<u32>,
    /// The counts.
    stats: XStats,
    /// Runs checked and differing.
    checks: (u64, u64),
    /// The block entries checked in them.
    hops_checked: u64,
    /// The first differences.
    first: Vec<String>,
    /// The TLB's entries under the journal's pages, kept while a lead run has the pages there.
    under: [TlbEntry; JPAGES as usize],
    /// The TLB's entries that write into the SDRAM the DSPs' window shows (`source::fill`): a lead run's write nothing
    /// (`lead::lead_tlb`), their writes kept aside while masked.
    mask: mask::WindowMask,
    /// With `mcu-lead.mask-check` on: the TLB as it would stand with no masking, each run's TLB checked against it; the
    /// random choices' state; the first differences.
    shadow: Option<Box<[TlbEntry]>>,
    shuffle: u64,
    mask_first: Vec<String>,
}

impl McuXlat {
    /// Whether (`pc`, `thumb`) is one of the translator's stops: a head the waiting rule knows (`crate::mcu_wait`).
    pub(crate) fn is_stop(&self, pc: u32, thumb: bool) -> bool {
        self.stops.contains(&(pc | u32::from(thumb)))
    }
}

/// The TLB's entry of `va`.
#[inline(always)]
const fn tlb_index(va: u32) -> usize {
    ((va >> PAGE) as usize) & (TLB_N - 1)
}

/// Whether TLB entry `i` is one the journal's pages take.
const fn journal_index(i: usize) -> bool {
    let j0 = tlb_index(JVA);
    i >= j0 && i < j0 + JPAGES as usize
}

impl McuXlat {
    /// A translator over the node's arena in `mode`, its blocks made and compiled by `exec`.
    ///
    /// # Errors
    ///
    /// No arena of the guest's span, or one whose tail holds a store.
    fn new(f: &Fab, exec: Exec, mode: McuXlatMode, setup: &McuXlatSetup) -> Result<McuXlat, String> {
        let owner = f.ids.nor;
        let a = f
            .stores
            .arena_of(owner)
            .ok_or_else(|| String::from("no arena of the MCU's stores"))?;
        let end = a.parts.iter().map(|p| p.1 + p.2).max().unwrap_or(0);
        if a.owner != owner || a.span != ARENA || end > JPHYS {
            return Err(String::from("the MCU's arena is not the translator's span"));
        }
        let widths = exec.caps().widths;
        let opts = DispatchOptions {
            hot: setup.hot.max(1),
            journal: mode == McuXlatMode::Check,
            widths,
            follow: setup.follow,
            resumes: setup.resumes,
            decline: setup.decline,
            makings: setup.makings,
            ..DispatchOptions::default()
        };
        let mut x = McuXlat {
            dispatcher: Dispatcher::new(exec, opts),
            mode,
            owner,
            view_gen: u64::MAX,
            shape: Vec::new(),
            regime: None,
            windows: Vec::new(),
            marks: u64::MAX,
            stops_gen: u64::MAX,
            stops: Vec::new(),
            stats: XStats::default(),
            checks: (0, 0),
            hops_checked: 0,
            first: Vec::new(),
            under: [TlbEntry::EMPTY; JPAGES as usize],
            mask: mask::WindowMask::new(),
            shadow: None,
            shuffle: 0,
            mask_first: Vec::new(),
        };
        x.map_journal();
        Ok(x)
    }

    /// Takes the place of `own`, this node's translator, as another machine's translator carried in: its blocks kept,
    /// each checked by content at its next entry; what it followed of its machine (the view, the MMU's regime and
    /// windows, the code pages' marks, the stops, the TLB) read again from this one, the view and the windows compared
    /// with those its blocks were made under (a region changed, or a window lost, drops them as here); set as `own` was.
    /// `false`, nothing changed, where its blocks cannot run here (another mode, another arena).
    fn carried_in(&mut self, own: &McuXlat) -> bool {
        if self.mode != own.mode
            || self.owner != own.owner
            || self.dispatcher.opts.journal != own.dispatcher.opts.journal
        {
            return false;
        }
        self.dispatcher.opts = own.dispatcher.opts;
        self.dispatcher.carried_in();
        self.view_gen = u64::MAX;
        self.regime = None;
        self.marks = u64::MAX;
        self.stops_gen = u64::MAX;
        self.stops.clear();
        self.under = [TlbEntry::EMPTY; JPAGES as usize];
        self.clear_tlb();
        true
    }

    /// The journal's pages in the TLB (a check's).
    fn map_journal(&mut self) {
        if self.mode == McuXlatMode::Check {
            self.journal_pages();
        }
    }

    /// The journal's pages in the TLB for a lead run (`on`), and the entries they covered put back after it (`off`); a
    /// check has them there always.
    fn lead_journal(&mut self, on: bool) {
        if self.mode == McuXlatMode::Check {
            return;
        }
        let j0 = tlb_index(JVA);
        let tlb = &mut self.dispatcher.regs.tlb[j0..j0 + JPAGES as usize];
        if on {
            self.under.copy_from_slice(tlb);
            self.journal_pages();
        } else {
            tlb.copy_from_slice(&self.under);
        }
    }

    /// The journal's pages in the TLB.
    fn journal_pages(&mut self) {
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
        self.mode == McuXlatMode::Check && journal_index(i)
    }

    /// The TLB emptied, the journal's pages kept.
    pub(crate) fn clear_tlb(&mut self) {
        for e in self.dispatcher.regs.tlb.iter_mut() {
            *e = TlbEntry::EMPTY;
        }
        self.mask.clear();
        if let Some(sh) = self.shadow.as_deref_mut() {
            sh.fill(TlbEntry::EMPTY);
        }
        self.stats.emptied += 1;
        self.map_journal();
    }

    /// With `mcu-lead.mask-check` on (`seed` not 0): the run about to start, a lead's (`lead`) or not, sees the TLB with
    /// no masking but, in a lead's, every entry that writes into the window (the arena's `[window.0, window.1)`) writing
    /// nothing: counted, and its first differences kept. The TLB with no masking is kept beside it from the first check
    /// on (`shadow`); the journal's pages a check holds always are not compared.
    fn check_mask(&mut self, lead: bool, window: (u64, u64)) {
        let tlb = &self.dispatcher.regs.tlb;
        let mask = &self.mask;
        let sh = self.shadow.get_or_insert_with(|| mask.plain(tlb).into_boxed_slice());
        let journal = self.mode == McuXlatMode::Check;
        let mut differ = None;
        for (i, (got, plain)) in tlb.iter().zip(sh.iter()).enumerate() {
            if journal && journal_index(i) {
                continue;
            }
            let mut want = *plain;
            let at = want.write.wrapping_add(want.addend);
            if lead && want.write != TlbEntry::NONE && at >= window.0 && at < window.1 {
                want.write = TlbEntry::NONE;
            }
            if *got != want {
                differ = Some((i, want, *got));
                break;
            }
        }
        let s = &mut self.mask.stats;
        s.checked += 1;
        s.lead_checked += u64::from(lead);
        if let Some((i, want, got)) = differ {
            s.differ += 1;
            if self.mask_first.len() < 4 {
                self.mask_first.push(alloc::format!(
                    "{} run {}: TLB entry {i} {got:?}, with no masking {want:?}",
                    if lead { "a lead's" } else { "a plain" },
                    s.checked
                ));
            }
        }
    }

    /// With `mcu-lead.mask-check` on: the masking turned at random between runs (one time in four), so the TLB's changes
    /// meet it in both states.
    fn shuffle_mask(&mut self, seed: u64) {
        if self.shuffle == 0 {
            self.shuffle = seed | 1;
        }
        let x = &mut self.shuffle;
        *x ^= *x << 13;
        *x ^= *x >> 7;
        *x ^= *x << 17;
        if x.is_multiple_of(4) {
            let tlb = &mut self.dispatcher.regs.tlb;
            if self.mask.masked() {
                self.mask.unmask(tlb);
            } else {
                self.mask.mask(tlb);
            }
        }
    }

    /// The fill at `i` made in the TLB with no masking too, where that is kept (`mcu-lead.mask-check`).
    fn shadow_fill(&mut self, i: usize) {
        if let Some(sh) = self.shadow.as_deref_mut() {
            sh[i] = self.dispatcher.regs.tlb[i];
        }
    }

    /// The counts as lines (`mcuxlat`).
    #[must_use]
    pub fn report(&self) -> String {
        let s = &self.dispatcher.stats;
        let x = &self.stats;
        let mut out = alloc::format!(
            "mcuxlat   {} block(s) made ({} away, {} instruction(s)), {} refused, {} dropped, {} stale; {} run(s) over {} \
             instruction(s), {} hop(s) ({} by the lookup), {} side exit(s) ({} at a run's first instruction), {} \
             entered at a resume point; {} cold, {} declined; TLB {} fill(s), {} for reads alone, {} refused, emptied {} \
             time(s); {} regime(s), {} code write(s), {} flush(es), {} code epoch(s) moved; {} block(s) checked by \
             content ({} changed, {} held back, {} given up), {} carried in, {} from a store\nmcuxlat   not tried:",
            s.made,
            s.made_away,
            s.insns,
            s.failed,
            s.dropped,
            s.stale,
            s.runs,
            s.steps,
            s.hops,
            self.dispatcher.looked(),
            s.sides,
            x.first_side,
            s.resumed,
            x.cold,
            x.declined,
            x.fills,
            x.read_only,
            x.unmapped,
            x.emptied,
            x.regimes,
            x.code_writes,
            x.flushes,
            x.revalidations,
            s.checked,
            s.changed,
            s.not_yet,
            s.given_up,
            s.carried,
            s.loaded,
        );
        for (why, n) in NO.iter().zip(x.no).filter(|w| w.1 != 0) {
            out.push_str(&alloc::format!(" {why} {n};"));
        }
        let mut made = String::new();
        let _ = self.dispatcher.exec.report(&mut made);
        for l in made.lines() {
            out.push_str(&alloc::format!(
                "\nmcuxlat   {}",
                l.trim_start_matches("xlat").trim_start()
            ));
        }
        if self.mode == McuXlatMode::Check {
            out.push_str(&alloc::format!(
                "\nmcuxlat   lockstep: {} run(s) checked ({} block entries in them), {} differ",
                self.checks.0,
                self.hops_checked,
                self.checks.1
            ));
            for l in &self.first {
                out.push_str("\nmcuxlat     ");
                out.push_str(l);
            }
        }
        let m = &self.mask.stats;
        out.push_str(&alloc::format!(
            "\nmcuxlat   the window's writes in the leads' runs: masked {} time(s) ({} entr(ies) in all), put back {} \
             time(s); {} filled while masked, {} kept write(s) cleared as code; {} window entr(ies) now, {}",
            m.masks,
            m.entries,
            m.unmasks,
            m.masked_fills,
            m.retagged,
            self.mask.indexes().count(),
            if self.mask.masked() { "masked" } else { "not masked" },
        ));
        if m.checked != 0 {
            out.push_str(&alloc::format!(
                "\nmcuxlat   the masking checked: {} run(s) ({} in leads), {} differ",
                m.checked,
                m.lead_checked,
                m.differ
            ));
            for l in &self.mask_first {
                out.push_str("\nmcuxlat     ");
                out.push_str(l);
            }
        }
        let mut ends: Vec<_> = self.dispatcher.ends.iter().collect();
        ends.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        out.push_str("\nmcuxlat   blocks ended by:");
        for (why, n) in ends {
            out.push_str(&alloc::format!(" {why} {n};"));
        }
        out
    }
}

impl TikuNode {
    /// Sets the MCU's translator to `mode`: off drops it with its code's marks, on or checking makes one if there is
    /// none. The same mode again changes nothing.
    ///
    /// # Errors
    ///
    /// No executor for this host, or no arena of the translator's span.
    pub fn set_mcu_xlat(&mut self, mode: McuXlatMode) -> Result<(), String> {
        if self.mcu_xlat_mode() == mode {
            return Ok(());
        }
        let setup = McuXlatSetup {
            stands: self.fab.levers.xlat_stands.mcu,
            makings: self.fab.levers.xlat_makings.mcu,
            ..McuXlatSetup::default()
        };
        self.set_mcu_xlat_with(mode, setup)
    }

    /// [`TikuNode::set_mcu_xlat`] with its blocks made as `setup` says: a new translator whatever there was.
    ///
    /// # Errors
    ///
    /// As [`TikuNode::set_mcu_xlat`]'s.
    pub fn set_mcu_xlat_with(&mut self, mode: McuXlatMode, setup: McuXlatSetup) -> Result<(), String> {
        self.mcu_xlat = None;
        self.xlat_refused = None;
        let f = &mut *self.fab;
        f.code.off(&mut f.stores);
        if mode == McuXlatMode::Off {
            return Ok(());
        }
        let exec = match mcu_executor(self.spawn.as_ref().filter(|_| !setup.here), &setup) {
            Ok(e) => e,
            Err(why) => {
                self.xlat_refused = Some(why.clone());
                return Err(why);
            }
        };
        let x = McuXlat::new(f, exec, mode, &setup)?;
        f.code.on(&mut f.stores, x.owner);
        self.mcu_xlat = Some(Box::new(x));
        Ok(())
    }

    /// The MCU's translator carried in from another machine (`crate::xlat_caches`) in place of this node's own, its
    /// code pages marked afresh; whether it was taken.
    pub(crate) fn mcu_xlat_put(&mut self, mut x: Box<McuXlat>) -> bool {
        let Some(own) = self.mcu_xlat.as_deref() else {
            return false;
        };
        if !x.carried_in(own) {
            return false;
        }
        let f = &mut *self.fab;
        f.code.on(&mut f.stores, x.owner);
        self.mcu_xlat = Some(x);
        true
    }

    /// The MCU's translator given up for another machine: the node interprets after, its code pages off.
    pub(crate) fn mcu_xlat_take(&mut self) -> Option<Box<McuXlat>> {
        let x = self.mcu_xlat.take()?;
        let f = &mut *self.fab;
        f.code.off(&mut f.stores);
        Some(x)
    }

    /// The blocks the MCU's translator holds.
    pub(crate) fn mcu_xlat_blocks(x: &McuXlat) -> usize {
        x.dispatcher.len()
    }

    /// The MCU's translator's makings and compiles in flight.
    pub(crate) fn mcu_xlat_queued(&self) -> usize {
        self.mcu_xlat.as_deref().map_or(0, |x| x.dispatcher.exec.in_flight())
    }

    /// Waits up to `budget_us` for the MCU's translator's makings in flight, takes back those done (their code
    /// checked against the memory as it stands); the makings still in flight.
    pub(crate) fn mcu_xlat_settle(&mut self, budget_us: u64) -> usize {
        let Some(x) = self.mcu_xlat.as_deref_mut() else {
            return 0;
        };
        let left = x.dispatcher.exec.settle(budget_us);
        let src = source::NodeSrc {
            f: &self.fab,
            windows: &x.windows,
            stops: &x.stops,
        };
        x.dispatcher.collect(&src);
        left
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
        Some(ngfxe_xlat_arm::dispatch::records_bytes::<Ti925t>(
            &x.dispatcher.records(),
        ))
    }

    /// How many records the MCU's translator holds for a store, counted without making them (0 without a translator).
    pub(crate) fn mcu_xlat_records(&self) -> usize {
        self.mcu_xlat.as_deref().map_or(0, |x| x.dispatcher.record_count())
    }

    /// Whether the MCU's translator reads a store's part `bytes` (the wire's version and the guest's tag, its records
    /// whole); true without a translator (the part is passed over).
    pub(crate) fn mcu_xlat_reads(&self, bytes: &[u8]) -> bool {
        self.mcu_xlat.is_none() || ngfxe_xlat_arm::dispatch::records_of::<Ti925t>(bytes).is_some()
    }

    /// A store's records taken by the MCU's translator, each compiled between its runs and checked by content at its
    /// first entry; whether it read them (another build's or another guest's are refused whole).
    pub(crate) fn mcu_xlat_take_store(&mut self, bytes: &[u8]) -> bool {
        let Some(x) = self.mcu_xlat.as_deref_mut() else {
            return false;
        };
        match ngfxe_xlat_arm::dispatch::records_of::<Ti925t>(bytes) {
            Some(recs) => {
                x.dispatcher.preload(recs);
                true
            }
            None => false,
        }
    }

    /// How the MCU's code runs now ([`McuXlatMode::Off`] with no translator).
    #[must_use]
    pub fn mcu_xlat_mode(&self) -> McuXlatMode {
        self.mcu_xlat.as_deref().map_or(McuXlatMode::Off, |x| x.mode)
    }

    /// The translator's counts as lines, when there is one.
    #[must_use]
    pub fn mcu_xlat_report(&self) -> Option<String> {
        self.mcu_xlat.as_deref().map(McuXlat::report)
    }

    /// What the masking of the window's writes in the leads' runs did (`mcu_xlat`'s `mask`), when there is a
    /// translator.
    #[must_use]
    pub fn mcu_xlat_mask(&self) -> Option<MaskStats> {
        self.mcu_xlat.as_deref().map(|x| x.mask.stats)
    }

    /// The lockstep's verdict so far: runs checked and differing, the leads checked among them (`crate::mcu_lead`; none
    /// without a checking translator).
    #[must_use]
    pub fn mcu_xlat_checks(&self) -> Option<(u64, u64)> {
        let (leads, differ) = self.mcu_lead.stats.checks;
        self.mcu_xlat
            .as_deref()
            .filter(|x| x.mode == McuXlatMode::Check)
            .map(|x| (x.checks.0 + leads, x.checks.1 + differ))
    }
}

/// The desktop's executor, its blocks made and compiled on `spawn`'s threads (the host's, as the builder lent them) when
/// given, else on the machine's; no Cranelift optimisation passes, since the blocks' IR comes cleaned up (measured on the
/// ARM7TDMI's).
#[cfg(not(target_arch = "wasm32"))]
fn mcu_executor(spawn: Option<&ngfxe_emu_core::build::Spawner>, setup: &McuXlatSetup) -> Result<Exec, String> {
    let _ = setup;
    let opts = ngfxe_xlat_native::NativeOptions {
        opt_level: "none",
        ..ngfxe_xlat_native::NativeOptions::default()
    };
    match spawn {
        Some(s) => ngfxe_xlat_native::Native::background(opts, None, &|job| s.spawn(job)),
        None => ngfxe_xlat_native::Native::new(opts),
    }
}

/// The browser's executor: the run-time wasm executor over the module's own memory, its blocks compiled in the core's
/// worker and made on the second worker when the worker's script started one (the maker's side is
/// `crate::xlat_maker`), else in the core's worker.
#[cfg(target_arch = "wasm32")]
fn mcu_executor(spawn: Option<&ngfxe_emu_core::build::Spawner>, setup: &McuXlatSetup) -> Result<Exec, String> {
    let _ = spawn;
    let host = ngfxe_xlat_wasm::js::JsHost::<Ti925t>::new().map_err(|_| String::from("no WebAssembly here"))?;
    Ok(ngfxe_xlat_wasm::exec::WasmExec::new(
        host,
        ngfxe_xlat_wasm::exec::WasmOptions {
            here_after: setup.stands,
            ..ngfxe_xlat_wasm::exec::WasmOptions::default()
        },
    ))
}
