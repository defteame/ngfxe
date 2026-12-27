// SPDX-License-Identifier: MPL-2.0

//! The MCU's waiting loops (`docs/architecture/machine.md#the-rule`): the MCU's stretch (`crate::stretch`) passes over the
//! passes of a loop the MCU runs while it waits, and over a delay loop's turns, and sets the core where the instructions
//! passed over would leave it. The five phones' rule (the UPP node's `mcu_wait`) on the TI925T.
//!
//! Why. The 6230's idle task may not stop the MCU's clock while a sleep veto holds, and spins in a loop of 17 Thumb
//! instructions that reads the veto's count; from the idle screen until the veto's timer runs out that loop is nearly
//! every MCU instruction \[C:run: 05.50, 99.7 % of the idle class's from step 300 M to 390 M\]. The firmware's
//! calibrated delay is a two-instruction counting loop in the on-chip RAM, a quarter of the MCU's instructions in the
//! start \[C:run\].
//!
//! The rule, structural with no address list:
//!
//! 1. Candidate: a back edge, an interpreted instruction after which the pc moved back by at most [`MAX_BACK`] bytes;
//!    its target is the head. A translated run that ends at a known head (the MCU translator's stops) meets it there too.
//! 2. A counting loop at the head (a decrement setting the flags and a branch back to it,
//!    [`ngfxe_cpu_arm::arch::ArchCountLoop`]) is taken in closed form at once, up to the stretch's end or the loop's exit,
//!    while no interrupt it leaves unmasked is up.
//! 3. Recorded: one pass from the head, interpreted instruction by instruction, with the fabric's watch logging its plain
//!    reads and writes and their bytes ([`crate::watch`]). A full access (a device, a window onto a DSP's memory, the API
//!    RAM), an exception, a mode change, a coprocessor write, a wait, the boot ROM or a pass longer than [`MAX_PERIOD`]
//!    instructions fails it; the stretch's end drops it.
//! 4. Confirmed when the core comes back to the head with its registers, CPSR and SPSR as at the start, under the regime
//!    it started in, and the pass, checked whole (`pass`), would read the same bytes again and leave memory as it found
//!    it. Its cells are every byte it read or wrote, every instruction it ran and the two after each. From the head, every
//!    later pass is the recorded one while its cells, its regime and the interrupt lines stay as they are.
//! 5. Passed over: at a confirmed head whose world is as recorded, the core goes to the stretch's end at once: to the
//!    first of the recorded boundaries, pass after pass, whose clock count is at or past the stretch's, where the
//!    interpreter would stop. There it stands as recorded, its instructions' count moved by those passed over and its
//!    clock's by what they take as recorded (the eighths of a cycle each took, the memory's fold among them, under the
//!    regime's clock), the view's reads and writes by the passes' own, the bytes a pass changes and puts back as that
//!    boundary finds them. Inside a stretch
//!    nothing but the MCU runs, the lines stand and no device phase falls, so the world checked at the head holds to its
//!    end.
//!
//! 6. Beside an awake DSP: where the MCU stands at a step's top at a boundary of the held loop, its world as recorded and
//!    no interrupt up that the loop leaves unmasked, the DSP batch takes the steps with the MCU virtual in place of its
//!    wait (`crate::dsp_batch`'s `Rest::Virtual`): the DSP runs ahead as it does while the MCU sleeps. At each step's top
//!    the MCU's lines are worked in where stale, as its run would, and one it leaves unmasked ends the batch before the
//!    step; after each step's end its cells and regime are checked again (a DSP's write to the SDRAM ends the DSP's run
//!    in its step). At the batch's end the MCU is set at the boundary its passed steps leave it at: the first at or past
//!    the clock's count by the step's top (the eighths of a cycle that end by it), where a run to the top would stop. A
//!    loop that changes bytes and puts them back does not go virtual beside a DSP, which could read them inside a step.
//!
//! A busy flash chip's poll. While the NOR die programs or erases, the 6230's flash driver waits in the on-chip RAM in
//! a loop that reads the die's status, and in an erase the interrupt controllers' `ATTN` with it, for a source to
//! serve suspends the erase: up to 6.4 million reads a second of the phone \[C:run\], and the translator runs nothing
//! meanwhile (`crate::mcu_xlat`). Neither read is a plain access, but a controller's register reads as it stands, and
//! until the die's next edge ([`ngfxe_part_mem::nor::Nor::next_edge`]) a read of it moves the toggle bits of an AMD part
//! alone. So a pass may hold such reads (`crate::watch::Watch::polls`; the switch [`crate::levers::MCU_WAIT_POLLS`]):
//!
//! - It is confirmed where the die would answer after it as before it ([`ngfxe_part_mem::nor::Nor::poll_key`]). Where
//!   only the toggle bits moved, a second round is recorded with the first: the pass is both.
//! - It is passed over whole passes at a time, to the last whose reads all fall in steps before the die's edge; at the
//!   edge the interpreter's read ends the operation, as ever. The die's count of reads and the poll detector are told of
//!   the reads passed over, and a pass in which the detector has a line to say is run
//!   ([`ngfxe_emu_instruments::polldet::PollDet::room`]).
//! - The MCU does not go virtual in it beside a DSP.
//!
//! The world's checks are rows ([`ROWS`]): `lines` (no interrupt the loop leaves unmasked is up), `cells` (its memory as
//! recorded), `regime` (the MMU's and CP15's registers, the view's regions), `edge` (the virtual MCU's count at a step's
//! top: the eighths that end by its edge; off, those that end before it), `die` (a poll's die as recorded, and its next
//! edge not passed), `answers` (what the interrupt controllers answer it, as recorded). A test turns one off by its name
//! (`mcu-wait.NAME`) to show that the edge it guards needs it; off, the rule is wrong.
//!
//! A failing head is passed over for `2^n` visits after its `n`-th failure. Confirmed and counted heads are the MCU
//! translator's stops (`crate::mcu_xlat`): a translated run ends at one, so the stretch meets it.
//!
//! Not state: the record, the watch and the counts belong to this process, a load drops the record, and a run gives the
//! same state at every step's top with the lever on and off ([`crate::levers::MCU_WAIT`]).
//!
//! Parts: `record` (the candidate, the pass recorded and confirmed, the core set from it, the stretch's side), `pass`
//! (the pass checked whole at its head) and `rest` (the MCU virtual beside an awake DSP).

