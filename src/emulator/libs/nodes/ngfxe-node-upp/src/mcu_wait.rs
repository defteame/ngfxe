// SPDX-License-Identifier: MPL-2.0

//! The MCU's waiting loop (`docs/architecture/machine.md#run-ahead`): LLE mode's interleaved batch (`crate::plain`)
//! passes over the iterations of a loop the MCU runs while it waits, and lets the DSP run ahead meanwhile, as it does
//! while the MCU sleeps (`crate::dsp_batch`).
//!
//! Why. With both processors awake (a tune, a search, the boot) every step goes through the interleaved batch, so
//! run-ahead never spans one. Most MCU instructions there belong to the OS idle loop, which may not stop the MCU's
//! clock while the DSP works \[C\]. An iteration reads only the MCU's own memory and reaches no device or shared store,
//! so it and the DSP cannot see each other. In a game the loop takes 20–41 % of MCU steps; its passes change bytes and
//! put them back, and a device phase (the LCD's DMA) lands inside nearly every pass, so a pass is checked whole at its
//! head.
//!
//! The rule, structural with no address list (`docs/architecture/machine.md#the-rule`):
//!
//! 1. Candidate: a back edge, an instruction after which the pc moved back by at most `MAX_BACK` bytes; its target is
//!    the head.
//! 2. Recorded: from the head's next visit, each step's top is recorded (`Phase`) while the fabric logs the MCU's
//!    plain accesses of memory no other master shares, with their bytes (`Watch`). Any other access fouls the
//!    recording, except a quiet device read (below). So do a device or shared store the instruction touches, an
//!    instruction in the boot ROM, a fetch window that is not plain memory or moves, an interrupt delivered, and a
//!    change to what the iteration keeps (`Fixed`). A device phase inside the pass and a write that changes a byte do
//!    not.
//! 3. Confirmed when the core comes back to the head in the first step's state (cycles and counts aside) and the pass,
//!    checked whole (`pass`), would read the same bytes again and leave memory as it found it. An iteration is then a
//!    function of that state and of its cells (the memory it reads, writes and fetches). While the cells, the
//!    interrupt lines, the MCU's clock, the view's regions and the fetch window stay, every iteration is the recorded
//!    one with its counts shifted; only a device phase or a touched step changes any of them.
//! 4. Virtual: with each interrupt line low or masked throughout the loop and nothing waiting at the step's end, the
//!    batch takes its steps without executing the MCU's instruction, like the DSP-only batch with the MCU in its loop
//!    instead of asleep. With the DSP gated the node moves at once to the next device phase's due; with the DSP
//!    running, it runs ahead to its next event. After each device phase the loop's world is checked again
//!    (`McuWait::world_ok`). A change, a stop, a printed line or the batch's end sets the MCU from the record where the
//!    steps passed leave it (`McuWait::set_to`): nothing the DSP or a device did in a step changes what the loop's
//!    instruction did before them. A device phase sees the bytes the pass changes and puts back as the steps passed
//!    leave them (`McuWait::show`).
//!
//! The busy die's poll: while the die erases, the 3220's flash driver waits in PDRAM in a pass of ~57 steps (back edge
//! 72 bytes) that reads ten CTSI words (`IIDR3..7` against `CTSIMCUIMCR3..7`: a source to serve suspends the erase) and
//! the die's status once. These reads are quiet (`crate::quiet`), so the recording logs them with their answers
//! (`DevRead`). A status read flips the die's toggle bits (AMD's DQ6, and DQ2 in the erased sector) and the driver
//! keeps the answer in `r2`, so the iteration is two passes. It is confirmed only if each CTSI read answers as
//! recorded and the toggle bits are back at the start's (`McuWait::devices_ok`), and stays virtual only up to the die's
//! next edge and the poll detector's thresholds (`McuWait::devices_room`).
//!
//! A failing head is passed over for `2^n` visits after its `n`-th difference (`McuWait::fail`); after `n` batches in a
//! row that confirmed no loop, the next `2^n − 1` do not look (`McuWait::batch`). A look ends after 128 steps, unless the
//! loop has shown that it may be a longer wait: the core came back to the head in the same state at every visit since
//! such a look, or a longer loop was confirmed there before (`McuWait::start`).
//!
//! Counting loops: a head whose two instructions are a decrement and a branch back to it is a delay loop, whose
//! iterations differ. It is taken at its first visit in closed form (`ngfxe_cpu_arm::mgba::CountLoop`), virtual as
//! above up to the loop's exit, below the cycles' rebase. Its world is its four words, the lines, the clock and the
//! window.
//!
//! Not state: the record, the watch and the counts belong to this process, and a run gives the same state at every
//! step's top with the skip on or off (`UppNode::set_mcu_wait`). HLE mode never takes it.
//!
//! Parts: `recognise` (recording, confirming, counting loops, the MCU virtual and set again, the MCU translator's
//! stops), `pass` (the pass checked whole at its head) and `drive` (the node's side: the switches, the virtual steps,
//! the MCU woken and set).

