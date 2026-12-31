// SPDX-License-Identifier: MPL-2.0

//! The MPU's code translated: `ngfxe-xlat-arm`'s blocks of the TI925T with its caches' time, run inside the MPU's
//! batches ([`crate::node`]) and leaving the core, its caches and every count as the interpreter's instructions would.
//! A run-time switch ([`Omap1Node::set_mpu_xlat`]), never state.
//!
//! **Code** is a page of the SDRAM or the internal SRAM that the tables let User read and not write, as the software maps
//! its image and a program it has loaded; read through the tables as they stand at a look (`look`). A page the software
//! can write itself, as those its loader runs in and the exceptions' entries, is code from where the core is met in it
//! until it has been written a few hundred times. The pages of code are watched whole while they are code, so the
//! interpreter makes every write there, and the blocks it meets go before the next instruction. Code the tables gain after
//! a look is asked for where the core first runs in it.
//!
//! Blocks are keyed by their virtual address, and a block is right as long as the table words that map its pages are:
//! those words are kept with their values and their places marked as code ([`crate::code`]), so a write there compares
//! them. One that changes a word has the tables looked at again before the next run, once they stay as they are
//! ([`SETTLE`]): the pages no longer mapped as they were take their own blocks with them, and no others. While the
//! core's TLB holds a page of code otherwise than the tables say it, the core runs that one, and no block runs until the
//! entry is dropped.
//!
//! **Time.** What an access waits for the memory is the core's model of its caches, which a run asks and moves in the
//! program's order (`port`); the blocks hold a copy of its words of what is ready (`ngfxe_xlat_arm::cached`).
//!
//! **Privilege**: User reads some pages and the privileged modes others, so each has a dispatcher with its own windows
//! and blocks ([`Side`]).
//!
//! **Memory**: a soft TLB maps 4 KiB pages of virtual addresses to the arena of the SDRAM and the internal SRAM, laid as
//! the translator first comes on (`arena`). It is filled from what the core's own TLB holds
//! ([`ngfxe_cpu_arm::PageMmu::held_page`]), so a block never reaches a page the interpreter would have to walk for. The
//! software changes the domains' register often and comes back to the same few values, so each value keeps a TLB of its
//! own ([`Context`]); all of them empty when the core's does. The DSP's memory and every block of registers are the
//! interpreter's.
//!
//! The lockstep ([`MpuXlatMode::Check`]): a run's blocks journal each write in the arena's tail; the run is undone, the
//! interpreter runs the same instructions, and the core, its caches, the counts and the memory written are compared.
//! The interpreter's result stands.
//!
//! Parts: `look` (the windows, the front end's view of the machine, the TLB's fills), `port` (the waits), `run` (the runs
//! and their landing), `check` (the lockstep), `carry` (the blocks between machines and between runs, and the lists of
//! them).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_arm::TablePage;
use ngfxe_emu_core::StoreId;
use ngfxe_xlat::exec::Executor;
use ngfxe_xlat::mem::TlbEntry;
use ngfxe_xlat_arm::cached::{ARENA, Cached, Regs, TLB_N};
use ngfxe_xlat_arm::dispatch::{DispatchOptions, Dispatcher};
use ngfxe_xlat_arm::front::Window;
use ngfxe_xlat_arm::ti925t::guest::{JPAGES, JVA, PAGE};

use crate::fabric::Fab;
use crate::map::MEMORIES;
use crate::mpu_xlat_setup::{MpuXlatMode, MpuXlatSetup};
use crate::node::Omap1Node;

mod carry;
mod check;
mod look;
mod port;
mod run;

pub(crate) use carry::Ahead;

/// The executor: the desktop's (Cranelift), or the browser's (wasm made at run time).
#[cfg(not(target_arch = "wasm32"))]
type Exec = ngfxe_xlat_native::Native<Cached>;
/// The executor: the desktop's (Cranelift), or the browser's (wasm made at run time).
#[cfg(target_arch = "wasm32")]
type Exec = ngfxe_xlat_wasm::exec::WasmExec<Cached, ngfxe_xlat_wasm::js::JsHost<Cached>>;

