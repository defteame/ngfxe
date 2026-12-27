// SPDX-License-Identifier: MPL-2.0

//! The MCU's code translated: `ngfxe-xlat-arm`'s blocks of the TI915T, run inside the MCU's stretches
//! (`crate::node`'s `stretch`), where the node's steps have nothing to do at their ends, and leaving the core and every
//! count as the interpreter's instructions would. The speed switch [`crate::levers::MCU_XLAT`]; a run-time switch,
//! never state.
//!
//! **Code** is a page of virtual addresses that the tables map to a NOR die, or to RAM that User may read and not write,
//! as the software maps a program it has loaded; read through the tables as they stand at a look (`look`). A page of the
//! RAM that a program can write itself is no code: what it runs there is the interpreter's. The RAM's pages of code are
//! watched whole while they are code, so the interpreter makes every write there, and the blocks it meets go before the
//! next instruction. Code the tables gain after a look is asked for where the core first runs in it.
//!
//! Blocks are keyed by their virtual address, and a block is right as long as the table words that map its pages are:
//! those words are kept with their values and their places marked as code ([`crate::code`]), so a write there compares
//! them. One that changes a word has the tables looked at again before the next run, once they stay as they are
//! ([`SETTLE`]): the pages no longer mapped as they were take their own blocks with them, and no others. While the core's TLB holds a page of code otherwise than the
//! tables say it, the core runs that one, and no block runs until the entry is dropped.
//!
//! A block's own fetches put nothing into the core's TLB. So where software changes the entry of a page of code and calls
//! the page again before it empties the TLB, the blocks may run the new page where the interpreter, whose fetches filled
//! the TLB, still runs the old one. The processor promises neither: what its TLB holds of a changed entry is unknown until
//! software empties it.
//!
//! **Privilege**: User reads some of the NOR's pages and the privileged modes others, so each has a dispatcher with its
//! own windows and blocks ([`Side`]).
//!
//! **Memory**: a soft TLB maps 4 KiB pages of virtual addresses to the arena of the NOR, the SDRAM and the on-chip RAM.
//! It is filled from what the core's own TLB holds ([`ngfxe_cpu_arm::PageMmu::held_page`]), so a block never reaches a
//! page the interpreter would have to walk for, and for data the core's TLB is the interpreter's at every instruction. The
//! software changes the domains' register thousands of times a second and comes back to the same few values, so each
//! value keeps a TLB of its own ([`Context`]); all of them empty when the core's does.
//!
//! **Ahead of the DSP** ([`crate::lead`]) the blocks run with the switch [`crate::levers::MCU_LEAD_BLOCKS`]: each store's
//! place, old value and width goes to a journal in the arena's tail before the store, and from there to the lead's when
//! the run ends. The instructions run once more after a set-back note nothing.
//!
//! The lockstep ([`McuXlatMode::Check`]): a run's blocks journal each write in the arena's tail and each block's entry;
//! the run is undone, the interpreter runs the same instructions, and the core at every entry and at the end, the
//! counts and the memory written are compared. The interpreter's result stands.
//!
//! Parts: `look` (the windows, the front end's view of the machine, the TLB's fills), `run` (the runs and their
//! landing), `check` (the lockstep).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_arm::TablePage;
use ngfxe_emu_bus::Region;
use ngfxe_emu_core::StoreId;
use ngfxe_xlat::exec::Executor;
use ngfxe_xlat::mem::TlbEntry;
use ngfxe_xlat_arm::dispatch::listed::{lists_bytes, lists_of};
use ngfxe_xlat_arm::dispatch::{DispatchOptions, Dispatcher};
use ngfxe_xlat_arm::front::Window;
use ngfxe_xlat_arm::ti915t::{ARENA, Ti915t};
use ngfxe_xlat_arm::ti925t::guest::{JENTRY, JPAGES, JVA, PAGE, Regs, TLB_N};

use crate::fabric::Fab;
use crate::mcu_xlat_setup::{McuXlatMode, McuXlatSetup};
use crate::node::Wd2Node;
use crate::xlat_profile::MCU;

/// The translator's sides, each with blocks and a list of its own.
pub(crate) const SIDES: usize = 3;
/// Those with a kept list.
pub(crate) const LISTED: usize = 2;
/// The program's own side.
const OWN: usize = 2;
/// The tries in a page before it counts as code of the program's own, and those between two more questions.
const OWN_TRIES: u32 = 8;
const OWN_AGAIN: u32 = 4096;
/// The pages tried that it counts the tries of (by address), and those the program has at most.
const OWN_MET: usize = 256;
const OWN_PAGES: usize = 1024;
/// The pages turned to data while the program is away that say it won't come back.
const OWN_LEFT: u32 = 8;