use alloc::vec::Vec;

use ngfxe_cpu_arm::arch::ArchMark;
use ngfxe_cpu_arm::cp::ti925t::Ti925tRegs;
use ngfxe_emu_bus::{DevId, DeviceSet};
use ngfxe_emu_core::{ClockDomain, StoreId, Width};
use ngfxe_emu_instruments::polldet::PollRead;
use ngfxe_part_mem::nor::PollKey;

use crate::fabric::Fab;
use crate::watch::Access;

mod pass;
mod record;
mod rest;

/// The longest pass recorded, in instructions.
pub const MAX_PERIOD: usize = 256;
/// How far back the pc may move and still close a loop, in bytes.
pub const MAX_BACK: u32 = 128;
/// The most cells a pass may depend on.
const MAX_CELLS: usize = 128;
/// The most visits a failing head is passed over for: `2^MAX_FAILS`.
const MAX_FAILS: u32 = 8;
/// How many heads' failures are remembered.
const HEADS: usize = 8;
/// How many confirmed or counted heads are remembered as the MCU translator's stops.
const KNOWN: usize = 16;

/// A check of the rule's world, by its row ([`ROWS`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// No interrupt the loop leaves unmasked is up.
    Lines,
    /// The loop's memory as recorded: what it read and wrote, its instructions.
    Cells,
    /// The MMU's and CP15's registers and the view's regions as recorded.
    Regime,
    /// The virtual MCU's count at a step's top: the eighths of a cycle that end by its edge.
    Edge,
    /// The NOR die a pass polls: as recorded, and its next edge not passed.
    Die,
    /// What the interrupt controllers answer a pass, as recorded.
    Answers,
}

impl Row {
    /// Its bit in a set of rows ([`crate::levers::Levers::mcu_wait`]).
    #[must_use]
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// The rows by name, for the switch's names `mcu-wait.NAME` ([`crate::levers::MCU_WAIT`]).
pub const ROWS: [(&str, Row); 6] = [
    ("lines", Row::Lines),
    ("cells", Row::Cells),
    ("regime", Row::Regime),
    ("edge", Row::Edge),
    ("die", Row::Die),
    ("answers", Row::Answers),
];

/// Every row.
pub const ALL_ROWS: u8 = 0x3F;

/// One instruction boundary of a recorded pass: the core there, its clock's count since the head, and the pass's plain
/// accesses before it.
#[derive(Copy, Clone, Debug)]
struct Phase {
    mark: ArchMark,
    /// The clock's count since the head.
    at: u64,
    /// The log's length.
    log: usize,
    /// Its reads and writes.
    reads: u64,
    writes: u64,
}

/// A byte of memory as the view backs it: its store and its offset there.
type Key = (StoreId, u32);

/// A cell the loop depends on: where its bytes are held, how many, and their values at the confirming visit.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Cell {
    store: StoreId,
    off: u32,
    n: u8,
    bytes: [u8; 4],
}