use alloc::vec::Vec;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, Binding, CYCLE_REBASE_AT, CountLoop, MgbaCore, TRIP_N, TripCounts};
use ngfxe_cpu_arm::{Arm7tdmiBe32, CoreVariant, FetchRegion};
use ngfxe_emu_bus::kind;
use ngfxe_emu_core::{AgentId, RegionKind, RunExit, StepNode, StoreId, Time, Width};
use ngfxe_emu_instruments::polldet::PollLevel;

use crate::fabric::{Fab, Moved, in_rom};
use crate::node::{UppNode, ticks};

mod drive;
mod pass;
mod recognise;

pub(crate) use drive::Virt;

/// The longest iteration recorded, in steps. The waiting loops seen take at most 128 (the busy die's poll, two passes,
/// some 114), but the 1100's while a tune plays: 149, 186 or 227, the same for thousands of iterations and then another
/// \[C:run\]. Twice its longest leaves room for more. The next in length that repeat, of 1,300 steps and more while a
/// phone draws, do so a few times only: work, not a wait.
pub(crate) const MAX_PERIOD: usize = 512;
/// ... at a head that has not shown its loop may wait and be longer ([`McuWait::start`]). A look that ends in nothing
/// costs its steps interpreted, the DSP following each: most heads in a phone at work never wait.
const FIRST_PERIOD: usize = 128;
/// How many heads of loops longer than [`FIRST_PERIOD`] are remembered.
const LONG: usize = 4;
/// How far back the pc may move and still close a loop, in bytes (the 3220's erase poll's back edge is 72).
pub(crate) const MAX_BACK: u32 = 128;
/// The most stretches of memory an iteration may depend on ([`Cells`]); the 1100's loop has 44.
const MAX_STRETCHES: usize = 128;
/// The most visits a failing head is passed over for: `2^MAX_FAILS`.
const MAX_FAILS: u32 = 8;

/// One plain access of the recorded pass ([`Watch::log`]): `n` bytes read or written at the aligned MCU address `a`,
/// held in `bytes[4 - n..]` big-endian, lowest address first (as `View::read_plain` and `View::write_plain` take them).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Access {
    write: bool,
    n: u8,
    a: u32,
    bytes: [u8; 4],
}

impl Access {
    /// The access of `w` at `pa`, `v` the value read or written.
    pub(crate) fn new(write: bool, pa: u32, w: Width, v: u32) -> Access {
        let n = w.bytes();
        Access {
            write,
            n,
            a: pa & !(u32::from(n) - 1),
            bytes: (v & w.value_mask()).to_be_bytes(),
        }
    }

    /// Its `i`-th byte (at `a + i`).
    fn byte(&self, i: u8) -> u8 {
        self.bytes[usize::from(4 - self.n + i)]
    }
}

/// A byte of memory as the view backs it: its store and its offset there.
type Key = (StoreId, u32);

/// A quiet device read in the recorded pass ([`Watch::dev_log`]): the reading instruction's pc, the MCU address and
/// width, the answer, and whether the die answered (else the CTSI: a pending word or a mask, a halfword).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct DevRead {
    pub(crate) pc: u32,
    pub(crate) a: u32,
    pub(crate) w: Width,
    pub(crate) v: u32,
    pub(crate) nor: bool,
}