/// A page of the program's own code.
struct OwnPage {
    va: u32,
    /// Its place in the arena.
    at: u32,
    page: TablePage,
    /// The places of the tables' words that map it.
    words: (u32, Option<u32>),
}

/// The program that runs code of its own in pages only its domain opens (User may not read them by their access bits; the
/// domain is a manager's while it runs). Its User code has a side of its own, taken while the domains' register and the
/// tables' words for its pages are what they were when the pages were met: software that moves programs in and out of
/// one place writes those words at each change of program, and the blocks stay for the program's next turn. A page written
/// where its blocks' code lies while the program is away, or often, holds data now: it is let go, and with
/// [`OWN_LEFT`] of them the program, whose places the software has given to another.
#[derive(Default)]
struct Program {
    /// [`McuXlatSetup::program`].
    gone: u64,
    /// The domains' register while it runs, and the MMU's regime.
    dacr: Option<u32>,
    regime: Regime,
    /// Its pages, by address.
    pages: Vec<OwnPage>,
    /// The tables' words that map them: their places in the arena and their values.
    words: Vec<(u32, u32)>,
    /// Whether each of them has its value.
    here: bool,
    /// One was written: what the core's TLB holds of the pages is to be asked before the next run, unless it was emptied
    /// since (the count of its flushes then); and the TLB's changes when that was asked last.
    ask: Option<u64>,
    asked: Option<(u64, u64)>,
    /// The tries in pages not taken, by address.
    met: Vec<(u32, u32)>,
    /// The core's count when a run of its code passed the checks last.
    last: u64,
    /// Tries outside its pages, and those while it was away.
    other: u64,
    away: u64,
    /// The changes of the words' answer, the runs that waited for the TLB, the programs met.
    turns: u64,
    waits: u64,
    met_programs: u64,
    /// The pages turned to data since it went away, and all of them.
    left: u32,
    data: u64,
}

impl Program {
    /// Lets the program go; the next look at the tables lets its pages and blocks go.
    fn forget(&mut self) {
        *self = Program {
            gone: self.gone,
            other: self.other,
            away: self.away,
            turns: self.turns,
            waits: self.waits,
            met_programs: self.met_programs,
            data: self.data,
            ..Program::default()
        };
    }
}

/// Whether domain `d` is a manager under `dacr`: no access bit counts.
const fn manager(dacr: u32, d: u8) -> bool {
    dacr >> (2 * d as u32) & 3 == 3
}

mod check;
mod look;
mod run;
mod sources;

/// The executor: the desktop's (Cranelift), or the browser's (wasm made at run time).
#[cfg(not(target_arch = "wasm32"))]
type Exec = ngfxe_xlat_native::Native<Ti915t>;
/// The executor: the desktop's (Cranelift), or the browser's (wasm made at run time).
#[cfg(target_arch = "wasm32")]
type Exec = ngfxe_xlat_wasm::exec::WasmExec<Ti915t, ngfxe_xlat_wasm::js::JsHost<Ti915t>>;

/// Where the blocks' journal lies in the arena, the lockstep's and a lead run's: its last 64 KiB.
const JPHYS: usize = ARENA - 0x1_0000;

/// How many blocks may be away for a kept list's next to go ahead of its first meeting, the run's own among them, on
/// either side: in the browser as few as of the DSP's (`dsp_xlat::AHEAD`), whose makers they share.
const AHEAD: usize = if cfg!(target_arch = "wasm32") { 2 } else { 8 };

/// The time from one turn of theirs to the next in the core's count, 256 a second, as the DSP's.
const AHEAD_EVERY: u64 = 8 * crate::MCU_HZ / 256;

/// The pages outside the windows it remembers to have asked the tables for.
const ASKED: usize = 16;

/// How long the tables' words for the code stay as they are before the tables are looked at again, in the core's count:
/// software changes them a word at a time, a few hundred instructions apart, and a look at all of them costs more than
/// the interpreter takes for ten thousands.
const SETTLE: u64 = 4096;

/// The domains' register values a side keeps a TLB for.
const CONTEXTS: usize = 8;

/// The reasons a run is not tried, in [`XStats::no`]'s order.
const NO: [&str; 6] = [
    "an interrupt to take",
    "instructions fetched before a change of the regime",
    "fewer instructions than a block needs",
    "a domain the code cannot be read through",
    "the tables' words for the code changed",
    "a flash chip that holds code is busy",
];