impl Cell {
    /// The cell of `n` bytes at physical address `pa`, as the view backs them (through an alias, as the bus resolves
    /// it), when one region's backing holds them all.
    fn at(f: &Fab, pa: u32, n: u8) -> Option<Cell> {
        let v = &f.view;
        let r = v.region(v.region_at(pa)?)?;
        let eff = pa.wrapping_add(r.alias_delta as u32);
        let t = if r.alias_delta != 0 {
            v.region(v.region_at(eff)?)?
        } else {
            r
        };
        let b = t.backing?;
        let off = b.offset.wrapping_add(eff.wrapping_sub(t.base));
        let end = u64::from(eff) + u64::from(n);
        if end > u64::from(t.base) + u64::from(t.size) || n > 4 {
            return None;
        }
        let mut c = Cell {
            store: b.store,
            off,
            n,
            bytes: [0; 4],
        };
        let now = c.now(f)?;
        let mut bytes = [0u8; 4];
        bytes[..usize::from(n)].copy_from_slice(now);
        c.bytes = bytes;
        Some(c)
    }

    /// Its bytes now.
    fn now<'a>(&self, f: &'a Fab) -> Option<&'a [u8]> {
        let at = self.off as usize;
        f.stores.bytes(self.store).get(at..at + usize::from(self.n))
    }

    /// Whether they are the ones taken.
    fn same(&self, f: &Fab) -> bool {
        self.now(f) == Some(&self.bytes[..usize::from(self.n)])
    }
}

/// The regime a pass ran under: the MMU's registers (control, table, domains, fault status and address, process id)
/// and its generation, CP15's registers, the view's generation, the core's clock (what an instruction takes of it).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Regime {
    mmu: [u32; 6],
    generation: u32,
    cp15: Ti925tRegs,
    view: u64,
    clock: ClockDomain,
}

/// The NOR die as a loop that polls it finds it: what its reads answer from (`None`: a mode the rule leaves out), and
/// the next tick that moves it.
type Die = (Option<PollKey>, Option<u64>);

/// What an interrupt controller answers a loop: the device, the register's byte offset, the word.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Answer {
    dev: DevId,
    off: u32,
    value: u32,
}

impl Answer {
    /// Whether it answers so now.
    fn holds(&self, f: &Fab) -> bool {
        f.d.peek(self.dev, self.off, Width::W32) == Some(self.value)
    }
}

/// A confirmed loop: its pass from the head, and what every later pass depends on.
#[derive(Clone, Debug, Default)]
struct Loop {
    /// The head (`pc | Thumb`).
    head: u32,
    /// The pass's boundaries, the head's first: `p` instructions.
    phases: Vec<Phase>,
    /// The clock's count a pass takes.
    count: u64,
    /// The memory's fold among it (the core's census's).
    fold: u64,
    /// The pass's reads and writes.
    per_pass: (u64, u64),
    /// Its cells.
    cells: Vec<Cell>,
    /// The bytes the pass changes and puts back...
    trans: Vec<Key>,
    /// ... their values at each boundary, a row of `trans.len()` bytes each (row 0 the head's).
    rows: Vec<u8>,
    /// IRQ masked (CPSR.I) at every boundary, and FIQ (CPSR.F).
    masks: (bool, bool),
    /// The regime it was recorded under.
    regime: Option<Regime>,
    /// The pass's reads of devices, and how many of them the NOR die answered.
    polls: Vec<PollRead>,
    of_die: u64,
    /// The die it was recorded on.
    die: Die,
    /// What the interrupt controllers answered it, each register once.
    answers: Vec<Answer>,
    /// The core was met between the pass's two rounds, and at its head not since.
    mid: bool,
}