/// The translator's sides, each with blocks of its own: User, the privileged modes.
pub(crate) const SIDES: usize = 2;

/// Where the lockstep's journal lies in the arena: its last 64 KiB.
const JPHYS: usize = ARENA - 0x1_0000;

/// The pages the software may write that are code because the core runs in them, at the most.
const RAN: usize = 64;

/// How often a domain may close with code in it before its code is the interpreter's: each time has the tables looked at.
const CLOSINGS: u8 = 8;

/// The pages outside the windows it remembers to have asked the tables for.
const ASKED: usize = 16;

/// How long the tables' words for the code stay as they are before the tables are looked at again, in the core's count:
/// software changes them a word at a time, and a look at all of them costs more than the interpreter takes for
/// thousands of instructions.
const SETTLE: u64 = 4096;

/// How long after one block made ahead of its first meeting the next has its turn, in the core's count (eighths of a
/// cycle): some 300 a second at the clocks the software sets. A list then comes in over the phone's start, beside the
/// blocks it meets there.
const AHEAD_EVERY: u64 = 1 << 22;

/// The domains' register values a side keeps a TLB for: more than the software comes back to.
const CONTEXTS: usize = 16;

/// The pages it remembers the core's TLB to hold ([`Held`]).
const HELD: usize = 128;

/// The reasons a run is not tried, in [`XStats::no`]'s order.
const NO: [&str; 5] = [
    "an interrupt to take",
    "instructions fetched before a change of the regime",
    "fewer instructions than a block needs",
    "the instruction cache or the MMU off, or a process id set",
    "the tables' words for the code changed",
];

/// Lays the memories the blocks reach, the SDRAM and those of the chip the MPU runs code from, in one arena of the
/// translator's span, unless they lie in one: once a machine, and for one that translates only, since the span is twice
/// the SDRAM's. The machine is the same with it.
fn arena(f: &mut Fab) {
    let store = |pa| Some(f.view.region(f.view.region_at(pa)?)?.backing?.store);
    let Some(sdram) = store(crate::SDRAM_BASE) else { return };
    let code = MEMORIES.iter().filter(|m| m.code);
    let sram: Vec<_> = code.filter_map(|m| store(m.base)).collect();
    // a refusal leaves each by itself, and [`MpuXlat::new`] says that there is no arena
    if f.stores.arena_of(sdram).is_none() && f.stores.make_arena_spanning(sdram, &sram, ARENA).is_ok() {
        f.memories_moved();
    }
}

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
    /// Entries made with a context, of the pages known to be held ([`Held`]).
    brought: u64,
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
    /// Runs that took the last checks' word ([`Standing`]).
    again: u64,
    /// The waits asked of the core's caches by a run, and the table words asked for that no look had read.
    waits: u64,
    lost: u64,
    /// The registers of devices a run's blocks reached themselves, and the tries refused; the places of code that ask
    /// for them, and those given up again.
    reached: u64,
    unreached: u64,
    places: u64,
    given_up: u64,
}

/// What the checks before a run ([`Omap1Node::xlat_try`]) rest on that a run or the interpreter can move, by counts that
/// move with it: the MMU's regime and what its TLB holds, and the MPU's view. The code written they look at besides is
/// asked for at each run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Standing {
    mmu: (u32, u64),
    view: u64,
    /// The instruction cache and the MMU are on.
    lines: bool,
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
    view: u64,
    look: u64,
}

/// The pages runs asked entries of since the core's TLB last lost one, whichever side and context asked: it holds them
/// all, so a context has their entries as it is taken up and not each after a run that left for it.
#[derive(Default)]
struct Held {
    stamp: Stamp,
    pages: Vec<HeldAt>,
}