/// What the translator did and why it did not (this process's counts, never state).
#[derive(Clone, Debug, Default)]
struct XStats {
    /// Runs not tried, by reason ([`NO`]).
    no: [u64; NO.len()],
    /// Tries with no block ready.
    cold: u64,
    /// Tries at an instruction no block takes.
    refused: u64,
    /// Tries outside the code's pages.
    outside: u64,
    /// Runs that left at their first instruction's side exit.
    first_side: u64,
    /// TLB fills; of them those a run took up at once (the core's TLB held the page already).
    fills: u64,
    retried: u64,
    /// Fills refused: a device, a hole, a page the core's TLB does not hold.
    unmapped: u64,
    /// Writes that met a block's code.
    code_writes: u64,
    /// Writes that met the tables' words for the code, and those that changed one.
    table_writes: u64,
    remaps: u64,
    /// The tables looked at; the code's pages found gone or mapped elsewhere, whose blocks go with them.
    looks: u64,
    gone: u64,
    /// The whole code changed with no write to show where: the blocks kept and checked by content.
    revalidations: u64,
    /// Contexts taken up, and emptied.
    switches: u64,
    emptied: u64,
    /// Entries dropped alone: a die's, which no longer answers its reads with the array.
    die_entries: u64,
    /// Runs that took the last checks' word ([`Standing`]).
    again: u64,
    /// The places that came to ask the run's devices, and those given up ([`sources`]); the reads asked for in a run, and
    /// those answered.
    places: u64,
    given_up: u64,
    asked: u64,
    answered: u64,
}

/// What the checks before a run ([`Wd2Node::xlat_try`]) rest on that a run or the interpreter can move, by counts that
/// move with it: the MMU's regime and what its TLB holds, and the MCU's view. The code written they look at besides is
/// asked for at each run; the breakpoints, a load and another machine's blocks are set between stretches, and end what
/// was found themselves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Standing {
    mmu: (u32, u64),
    view: u64,
}

/// Pages of virtual addresses that lie one behind another in the arena: `[va, end)` at `at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seg {
    va: u32,
    end: u32,
    at: u32,
}

/// What a context's TLB rests on beside the domains' register: any of them moved, it empties.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stamp {
    flushes: u64,
    dropped: u64,
    /// The changes of the MCU's view but the dies' answers ([`Dies`]).
    view: u64,
    look: u64,
    fcse: u32,
}

/// The NOR dies under the TLBs' entries. A die that programs, erases or is asked for its status answers its reads itself
/// and its region is a device's until it is done; the array is as it was, so only the entries of its own pages fall.
#[derive(Default)]
struct Dies {
    /// Where each die lies in the arena: `[at, at + len)`.
    at: Vec<(u32, u32)>,
    /// The dies whose regions answer with the array, a bit each.
    direct: u8,
    /// The view's regions when they were last compared.
    regions: Vec<Region>,
}

impl Dies {
    /// The dies of `f`, whose code pages are on ([`crate::code`]): off, no store has a place.
    fn new(f: &Fab) -> Dies {
        Dies {
            at: f.mem.banks.iter().filter_map(|&(s, _)| f.code.place(s)).collect(),
            ..Dies::default()
        }
    }

    /// The die arena offset `at` lies in.
    fn of(&self, at: u32) -> Option<usize> {
        self.at.iter().position(|&(lo, len)| at.wrapping_sub(lo) < len)
    }

    /// Reads the view's regions again; whether anything moved but what the dies answer their reads with.
    fn follow(&mut self, f: &Fab) -> bool {
        let now = f.view.regions();
        let die = |r: &Region| {
            r.backing
                .and_then(|b| f.mem.banks.iter().position(|&(s, _)| s == b.store))
        };
        let same = now.len() == self.regions.len()
            && now
                .iter()
                .zip(&self.regions)
                .all(|(n, o)| n == o || (die(n).is_some() && Region { kind: o.kind, ..*n } == *o));
        self.regions.clear();
        self.regions.extend_from_slice(now);
        self.direct = !0;
        for r in now.iter().filter(|r| r.kind != ngfxe_emu_bus::kind::FLASH) {
            if let Some(k) = die(r) {
                self.direct &= !(1 << k);
            }
        }
        !same
    }
}

/// A page a context's TLB makes no entry of: a device's, a hole's, or one the regime does not let be read.
#[derive(Clone, Copy)]
struct Apart {
    /// The page, and the context's count of clears when it was found.
    va: u32,
    clears: u32,
    /// Where it lies, if it may be read.
    pa: Option<u32>,
}