/// What the rule did (this process's counts, not state).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct McuWaitStats {
    /// Passes recorded.
    pub recorded: u64,
    /// ... confirmed.
    pub confirmed: u64,
    /// ... failed (and the head passed over a while).
    pub failed: u64,
    /// ... fouled by an access that was not the MCU's own plain memory (counted in `failed`).
    pub fouled: u64,
    /// ... dropped at the stretch's end, unfinished.
    pub cut: u64,
    /// Confirmed loops passed over: the jumps, and their instructions.
    pub jumps: u64,
    /// The instructions passed over in them.
    pub jumped: u64,
    /// ... and the reads of devices.
    pub polled: u64,
    /// Counting loops taken in closed form, and their instructions.
    pub counted: u64,
    /// The instructions passed over in them.
    pub count_insns: u64,
    /// A head met whose loop is held but not as recorded (the core elsewhere in it, a cell, the regime): the record
    /// dropped.
    pub dropped: u64,
    /// Jumps and counting loops refused for an interrupt line the loop leaves unmasked.
    pub refused: u64,
    /// Times the MCU went virtual beside an awake DSP.
    pub entered: u64,
    /// ... and came back for its loop's world (a cell, the regime) after a step.
    pub woken: u64,
    /// The instructions it passed over virtual.
    pub virtual_insns: u64,
}

/// A head that failed: the head, its failures, its visits still passed over, the slot's last use.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
struct Failing {
    head: u32,
    fails: u32,
    pass: u32,
    used: u32,
}

/// The rule's part of the node. Not state.
#[derive(Clone, Debug)]
pub(crate) struct McuWait {
    /// The candidate head (`pc | Thumb`).
    head: Option<u32>,
    /// The confirmed loop held, if any.
    held: Option<Loop>,
    /// The MCU virtual beside an awake DSP: the held loop's head before the boundary it went virtual at, and that
    /// boundary.
    virt: Option<(ArchMark, usize)>,
    /// The pass being recorded, and a spare loop's buffers.
    rec: Vec<Phase>,
    spare: Loop,
    /// Heads that failed (a slot whose `fails` is 0 is free), and the slots' clock.
    failing: [Failing; HEADS],
    tick: u32,
    /// Every head confirmed or counted, as its key, the oldest replaced; `u32::MAX` is free. The MCU translator's
    /// stops.
    known: [u32; KNOWN],
    known_next: usize,
    /// Moves whenever `known` changes.
    known_gen: u64,
    /// A bit for each known head's address bits 1–6: most boundaries are no known head, and this tells at once.
    known_bits: u64,
    /// Scratch: the written bytes and their values as the replay goes, the cells' addresses.
    keys: Vec<Key>,
    vals: Vec<Option<u8>>,
    at_buf: Vec<(u32, u8)>,
    /// The counts.
    pub(crate) stats: McuWaitStats,
}

impl Default for McuWait {
    fn default() -> Self {
        Self {
            head: None,
            held: None,
            virt: None,
            rec: Vec::new(),
            spare: Loop::default(),
            failing: [Failing::default(); HEADS],
            tick: 0,
            known: [u32::MAX; KNOWN],
            known_next: 0,
            known_gen: 0,
            known_bits: 0,
            keys: Vec::new(),
            vals: Vec::new(),
            at_buf: Vec::new(),
            stats: McuWaitStats::default(),
        }
    }
}

impl McuWaitStats {
    /// The counts as a line (`mcuwait`).
    #[must_use]
    pub fn line(&self) -> alloc::string::String {
        alloc::format!(
            "mcuwait   {} pass(es) recorded, {} confirmed, {} failed ({} fouled), {} cut; {} jump(s) over {} \
             instruction(s), {} read(s) of devices among them; {} counting loop(s) over {} instruction(s); {} dropped, \
             {} refused for a line; beside a DSP {} time(s) virtual over {} instruction(s), {} woken by its world",
            self.recorded,
            self.confirmed,
            self.failed,
            self.fouled,
            self.cut,
            self.jumps,
            self.jumped,
            self.polled,
            self.counted,
            self.count_insns,
            self.dropped,
            self.refused,
            self.entered,
            self.virtual_insns,
            self.woken
        )
    }
}

/// Whether `access` reads or writes; for the log's counts.
fn counts_of(log: &[Access]) -> (u64, u64) {
    let w = log.iter().filter(|e| e.write).count() as u64;
    (log.len() as u64 - w, w)
}