/// The fabric's watch of a recording ([`crate::fabric::Fab::watch`]): the MCU's accesses, logged while an iteration is
/// recorded. Not state.
#[derive(Clone, Debug, Default)]
pub(crate) struct Watch {
    /// An iteration is being recorded: the MCU's accesses are watched.
    pub(crate) on: bool,
    /// ... and one was not a plain access of memory no other master shares.
    pub(crate) foul: bool,
    /// ... its plain reads and writes of that memory in order, each with its bytes.
    pub(crate) log: Vec<Access>,
    /// ... and its quiet device reads in order, each with its answer.
    pub(crate) dev_log: Vec<DevRead>,
}

impl Watch {
    /// Watching from here (`on`) or not, nothing fouled, nothing logged.
    fn restart(&mut self, on: bool) {
        self.on = on;
        self.foul = false;
        self.log.clear();
        self.dev_log.clear();
    }
}

/// What a read of the die moves: its toggle bits and its counts (reads that reached it, reads under the burst wait
/// states, reads it answered from its array).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
struct NorMarks {
    dq6: u8,
    dq2: u8,
    reads: u64,
    burst: u64,
    array: u64,
}

impl NorMarks {
    fn of(f: &Fab) -> NorMarks {
        let a = &f.d.nor;
        NorMarks {
            dq6: a.nor.dq6,
            dq2: a.nor.dq2,
            reads: a.n_read,
            burst: a.n_access_burst_timed,
            array: a.n_array_reads_via_device,
        }
    }

    /// `self`'s toggle bits, its counts moved by `k` iterations of `to - from` (as [`Counts::shifted`]).
    fn shifted(&self, k: u64, from: &NorMarks, to: &NorMarks) -> NorMarks {
        let d = |a: u64, b: u64, c: u64| a.wrapping_add(k.wrapping_mul(c.wrapping_sub(b)));
        NorMarks {
            dq6: self.dq6,
            dq2: self.dq2,
            reads: d(self.reads, from.reads, to.reads),
            burst: d(self.burst, from.burst, to.burst),
            array: d(self.array, from.array, to.array),
        }
    }

    fn put(&self, f: &mut Fab) {
        let a = &mut f.d.nor;
        a.nor.dq6 = self.dq6;
        a.nor.dq2 = self.dq2;
        a.n_read = self.reads;
        a.n_access_burst_timed = self.burst;
        a.n_array_reads_via_device = self.array;
    }
}

/// The counts that grow with every instruction of the loop.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
struct Counts {
    /// The core's cycles (mGBA's `cycles`).
    cycles: i64,
    /// The tripwire's ARM instructions checked.
    arm: u64,
    /// ... Thumb instructions.
    thumb: u64,
    /// ... Thumb MULs.
    mul: u64,
    /// ... executions of each form.
    forms: [u64; TRIP_N],
}

impl Counts {
    fn of(cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>) -> Counts {
        let t = &cpu.binding().trip;
        Counts {
            cycles: i64::from(cpu.core().cycles),
            arm: t.n_arm,
            thumb: t.n_thumb,
            mul: t.n_thumb_mul,
            forms: t.n,
        }
    }

    /// `self + k · (to − from)`, count by count (wrapping, as the counts do).
    fn shifted(&self, k: u64, from: &Counts, to: &Counts) -> Counts {
        let d = |a: u64, b: u64, c: u64| a.wrapping_add(k.wrapping_mul(c.wrapping_sub(b)));
        let mut forms = self.forms;
        for (i, x) in forms.iter_mut().enumerate() {
            *x = d(*x, from.forms[i], to.forms[i]);
        }
        Counts {
            cycles: self.cycles + (k as i64) * (to.cycles - from.cycles),
            arm: d(self.arm, from.arm, to.arm),
            thumb: d(self.thumb, from.thumb, to.thumb),
            mul: d(self.mul, from.mul, to.mul),
            forms,
        }
    }
}

/// The I-bit observer (item 16, `step_ibit` in `crate::node`) at a step's top: its last look at CPSR.I, the sets and
/// clears it saw, and the last of each (its step, its pc, and the lr at a set). The idle spin masks and unmasks every
/// pass: the counts move by the pass's, the last set and clear with the steps.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
struct Ibit {
    prev: i32,
    sets: u64,
    clears: u64,
    set: (u64, u32, u32),
    clear: (u64, u32),
}