/// One of them: its first byte's virtual address, its place in the arena, and what the core's TLB holds for it.
struct HeldAt {
    va: u32,
    at: u32,
    page: TablePage,
}

/// A page a context's TLB makes no entry of: a device's, a hole's, or one the regime does not let be read; with the
/// context's count of clears when it was found.
type Apart = (u32, u32);

/// A value of the domains' register with its TLB (in a register file, the executor's one way to a TLB).
struct Context {
    dacr: u32,
    stamp: Stamp,
    /// Its register file while another context's is the dispatcher's; that one's place while its own is.
    regs: Box<Regs>,
    /// The entries made since its TLB was empty, by place: the software empties the core's often, with a few pages used
    /// between.
    filled: Vec<u16>,
    /// How many of [`Held::pages`] it has the entries of.
    brought: usize,
    /// The pages with no entry to make, direct-mapped.
    none: [Apart; 64],
    clears: u32,
}

/// The blocks of User's code or of the privileged modes'.
struct Side {
    dispatcher: Dispatcher<Exec, Cached>,
    /// The pages of code this privilege reads, and their runs of virtual addresses.
    segs: Vec<Seg>,
    windows: Vec<Window>,
    contexts: Vec<Context>,
    /// The context whose register file the dispatcher has.
    at: usize,
    /// The next context to replace.
    next: usize,
    /// The transfers that left its runs, by place.
    places: port::Places,
}

/// The MMU's control, table base and process id.
type Regime = (u32, u32, u32);