/// A value of the domains' register with its TLB (in a register file, the executor's one way to a TLB).
struct Context {
    dacr: u32,
    /// Whether the code's domains can be read through.
    ok: bool,
    stamp: Stamp,
    /// Its register file while another context's is the dispatcher's; that one's place while its own is.
    regs: Box<Regs>,
    /// The pages with no entry to make, direct-mapped.
    none: [Apart; 64],
    clears: u32,
    /// The TLB's entries of the dies' pages, a bit each, and the dies that answered with the array when it was last
    /// taken up: no other die has an entry.
    nor: [u64; TLB_N / 64],
    direct: u8,
}

impl Context {
    /// Where `va` lies, in a page found to have no entry to make and to be readable, while the context stands.
    #[inline]
    fn apart(&self, va: u32) -> Option<u32> {
        let a = &self.none[tlb_index(va) & 63];
        let page = va & !0xFFF;
        let pa = a.pa.filter(|_| a.va == page && a.clears == self.clears)?;
        Some(pa | (va - page))
    }

    /// Follows the dies' answers to `dies`: the entries of those that stopped answering with the array dropped from
    /// `regs`, the pages found without an entry asked again where one began to. How many entries fell.
    fn follow(&mut self, regs: &mut Regs, dies: &Dies) -> u64 {
        let gone = self.direct & !dies.direct;
        if dies.direct & !self.direct != 0 {
            self.clears = self.clears.wrapping_add(1);
        }
        self.direct = dies.direct;
        let mut n = 0;
        if gone == 0 {
            return n;
        }
        for (w, bits) in self.nor.iter_mut().enumerate() {
            let mut left = *bits;
            while left != 0 {
                let b = left.trailing_zeros();
                left &= left - 1;
                let e = &mut regs.tlb[w * 64 + b as usize];
                if dies
                    .of(e.read.wrapping_add(e.addend) as u32)
                    .is_some_and(|k| gone >> k & 1 != 0)
                {
                    *e = TlbEntry::EMPTY;
                    *bits &= !(1 << b);
                    n += 1;
                }
            }
        }
        n
    }
}

/// The blocks of User's code or of the privileged modes'.
struct Side {
    dispatcher: Dispatcher<Exec, Ti915t>,
    /// The NOR's pages this privilege reads, and their runs of virtual addresses.
    segs: Vec<Seg>,
    windows: Vec<Window>,
    /// The domains of those pages, a bit each.
    domains: u16,
    contexts: Vec<Context>,
    /// The context whose register file the dispatcher has.
    at: usize,
    /// The next context to replace.
    next: usize,
    places: sources::Places,
}

/// The translator's part of the node. Not state.
pub(crate) struct McuXlat {
    mode: McuXlatMode,
    /// The places that read an empty SOURCE or a timer are learnt, and read it in their blocks ([`sources`]): not in
    /// the lockstep, which makes each of a run's reads once more.
    sources: bool,
    /// The arena's owner (the first NOR die).
    owner: StoreId,
    /// The sides: User, the privileged modes.
    sides: [Side; SIDES],
    prog: Program,
    /// The view's generation, its changes but the dies' answers, and the NOR regions the windows rest on.
    view_gen: u64,
    moves: u64,
    dies: Dies,
    shape: Vec<[u32; 4]>,
    /// The dies that hold a block's code or literals, a bit each.
    coded: u8,
    /// The MMU's control, table base and process id the windows rest on (`None`: to be looked at).
    regime: Option<Regime>,
    /// The tables' words that map the windows' pages: their places in the arena and their values.
    words: Vec<(u32, u32)>,
    /// The core's count when one of them last changed, until the tables are looked at again ([`SETTLE`]).
    changed: Option<u64>,
    /// The RAM's pages of code, by place in the arena, and the domains of the NOR's.
    ram: Vec<u32>,
    nor_domains: u16,
    /// The pages asked for code last, with the count of the TLB's changes then ([`Wd2Node::xlat_new_code`]).
    asked: [(u32, u64); ASKED],
    /// The pages of code the core's TLB holds as the tables no longer say them ([`look::Look::stale`]): no run while it
    /// does; and the TLB's changes and the regime when that was asked last.
    stale: Vec<(u32, TablePage)>,
    stale_at: (u64, Regime),
    /// The looks so far.
    look: u64,
    /// The sides the checks last let run (a bit each), and what they rested on: a run of theirs asks no more while it
    /// stands.
    passed: (Standing, u8),
    /// The core's count at the last turn of a list's next block ([`AHEAD`]).
    ahead_at: u64,
    stats: XStats,
    /// Runs checked and differing, the block entries checked in them, the first differences.
    checks: (u64, u64),
    hops_checked: u64,
    first: Vec<String>,
    /// Where the runs left (0, with the access's page) and why none started (1 cold, 2 refused, 3 another reason), and
    /// how often, where asked.
    why: u8,
    sites: Option<alloc::collections::BTreeMap<(u8, u32, u32), u64>>,
}