impl Ibit {
    fn of(f: &Fab) -> Ibit {
        let r = &f.run;
        Ibit {
            prev: r.i_prev,
            sets: r.n_i_set,
            clears: r.n_i_clr,
            set: (r.i_set_step, r.i_set_pc, r.i_set_lr),
            clear: (r.i_clr_step, r.i_clr_pc),
        }
    }

    /// The observer `k` passes of `p` steps after the recorded step `self`, with `first` and `head` the record's at its
    /// first step and at the confirming visit (one pass on). Its counts move by `k` passes'. Its last set is the pass's
    /// own before this step, `k` passes on; else the pass's last, `k − 1` passes on; else (a pass with none) as it was.
    /// The last clear likewise.
    fn shifted(&self, k: u64, p: u64, first: &Ibit, head: &Ibit) -> Ibit {
        let on = |step: u64, n: u64| step.wrapping_add(n.wrapping_mul(p));
        let set = if self.sets != first.sets {
            (on(self.set.0, k), self.set.1, self.set.2)
        } else if head.sets != first.sets {
            (on(head.set.0, k - 1), head.set.1, head.set.2)
        } else {
            self.set
        };
        let clear = if self.clears != first.clears {
            (on(self.clear.0, k), self.clear.1)
        } else if head.clears != first.clears {
            (on(head.clear.0, k - 1), head.clear.1)
        } else {
            self.clear
        };
        Ibit {
            prev: self.prev,
            sets: self
                .sets
                .wrapping_add(k.wrapping_mul(head.sets.wrapping_sub(first.sets))),
            clears: self
                .clears
                .wrapping_add(k.wrapping_mul(head.clears.wrapping_sub(first.clears))),
            set,
            clear,
        }
    }

    fn put(&self, f: &mut Fab) {
        let r = &mut f.run;
        r.i_prev = self.prev;
        r.n_i_set = self.sets;
        r.n_i_clr = self.clears;
        (r.i_set_step, r.i_set_pc, r.i_set_lr) = self.set;
        (r.i_clr_step, r.i_clr_pc) = self.clear;
    }
}

/// One step's top of the recorded iteration: the core, the counts, the tripwire's carry taint (a `MUL` may set it and a
/// later instruction clear it within an iteration), the fetch window, the I-bit observer, and the log's length (the
/// accesses of the steps before).
#[derive(Clone, Debug)]
struct Phase {
    core: MgbaCore,
    counts: Counts,
    taint: (bool, u32),
    fetch: Option<FetchRegion>,
    ibit: Ibit,
    log: usize,
    /// The quiet device reads of the steps before, and the die's toggle bits and counts.
    dlog: usize,
    nor: NorMarks,
}

/// What a recorded iteration keeps from its first step to its visit, counts aside: the binding (its counts zeroed), the
/// runner part's last look at the I bit and its deliveries, the poll detector's state, the view's faults and its
/// generation (moved by a region change). Each only grows or is set once, so equal at both ends means unchanged
/// throughout. The tripwire's carry taint and the I-bit observer can move inside an iteration: [`Phase`] keeps them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fixed {
    bind: Binding,
    runner: (i32, u64),
    poll: (bool, u64, u64),
    faults: (u64, u64),
    generation: u64,
}

impl Fixed {
    fn of(cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &Fab) -> Fixed {
        let mut bind = cpu.binding().clone();
        bind.trip.n = [0; TRIP_N];
        bind.trip.n_arm = 0;
        bind.trip.n_thumb = 0;
        bind.trip.n_thumb_mul = 0;
        let p = &f.obs.poll;
        let c = f.view.counters();
        Fixed {
            bind,
            runner: (f.run.i_prev, f.run.n_irq_delivered),
            poll: (p.enabled, p.n_new_blocks, p.n_sleeps),
            faults: (c.n_unmapped, c.n_width_violations),
            generation: f.view.generation(),
        }
    }
}