/// The translator's part of the node. Not state.
pub(crate) struct MpuXlat {
    mode: MpuXlatMode,
    /// The arena's owner (the SDRAM).
    owner: StoreId,
    /// The sides: User, the privileged modes.
    sides: [Side; SIDES],
    /// The MMU's regime the windows rest on (`None`: to be looked at).
    regime: Option<Regime>,
    /// The tables' words that map the windows' pages: their places in the arena and their values.
    words: Vec<(u32, u32)>,
    /// The core's count when one of them last changed, until the tables are looked at again ([`SETTLE`]).
    changed: Option<u64>,
    /// The pages of code, by place in the arena, and their domains, a bit each.
    pages: Vec<u32>,
    domains: u16,
    /// The domains whose pages are looked for, as a block may go on in any page of code: those open when the tables were
    /// first looked at and those the core was met in since, less any that closed. And how often each closed with code in
    /// it under these tables.
    open: u16,
    closed: [u8; 16],
    /// The pages the software may write in which the core was met, by virtual address: code until they are worn
    /// ([`crate::code::CodePages::take_worn`]). And those that are, by place in the arena.
    ran: Vec<u32>,
    worn: Vec<u32>,
    /// The tables they were met under.
    tables: u32,
    /// The pages asked for code last, with the count of the TLB's changes then ([`Omap1Node::xlat_new_code`]).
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
    /// The frames' words of what is ready are not the core's: they are copied whole before the next run.
    unready: bool,
    /// The words a side's run changed, for the other side's frame.
    moved: Vec<u16>,
    held: Held,
    /// The page of the last device's register a run reached.
    reachable: port::Reachable,
    /// Blocks came from another machine or a store: each may lie in pages no look has found yet.
    brought: bool,
    /// The makings away at the most while a kept list's next block is made ahead ([`MpuXlatSetup::ahead`]), and the
    /// core's count at the last one's turn.
    ahead: usize,
    ahead_at: u64,
    /// [`MpuXlatSetup::quick`].
    quick: bool,
    stats: XStats,
    /// Runs checked and differing, the first differences.
    checks: (u64, u64),
    first: Vec<String>,
    /// Where the runs left (0, with the access's page) and why none started, and how often, where asked.
    why: u8,
    sites: Option<alloc::collections::BTreeMap<(u8, u32, u32), u64>>,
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
    fn new(exec: Exec, check: bool, setup: &MpuXlatSetup) -> Side {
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
            contexts: Vec::new(),
            at: 0,
            next: 0,
            places: port::Places::default(),
        }
    }

    /// Takes up the context of `dacr` as `stamp` says it must stand. Whether it is empty now.
    fn take_up(&mut self, dacr: u32, stamp: Stamp, check: bool, st: &mut XStats) -> bool {
        if self.contexts.get(self.at).is_none_or(|c| c.dacr != dacr) {
            st.switches += 1;
            let i = match self.contexts.iter().position(|c| c.dacr == dacr) {
                Some(i) => i,
                None => {
                    let c = Context {
                        dacr,
                        stamp: Stamp::default(),
                        regs: Regs::boxed(),
                        filled: Vec::new(),
                        brought: 0,
                        // no page begins at 1
                        none: [(1, 0); 64],
                        clears: 0,
                    };
                    if self.contexts.is_empty() {
                        // the dispatcher's own register file is the first context's
                        clear_tlb(&mut self.dispatcher.regs, check);
                        self.contexts.push(Context { stamp, ..c });
                        self.at = 0;
                        return true;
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
        let empties = c.stamp != stamp;
        if empties {
            c.stamp = stamp;
            c.brought = 0;
            c.clears = c.clears.wrapping_add(1);
            st.emptied += 1;
            if check {
                clear_tlb(&mut self.dispatcher.regs, check);
            }
            for k in c.filled.drain(..) {
                if let Some(e) = self.dispatcher.regs.tlb.get_mut(usize::from(k)) {
                    *e = TlbEntry::EMPTY;
                }
            }
        }
        empties
    }

    /// Forgets every context; the dispatcher keeps its register file.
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

impl MpuXlat {
    /// A translator over the node's arena in `mode`, its blocks made and compiled by `execs`.
    ///
    /// # Errors
    ///
    /// No arena of the guest's span, or one whose tail holds a store.
    fn new(f: &Fab, execs: [Exec; SIDES], mode: MpuXlatMode, setup: &MpuXlatSetup) -> Result<Box<MpuXlat>, String> {
        let owner = f
            .view
            .region_at(crate::SDRAM_BASE)
            .and_then(|i| f.view.region(i)?.backing)
            .ok_or_else(|| String::from("no SDRAM"))?
            .store;
        let a = f
            .stores
            .arena_of(owner)
            .ok_or_else(|| String::from("no arena of the MPU's memories"))?;
        let end = a.parts.iter().map(|p| p.1 + p.2).max().unwrap_or(0);
        if a.owner != owner || a.span != ARENA || end > JPHYS {
            return Err(format!(
                "the MPU's arena is not the translator's span: {} bytes, its stores' end {end}",
                a.span
            ));
        }
        let check = mode == MpuXlatMode::Check;
        Ok(Box::new(MpuXlat {
            mode,
            owner,
            sides: execs.map(|e| Side::new(e, check, setup)),
            regime: None,
            words: Vec::new(),
            changed: None,
            pages: Vec::new(),
            domains: 0,
            open: u16::MAX,
            closed: [0; 16],
            ran: Vec::new(),
            worn: Vec::new(),
            tables: 0,
            asked: [(u32::MAX, 0); ASKED],
            stale: Vec::new(),
            stale_at: Default::default(),
            look: 0,
            passed: Default::default(),
            unready: true,
            moved: Vec::new(),
            held: Held::default(),
            reachable: port::Reachable::NONE,
            brought: false,
            ahead: usize::from(setup.ahead),
            ahead_at: 0,
            quick: setup.quick,
            stats: XStats::default(),
            checks: (0, 0),
            first: Vec::new(),
            why: 0,
            sites: setup.sites.then(Default::default),
        }))
    }

    /// What it followed of its machine is to be read again: the MMU, the tables, the caches' words.
    fn astray(&mut self) {
        self.passed = Default::default();
        self.regime = None;
        self.changed = None;
        self.open = u16::MAX;
        self.stale.clear();
        self.words.clear();
        self.ran.clear();
        self.worn.clear();
        self.unready = true;
        for s in &mut self.sides {
            s.forget();
        }
    }

    /// The counts as lines.
    #[must_use]
    fn report(&self) -> String {
        let x = &self.stats;
        let mut out = String::new();
        for (name, side) in ["User", "privileged"].iter().zip(&self.sides) {
            let s = &side.dispatcher.stats;
            out.push_str(&format!(
                "mpuxlat   {name}: {} window(s) of {} KiB, {} block(s) made ({} away, {} instruction(s)), {} refused, \
                 {} dropped, {} stale; {} run(s) over {} instruction(s), {} hop(s) ({} by the lookup), {} side \
                 exit(s), {} entered at a resume point; {} block(s) checked by content ({} changed), {} carried in, {} \
                 from a store, {} from the list ({} of them ahead, {} of other code)\n",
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
                s.loaded,
                s.listed,
                s.ahead,
                s.unlike,
            ));
            // a string takes every write
            let _ = side.dispatcher.exec.report(&mut out);
        }
        out.push_str(&format!(
            "mpuxlat   {} cold, {} at a refused instruction, {} outside the code's pages, {} left at a run's first \
             instruction, {} run(s) on the last checks' word; TLB {} fill(s) ({} taken up at once), {} refused, {} \
             entry(s) brought with a context; {} context(s) taken up, {} emptied; {} wait(s) asked for, {} table word(s) not known; {} code write(s), {} \
             table write(s), {} remap(s), {} look(s) ({} page(s) of domains {:#06x}, those open {:#06x}), {} page(s) \
             of code gone, {} code epoch(s); {} page(s) code by the core's runs, {} worn; {} register(s) of devices \
             reached, {} refused, {} place(s) that ask for them, {} given up\nmpuxlat   not tried:",
            x.cold,
            x.refused,
            x.outside,
            x.first_side,
            x.again,
            x.fills,
            x.retried,
            x.unmapped,
            x.brought,
            x.switches,
            x.emptied,
            x.waits,
            x.lost,
            x.code_writes,
            x.table_writes,
            x.remaps,
            x.looks,
            self.pages.len(),
            self.domains,
            self.open,
            x.gone,
            x.revalidations,
            self.ran.len(),
            self.worn.len(),
            x.reached,
            x.unreached,
            x.places,
            x.given_up,
        ));
        for (why, n) in NO.iter().zip(x.no).filter(|w| w.1 != 0) {
            out.push_str(&format!(" {why} {n};"));
        }
        if self.mode == MpuXlatMode::Check {
            out.push_str(&format!(
                "\nmpuxlat   lockstep: {} run(s) checked, {} differ",
                self.checks.0, self.checks.1
            ));
            for l in &self.first {
                out.push_str("\nmpuxlat     ");
                out.push_str(l);
            }
        }
        if let Some(m) = &self.sites {
            let mut v: Vec<_> = m.iter().collect();
            v.sort_by(|a, b| b.1.cmp(a.1));
            for ((k, pc, pa), n) in v.into_iter().take(60) {
                out.push_str(&format!("\nmpuxlat   site {k} {pc:#010x} {pa:#010x} {n}"));
            }
        }
        for side in &self.sides {
            let mut ends: Vec<_> = side.dispatcher.ends.iter().collect();
            ends.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            out.push_str("\nmpuxlat   blocks ended by:");
            for (why, n) in ends {
                out.push_str(&format!(" {why} {n};"));
            }
        }
        out
    }
}

impl Omap1Node {
    /// Sets the MPU's translator to `mode`, its blocks made as `setup` says: a new translator whatever there was, and
    /// off drops it with its code's marks. It takes what another machine or a store left for it, and the lists of the
    /// one before.
    ///
    /// # Errors
    ///
    /// No executor for this host, or no arena of the translator's span.
    pub fn set_mpu_xlat(&mut self, mode: MpuXlatMode, setup: MpuXlatSetup) -> Result<(), String> {
        self.mpu_leave_lists();
        self.mpu_xlat = None;
        let f = &mut *self.fab;
        f.code.off(&mut f.stores);
        if mode == MpuXlatMode::Off {
            return Ok(());
        }
        let spawn = self.accel.spawn.as_ref().filter(|_| !setup.here);
        let execs = [executor(spawn, self.xlat_jumps)?, executor(spawn, self.xlat_jumps)?];
        arena(f);
        let x = MpuXlat::new(f, execs, mode, &setup)?;
        f.code.on(&mut f.stores, x.owner);
        self.mpu_xlat = Some(x);
        self.xlat_take_ahead();
        Ok(())
    }

    /// How the MPU's code runs now ([`MpuXlatMode::Off`] with no translator).
    #[must_use]
    pub fn mpu_xlat_mode(&self) -> MpuXlatMode {
        self.mpu_xlat.as_deref().map_or(MpuXlatMode::Off, |x| x.mode)
    }

    /// The machine's memories and its MMU were loaded: the blocks are checked by content, the tables looked at again.
    pub(crate) fn mpu_xlat_loaded(&mut self) {
        self.fab.code.changed();
        self.fab.code.count_none();
        if let Some(x) = self.mpu_xlat.as_deref_mut() {
            x.astray();
        }
    }

    /// The translator's counts as lines, when there is one.
    #[must_use]
    pub fn mpu_xlat_report(&self) -> Option<String> {
        let c = self.cpu.mmu().counts();
        self.mpu_xlat.as_deref().map(|x| {
            format!(
                "{}\nmpuxlat   the core's TLB: {} walk(s), {} time(s) emptied whole, {} entry(s) dropped, {} replaced",
                x.report(),
                c.first,
                c.flushes,
                c.invalidations,
                c.replaced
            )
        })
    }

    /// The instructions its runs made, when there is one.
    #[must_use]
    pub fn mpu_xlat_ran(&self) -> Option<u64> {
        let x = self.mpu_xlat.as_deref()?;
        Some(x.sides.iter().map(|s| s.dispatcher.stats.steps).sum())
    }

    /// The lockstep's verdict so far: runs checked and differing.
    #[must_use]
    pub fn mpu_xlat_checks(&self) -> Option<(u64, u64)> {
        self.mpu_xlat
            .as_deref()
            .filter(|x| x.mode == MpuXlatMode::Check)
            .map(|x| x.checks)
    }
}

/// The desktop's executor, its blocks made and compiled on `spawn`'s threads when given, else on the machine's; no
/// Cranelift optimisation passes, since the blocks' IR comes cleaned up. Its blocks go straight on whatever `jumps` says.
#[cfg(not(target_arch = "wasm32"))]
fn executor(spawn: Option<&ngfxe_emu_core::build::Spawner>, jumps: bool) -> Result<Exec, String> {
    let _ = jumps;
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
/// worker; with `jumps`, links into other functions are followed in their code ([`crate::levers::XLAT_JUMPS`]).
#[cfg(target_arch = "wasm32")]
fn executor(spawn: Option<&ngfxe_emu_core::build::Spawner>, jumps: bool) -> Result<Exec, String> {
    let _ = spawn;
    let host = ngfxe_xlat_wasm::js::JsHost::<Cached>::new().map_err(|_| String::from("no WebAssembly here"))?;
    Ok(ngfxe_xlat_wasm::exec::WasmExec::new(
        if jumps { host.with_jumps() } else { host },
        ngfxe_xlat_wasm::exec::WasmOptions {
            through: jumps,
            ..ngfxe_xlat_wasm::exec::WasmOptions::default()
        },
    ))
}