/// The MMU's control, table base and process id.
type Regime = (u32, u32, u32);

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

/// Empties a register file's TLB, the journal's pages put there for a check.
fn clear_tlb(regs: &mut Regs, check: bool) {
    regs.tlb.fill(TlbEntry::EMPTY);
    if check {
        for p in 0..JPAGES {
            let va = JVA + (p << PAGE);
            regs.tlb[tlb_index(va)] = TlbEntry {
                read: u64::from(va),
                write: u64::from(va),
                addend: (JPHYS as u64 + (u64::from(p) << PAGE)).wrapping_sub(u64::from(va)),
            };
        }
    }
}

impl Side {
    fn new(exec: Exec, check: bool, setup: &McuXlatSetup) -> Side {
        let opts = DispatchOptions {
            hot: setup.hot.max(1),
            journal: check,
            widths: exec.caps().widths,
            follow: setup.follow,
            resumes: setup.resumes,
            ..DispatchOptions::default()
        };
        Side {
            dispatcher: Dispatcher::new(exec, opts),
            segs: Vec::new(),
            windows: Vec::new(),
            domains: 0,
            contexts: Vec::new(),
            at: 0,
            next: 0,
            places: Default::default(),
        }
    }

    /// Takes up the context of `dacr` as `stamp` says it must stand; whether the code can be read under it.
    fn take_up(&mut self, dacr: u32, stamp: Stamp, dies: &Dies, check: bool, st: &mut XStats) -> bool {
        if self.contexts.get(self.at).is_none_or(|c| c.dacr != dacr) {
            st.switches += 1;
            let i = match self.contexts.iter().position(|c| c.dacr == dacr) {
                Some(i) => i,
                None => {
                    let ok = (0..16).all(|d| self.domains >> d & 1 == 0 || dacr >> (2 * d) & 1 != 0);
                    let mut c = Context {
                        dacr,
                        ok,
                        stamp: Stamp::default(),
                        regs: Regs::boxed(),
                        // no page begins at 1
                        none: [Apart {
                            va: 1,
                            clears: 0,
                            pa: None,
                        }; 64],
                        clears: 0,
                        nor: [0; TLB_N / 64],
                        direct: dies.direct,
                    };
                    if self.contexts.is_empty() {
                        // the dispatcher's own register file is the first context's
                        clear_tlb(&mut self.dispatcher.regs, check);
                        c.stamp = stamp;
                        self.contexts.push(c);
                        self.at = 0;
                        return ok;
                    }
                    if self.contexts.len() < CONTEXTS {
                        self.contexts.push(c);
                        self.contexts.len() - 1
                    } else {
                        self.next = (self.next + 1) % CONTEXTS;
                        if self.next == self.at {
                            self.next = (self.next + 1) % CONTEXTS;
                        }
                        self.contexts[self.next] = c;
                        self.next
                    }
                }
            };
            core::mem::swap(&mut self.dispatcher.regs, &mut self.contexts[self.at].regs);
            core::mem::swap(&mut self.dispatcher.regs, &mut self.contexts[i].regs);
            self.at = i;
        }
        let c = &mut self.contexts[self.at];
        if c.stamp != stamp {
            c.stamp = stamp;
            c.clears = c.clears.wrapping_add(1);
            c.nor = [0; TLB_N / 64];
            c.direct = dies.direct;
            st.emptied += 1;
            clear_tlb(&mut self.dispatcher.regs, check);
        } else if c.direct != dies.direct {
            st.die_entries += c.follow(&mut self.dispatcher.regs, dies);
        }
        c.ok
    }

    /// Forgets every context (their domains' answers with them); the dispatcher keeps its register file.
    fn forget(&mut self) {
        self.contexts.clear();
        self.at = 0;
        self.next = 0;
    }

    /// Where virtual address `va`'s page lies in the arena, if it is one of the windows'.
    fn place(&self, va: u32) -> Option<u32> {
        let i = self.segs.partition_point(|s| s.va <= va).checked_sub(1)?;
        let s = self.segs.get(i)?;
        (va < s.end).then(|| s.at + (va - s.va))
    }
}