/// The core's architectural state with its cycles aside.
fn sans_cycles(c: &MgbaCore) -> MgbaCore {
    let mut c = c.clone();
    c.cycles = 0;
    c.next_event = 0;
    c
}

/// The fetch window's region as the view has it: its kind, whether another master shares it, its base and size, its
/// wait states and its backing.
type Window = (RegionKind, bool, u32, u32, [[u8; 2]; 2], Option<(StoreId, u32)>);

fn window_of(cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &Fab) -> Option<Window> {
    let r = f.view.region(cpu.fetch_region()?.id as u8)?;
    Some((
        r.kind,
        r.notify,
        r.base,
        r.size,
        r.ws,
        r.backing.map(|b| (b.store, b.offset)),
    ))
}

/// A few bytes the loop reads, writes or fetches: where they are held (the store, the offset), how many, and their
/// values when looked at.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Cell {
    store: StoreId,
    off: u32,
    n: u8,
    bytes: [u8; 4],
}

impl Cell {
    /// The cell of `n` bytes at MCU address `a`, as the view backs them ([`backed`]), when one region's backing holds
    /// them all.
    fn at(f: &Fab, a: u32, n: u8) -> Option<Cell> {
        let (store, off, room) = backed(f, a)?;
        if u64::from(n) > room || n > 4 {
            return None;
        }
        let mut c = Cell {
            store,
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
}

/// The memory a loop depends on, with its bytes at the confirming visit, as unbroken stretches of the stores that hold
/// it: a pass is straight code for the most part, so its hundreds of words are a few dozen stretches, compared after
/// every device phase while the MCU is virtual.
#[derive(Clone, Debug, Default)]
struct Cells {
    /// Each stretch: its store, its offset there and its length.
    parts: Vec<(StoreId, u32, u32)>,
    /// Their bytes, one stretch after the other.
    bytes: Vec<u8>,
}

impl Cells {
    fn clear(&mut self) {
        self.parts.clear();
        self.bytes.clear();
    }

    /// Takes the bytes at the MCU addresses `[from, to)` as the view backs them (through an alias, as the bus resolves
    /// it), a stretch for each region they cross. `false` when a region holds no bytes or there are more than
    /// [`MAX_STRETCHES`].
    fn take(&mut self, f: &Fab, from: u64, to: u64) -> bool {
        let mut a = from;
        while a < to {
            let Some((store, off, room)) = u32::try_from(a).ok().and_then(|a| backed(f, a)) else {
                return false;
            };
            let n = room.min(to - a);
            let at = off as usize;
            let Some(now) = f.stores.bytes(store).get(at..at + n as usize) else {
                return false;
            };
            if self.parts.len() == MAX_STRETCHES {
                return false;
            }
            self.parts.push((store, off, n as u32));
            self.bytes.extend_from_slice(now);
            a += n;
        }
        true
    }

    /// Whether memory holds the bytes taken. A word at a time: a slice's own comparison is a call, which goes byte by
    /// byte in WebAssembly.
    fn same(&self, f: &Fab) -> bool {
        let mut left = &self.bytes[..];
        self.parts.iter().all(|&(store, off, n)| {
            let (then, rest) = left.split_at(n as usize);
            left = rest;
            let at = off as usize;
            f.stores
                .bytes(store)
                .get(at..at + n as usize)
                .is_some_and(|now| same_bytes(now, then))
        })
    }
}

/// Whether two slices of one length hold the same bytes, compared a word at a time.
#[inline]
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    let ((wa, ta), (wb, tb)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    a.len() == b.len()
        && wa
            .iter()
            .zip(wb)
            .all(|(x, y)| u64::from_ne_bytes(*x) == u64::from_ne_bytes(*y))
        && ta.iter().zip(tb).all(|(x, y)| x == y)
}

/// Where the view backs MCU address `a` (through an alias, as the bus resolves it): the store, the offset there, and
/// how many bytes from it on the same region holds.
fn backed(f: &Fab, a: u32) -> Option<(StoreId, u32, u64)> {
    let v = &f.view;
    let r = v.region(v.region_at(a)?)?;
    let eff = a.wrapping_add(r.alias_delta as u32);
    let t = if r.alias_delta != 0 {
        v.region(v.region_at(eff)?)?
    } else {
        r
    };
    let b = t.backing?;
    let (at, into) = (a.wrapping_sub(r.base), eff.wrapping_sub(t.base));
    let room = u64::from(r.size.saturating_sub(at)).min(u64::from(t.size.saturating_sub(into)));
    (room != 0).then_some((b.store, b.offset.wrapping_add(into), room))
}

/// What the skip did (this process's work, not state).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct McuWaitStats {
    /// Iterations recorded.
    pub recorded: u64,
    /// Iterations compared at their head.
    pub compared: u64,
    /// Iterations confirmed.
    pub confirmed: u64,
    /// Recordings fouled by the loop's own accesses.
    pub fouled: u64,
    /// Recordings allowed the longest iteration (counted in `recorded`).
    pub long: u64,
    /// Times the MCU went virtual.
    pub entered: u64,
    /// ... and came back because its loop's world changed (a line, a cell, its clock, the die, the window).
    pub woken: u64,
    /// Jumps over steps with nothing in them (the DSP gated).
    pub jumps: u64,
    /// The DSP's runs with the MCU virtual.
    pub joint: u64,
    /// Steps the MCU was virtual in: its instructions passed over (one a step).
    pub steps: u64,
    /// Batches that looked for waiting loops.
    pub looked: u64,
    /// ... and that did not (after batches that confirmed none).
    pub passed: u64,
    /// Counting loops taken in closed form (each a time the MCU went virtual, counted in `entered`).
    pub counted: u64,
    /// ... the steps the MCU was virtual in them (counted in `steps`).
    pub count_steps: u64,
    /// Loops confirmed or counted whose entry was refused: something waiting at the step's end, a line the loop
    /// does not mask, no room, an event point holding.
    pub refused: [u64; 4],
    /// Iterations confirmed with a device phase inside them (counted in `confirmed`).
    pub moved: u64,
    /// ... that change bytes of memory and put them back (counted in `confirmed`).
    pub changed: u64,
    /// Device phases while the MCU was virtual that saw those bytes as the iteration's step left them.
    pub shown: u64,
    /// Loops parked at a batch's end ...
    pub parked: u64,
    /// ... virtual again at the next batch's start, not recorded again ...
    pub resumed: u64,
    /// ... and dropped there (the MCU not where the record says, its world moved, a restore).
    pub dropped: u64,
}

/// How many heads' differences are remembered.
const HEADS: usize = 8;
/// How many confirmed heads are remembered as the MCU translator's stops.
const KNOWN: usize = 16;
/// The most batches passed over after batches that confirmed no loop: `2^MAX_IDLE_BATCHES - 1`.
const MAX_IDLE_BATCHES: u32 = 3;

/// A head that showed differences: the head, its differences, its visits still passed over, the slot's last use.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
struct Failing {
    head: u32,
    fails: u32,
    pass: u32,
    used: u32,
    /// The core at the start of the last look, which ended at [`FIRST_PERIOD`] steps, while each visit since found it
    /// in that state: a waiting loop comes back as it was, a loop at work has moved on.
    from: Option<MgbaCore>,
    /// A look of [`MAX_PERIOD`] steps found no end here: no other is made while the slot lasts.
    endless: bool,
}

/// The waiting loop's recognition. Not state.
#[derive(Clone, Debug, Default)]
pub(crate) struct McuWait {
    /// The candidate head.
    head: Option<u32>,
    /// The iteration being recorded, from the head's visit: one step's top each.
    phases: Vec<Phase>,
    /// What the iteration must keep, as the head's visit found it.
    fixed: Option<Fixed>,
    /// The counts at the confirming visit.
    at: Counts,
    /// The I-bit observer at the confirming visit.
    at_ibit: Ibit,
    /// The recorded iteration's plain accesses in order (the fabric's log, taken at the confirming visit).
    log: Vec<Access>,
    /// ... and its quiet device reads in order.
    dlog: Vec<DevRead>,
    /// The head's visits inside the recording (1: the iteration is two passes, as in the busy die's poll).
    passes: u8,
    /// The die's toggle bits and counts at the confirming visit.
    at_nor: NorMarks,
    /// While the MCU is virtual: the iteration's device reads handed to the poll detector since the confirming visit.
    polled: u64,
    /// A confirmed loop parked at a batch's end: the steps from its confirming visit at which the MCU was set. The
    /// record is kept for the next batch's start ([`UppNode::mcu_wait_resume`]).
    parked: Option<u64>,
    /// The step count at the confirming visit.
    at_steps: u64,
    /// The steps from the confirming visit already counted in [`McuWaitStats::steps`] (a resumed loop's are counted
    /// once).
    counted: u64,
    /// A device phase fell while the loop was parked (`McuWait::external`): its next resume is refused.
    parked_moved: bool,
    /// A device phase fell inside the iteration being recorded.
    moved: bool,
    /// The bytes the confirmed iteration changes and puts back...
    trans: Vec<Key>,
    /// ... their values at each step's top of the iteration, a row of `trans.len()` bytes a step (row 0 the head's).
    rows: Vec<u8>,
    /// ... the MCU addresses the iteration's writes reach, a range `[lo, hi)` a stretch: what laying them tells the code
    /// pages (`Fab::code_wrote`). One range over all would take in the code between them: the 1600's loop writes a byte
    /// and, 40 KiB on, 32 more, its drawing code between \[C:run\].
    trans_at: Vec<(u64, u64)>,
    /// ... and a device phase changed one while the MCU was virtual: they hold the row of the step it stands at, not
    /// the head's (the wake leaves memory as that phase left it).
    shown: bool,
    /// The memory the confirmed iteration reads, writes and fetches, with its values then.
    cells: Cells,
    /// The fetch window at the confirming visit.
    window: Option<Window>,
    /// The view's generation at the confirming visit (a region changed since).
    generation: u64,
    /// The loop holds IRQ masked (CPSR.I) at every step, and FIQ (CPSR.F): a line it masks may be up, its delivery
    /// doing nothing.
    masks: (bool, bool),
    /// The steps the cycles leave room for from the confirming visit.
    room: u64,
    /// The MCU is virtual: the steps passed since the confirming visit.
    virt: Option<u64>,
    /// ... and every step since the world was last looked at (`McuWait::world_ok`) had agent 1 gated and at most a
    /// device phase that moved nothing of it (`McuWait::untouched_by`).
    seen: bool,
    /// Heads that showed differences (a slot whose `fails` is 0 is free).
    failing: [Failing; HEADS],
    /// The slots' clock.
    tick: u32,
    /// A buffer for the iteration's addresses and lengths, kept so a warm confirmation allocates nothing.
    at_buf: Vec<(u32, u32)>,
    /// ... for the bytes the iteration writes, and for their values as its replay goes.
    keys: Vec<Key>,
    vals: Vec<Option<u8>>,
    /// The counting loop the MCU stands in, taken in closed form; `None`: a recorded iteration.
    count: Option<CountLoop>,
    /// Counting loops are interpreted, not taken in closed form ([`UppNode::set_mcu_count`]; off as built).
    count_off: bool,
    /// Batches in a row that confirmed no loop.
    idle_batches: u32,
    /// Batches still run with none of the recognition (after batches that confirmed none).
    skip_batches: u32,
    /// The confirmations when the batch began.
    batch_confirmed: u64,
    /// Every head confirmed or counted, as its key (`pc | Thumb`), the oldest replaced; `u32::MAX` is free. These are
    /// the MCU translator's stops: a translated run ends at one, so the step's top meets it (`McuWait::note_head`).
    known: [u32; KNOWN],
    /// Heads where a loop longer than [`FIRST_PERIOD`] was confirmed, until a look there finds no end: the last
    /// [`LONG`] of them, the oldest first.
    long: Vec<u32>,
    /// The most steps the iteration being recorded may have.
    reach: usize,
    /// The next slot of `known` to replace.
    known_next: usize,
    /// Moves whenever `known` changes.
    known_gen: u64,
    /// No head taken (`McuWait::set_blind`): the MCU translator's lockstep has the interpreter run a checked run's
    /// steps for real, with no loop recorded, counted or passed over.
    blind: bool,
    /// The counts.
    pub stats: McuWaitStats,
}