impl McuXlat {
    /// A translator over the node's arena in `mode`, its blocks made and compiled by `execs`.
    ///
    /// # Errors
    ///
    /// No arena of the guest's span, or one whose tail holds a store.
    fn new(f: &Fab, execs: [Exec; SIDES], mode: McuXlatMode, setup: &McuXlatSetup) -> Result<Box<McuXlat>, String> {
        let owner = f.mem.banks.first().ok_or_else(|| String::from("no NOR die"))?.0;
        let a = f
            .mem
            .stores
            .arena_of(owner)
            .ok_or_else(|| String::from("no arena of the MCU's stores"))?;
        let end = a.parts.iter().map(|p| p.1 + p.2).max().unwrap_or(0);
        if a.owner != owner || a.span != ARENA || end > JPHYS {
            return Err(alloc::format!(
                "the MCU's arena is not the translator's span: {} bytes, its stores' end {end}",
                a.span
            ));
        }
        let check = mode == McuXlatMode::Check;
        Ok(Box::new(McuXlat {
            mode,
            sources: setup.sources && !check,
            owner,
            sides: execs.map(|e| Side::new(e, check, setup)),
            prog: Program {
                gone: setup.program,
                ..Program::default()
            },
            view_gen: u64::MAX,
            moves: 0,
            dies: Dies::default(),
            shape: Vec::new(),
            coded: 0,
            regime: None,
            words: Vec::new(),
            changed: None,
            ram: Vec::new(),
            nor_domains: 0,
            asked: [(u32::MAX, 0); ASKED],
            stale: Vec::new(),
            stale_at: Default::default(),
            look: 0,
            passed: Default::default(),
            ahead_at: 0,
            stats: XStats::default(),
            checks: (0, 0),
            hops_checked: 0,
            first: Vec::new(),
            why: 0,
            sites: setup.sites.then(Default::default),
        }))
    }

    /// The sides' lists of the blocks they made, as a profile's part (`ngfxe_xlat_arm::dispatch::listed`).
    pub(crate) fn lists(&self) -> Vec<u8> {
        let d: [_; LISTED] = core::array::from_fn(|i| &self.sides[i].dispatcher);
        lists_bytes(&d.map(Dispatcher::list), d.map(Dispatcher::listed_keys).iter().sum())
    }

    /// Keeps such lists from here on, those of `part` on them already.
    pub(crate) fn keep_lists(&mut self, part: &[u8]) {
        for (s, l) in self.sides.iter_mut().zip(lists_of::<LISTED>(part)) {
            s.dispatcher.keep_list(&l);
        }
    }

    /// Takes the place of `own`, this node's translator, as another machine's carried in: its blocks kept, each checked
    /// by content at its next entry; what it followed of its machine read again from this one.
    fn carried_in(&mut self, own: &McuXlat) -> bool {
        if self.mode != own.mode || self.owner != own.owner {
            return false;
        }
        for (s, o) in self.sides.iter_mut().zip(&own.sides) {
            s.dispatcher.opts = o.dispatcher.opts;
            s.dispatcher.carried_in();
            s.forget();
        }
        self.sources = own.sources;
        self.view_gen = u64::MAX;
        self.passed = Default::default();
        self.regime = None;
        self.changed = None;
        self.stale.clear();
        self.words.clear();
        self.prog.forget();
        true
    }

    /// Whether every die that holds a block answers its reads with the array.
    #[inline]
    fn dies_answer(&self, f: &Fab) -> bool {
        f.d.nor
            .iter()
            .enumerate()
            .all(|(k, a)| self.coded >> k & 1 == 0 || a.want_kind() == ngfxe_emu_bus::kind::FLASH)
    }

    /// The counts as lines (`mcuxlat`).
    #[must_use]
    pub(crate) fn report(&self) -> String {
        let x = &self.stats;
        let mut out = String::new();
        for (name, side) in ["User", "privileged", "program"].iter().zip(&self.sides) {
            let s = &side.dispatcher.stats;
            out.push_str(&alloc::format!(
                "mcuxlat   {name}: {} window(s) of {} KiB, {} block(s) made ({} away, {} instruction(s)), {} refused, \
                 {} dropped, {} stale; {} run(s) over {} instruction(s), {} hop(s) ({} by the lookup), {} side \
                 exit(s), {} entered at a resume point; {} block(s) checked by content ({} changed), {} carried in; {} \
                 made by a list, {} of them ahead of the first meeting, {} of its entries unlike the code\n",
                side.windows.len(),
                side.windows.iter().map(|w| (w.end - w.base) >> 10).sum::<u32>(),
                s.made,
                s.made_away,
                s.insns,
                s.failed,
                s.dropped,
                s.stale,
                s.runs,
                s.steps,
                s.hops,
                side.dispatcher.looked(),
                s.sides,
                s.resumed,
                s.checked,
                s.changed,
                s.carried,
                s.listed,
                s.ahead,
                s.unlike,
            ));
        }
        out.push_str(&alloc::format!(
            "mcuxlat   {} cold, {} at a refused instruction, {} outside the code's pages, {} left at a run's first \
             instruction, {} run(s) on the last checks' word; TLB {} fill(s) ({} taken up at once), {} refused; {} \
             context(s) taken up, {} emptied, {} \
             entries of a flash chip dropped alone; {} code write(s), {} table write(s), {} remap(s), {} look(s), {} \
             page(s) of code gone, {} code epoch(s); {} place(s) found to read an empty source or a timer, {} \
             given up, {} of their {} read(s) made in a block\nmcuxlat   not tried:",
            x.cold,
            x.refused,
            x.outside,
            x.first_side,
            x.again,
            x.fills,
            x.retried,
            x.unmapped,
            x.switches,
            x.emptied,
            x.die_entries,
            x.code_writes,
            x.table_writes,
            x.remaps,
            x.looks,
            x.gone,
            x.revalidations,
            x.places,
            x.given_up,
            x.answered,
            x.asked,
        ));
        let p = &self.prog;
        if p.gone != 0 {
            out.push_str(&alloc::format!(
                " program: {} page(s) of {:#010x?} by {} word(s), {} program(s) met, {} turn(s), {} wait(s) for the TLB, \
                 {} page(s) turned to data, {} tries outside its pages and {} while it was away;",
                p.pages.len(),
                p.dacr,
                p.words.len(),
                p.met_programs,
                p.turns,
                p.waits,
                p.data,
                p.other,
                p.away
            ));
        }
        for (why, n) in NO.iter().zip(x.no).filter(|w| w.1 != 0) {
            out.push_str(&alloc::format!(" {why} {n};"));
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
        if let Some(m) = &self.sites {
            let mut v: Vec<_> = m.iter().collect();
            v.sort_by(|a, b| b.1.cmp(a.1));
            for ((k, pc, pa), n) in v.into_iter().take(60) {
                out.push_str(&alloc::format!("\nmcuxlat   site {k} {pc:#010x} {pa:#010x} {n}"));
            }
        }
        for side in &self.sides {
            let mut ends: Vec<_> = side.dispatcher.ends.iter().collect();
            ends.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            out.push_str("\nmcuxlat   blocks ended by:");
            for (why, n) in ends {
                out.push_str(&alloc::format!(" {why} {n};"));
            }
        }
        out
    }
}

impl Wd2Node {
    /// Sets the MCU's translator to `mode`, its blocks made as `setup` says: a new translator whatever there was, and
    /// off drops it with its code's marks.
    ///
    /// # Errors
    ///
    /// No executor for this host, or no arena of the translator's span.
    pub fn set_mcu_xlat(&mut self, mode: McuXlatMode, setup: McuXlatSetup) -> Result<(), String> {
        if let Some(x) = self.mcu_xlat.take() {
            self.xlat_parts[MCU] = x.lists();
        }
        self.xlat_refused = None;
        let f = &mut *self.fab;
        f.code.off(&mut f.mem.stores);
        if mode == McuXlatMode::Off {
            return Ok(());
        }
        let execs = match self.xlat_execs(&setup) {
            Ok(e) => e,
            Err(why) => {
                self.xlat_refused = Some(why.clone());
                return Err(why);
            }
        };
        let f = &mut *self.fab;
        let mut x = McuXlat::new(f, execs, mode, &setup)?;
        f.code.on(&mut f.mem.stores, x.owner);
        x.dies = Dies::new(f);
        x.keep_lists(&core::mem::take(&mut self.xlat_parts[MCU]));
        self.mcu_xlat = Some(x);
        if let Some(x) = self.xlat_spare.take() {
            let _ = self.mcu_xlat_put(x);
        }
        Ok(())
    }

    /// The two sides' executors.
    fn xlat_execs(&self, setup: &McuXlatSetup) -> Result<[Exec; SIDES], String> {
        let spawn = self.spawn.as_ref().filter(|_| !setup.here);
        Ok([
            executor(spawn, setup)?,
            executor(spawn, setup)?,
            executor(spawn, setup)?,
        ])
    }

    /// How the MCU's code runs now ([`McuXlatMode::Off`] with no translator).
    #[must_use]
    pub fn mcu_xlat_mode(&self) -> McuXlatMode {
        self.mcu_xlat.as_deref().map_or(McuXlatMode::Off, |x| x.mode)
    }

    /// The machine's memories and its MMU were loaded: the blocks are checked by content, the tables looked at again.
    pub(crate) fn mcu_xlat_loaded(&mut self) {
        self.fab.code.changed();
        if let Some(x) = self.mcu_xlat.as_deref_mut() {
            x.view_gen = u64::MAX;
            x.passed = Default::default();
            x.regime = None;
            x.changed = None;
            x.stale.clear();
            x.words.clear();
            x.prog.forget();
            for s in &mut x.sides {
                s.forget();
            }
        }
    }

    /// A breakpoint was set: the next run on each side takes it up before it enters a block.
    pub(crate) fn mcu_xlat_stopped(&mut self) {
        if let Some(x) = self.mcu_xlat.as_deref_mut() {
            x.passed = Default::default();
        }
    }

    /// The MCU's translator carried in from another machine in place of this node's own, its code pages marked afresh;
    /// whether it was taken.
    pub(crate) fn mcu_xlat_put(&mut self, mut x: Box<McuXlat>) -> bool {
        let Some(own) = self.mcu_xlat.as_deref() else {
            return false;
        };
        if !x.carried_in(own) {
            return false;
        }
        let f = &mut *self.fab;
        f.code.on(&mut f.mem.stores, x.owner);
        x.dies = Dies::new(f);
        self.mcu_xlat = Some(x);
        true
    }

    /// The MCU's translator given up for another machine: the node interprets after, its code pages off.
    pub(crate) fn mcu_xlat_take(&mut self) -> Option<Box<McuXlat>> {
        let x = self.mcu_xlat.take()?;
        let f = &mut *self.fab;
        f.code.off(&mut f.mem.stores);
        Some(x)
    }

    /// The blocks the MCU's translator holds.
    pub(crate) fn mcu_xlat_blocks(x: &McuXlat) -> usize {
        x.sides.iter().map(|s| s.dispatcher.len()).sum()
    }

    /// The MCU's translator's makings and compiles in flight.
    pub(crate) fn mcu_xlat_queued(&self) -> usize {
        self.mcu_xlat
            .as_deref()
            .map_or(0, |x| x.sides.iter().map(|s| s.dispatcher.exec.in_flight()).sum())
    }

    /// Waits up to `budget_us` for the MCU's translator's makings in flight, takes back those done; the makings still
    /// in flight.
    pub(crate) fn mcu_xlat_settle(&mut self, budget_us: u64) -> usize {
        let Some(x) = self.mcu_xlat.as_deref_mut() else {
            return 0;
        };
        let arena = self.fab.mem.stores.arena(x.owner);
        let mut left = 0;
        for s in &mut x.sides {
            left += s.dispatcher.exec.settle(budget_us);
            let src = look::NodeSrc {
                arena,
                segs: &s.segs,
                stops: &self.stops,
                windows: &s.windows,
                ram: &x.ram,
            };
            s.dispatcher.collect(&src);
        }
        left
    }

    /// The translator's counts as lines, when there is one.
    #[must_use]
    pub fn mcu_xlat_report(&self) -> Option<String> {
        self.mcu_xlat.as_deref().map(McuXlat::report)
    }

    /// The instructions the translator's runs made, when there is one.
    #[must_use]
    pub fn mcu_xlat_ran(&self) -> Option<u64> {
        let x = self.mcu_xlat.as_deref()?;
        Some(x.sides.iter().map(|s| s.dispatcher.stats.steps).sum())
    }

    /// The lockstep's verdict so far: runs checked and differing.
    #[must_use]
    pub fn mcu_xlat_checks(&self) -> Option<(u64, u64)> {
        self.mcu_xlat
            .as_deref()
            .filter(|x| x.mode == McuXlatMode::Check)
            .map(|x| x.checks)
    }
}

/// The desktop's executor, its blocks made and compiled on `spawn`'s threads when given, else on the machine's; no
/// Cranelift optimisation passes, since the blocks' IR comes cleaned up.
#[cfg(not(target_arch = "wasm32"))]
fn executor(spawn: Option<&ngfxe_emu_core::build::Spawner>, setup: &McuXlatSetup) -> Result<Exec, String> {
    let opts = ngfxe_xlat_native::NativeOptions {
        opt_level: setup.opt_level.unwrap_or("none"),
        ..ngfxe_xlat_native::NativeOptions::default()
    };
    match spawn {
        Some(s) => ngfxe_xlat_native::Native::background(opts, None, &|job| s.spawn(job)),
        None => ngfxe_xlat_native::Native::new(opts),
    }
}

/// The browser's executor: the run-time wasm executor over the module's own memory, its blocks compiled in the core's
/// worker.
#[cfg(target_arch = "wasm32")]
fn executor(spawn: Option<&ngfxe_emu_core::build::Spawner>, setup: &McuXlatSetup) -> Result<Exec, String> {
    let _ = (spawn, setup);
    let host = ngfxe_xlat_wasm::js::JsHost::<Ti915t>::new().map_err(|_| String::from("no WebAssembly here"))?;
    Ok(ngfxe_xlat_wasm::exec::WasmExec::new(
        host,
        ngfxe_xlat_wasm::exec::WasmOptions::default(),
    ))
}
