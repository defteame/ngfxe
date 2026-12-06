// SPDX-License-Identifier: MPL-2.0

//! The wait-loop skip (`docs/architecture/machine.md#where-it-lives`): inside a run-ahead run
//! ([`crate::Lead3::run_ahead`]), a waiting loop (an iteration that comes back to the same state, having read and
//! written nothing anything else sees) is fast-forwarded toward the run's limit, its counts advanced exactly. The rule
//! is a shape, never an address list:
//!
//! 1. A candidate: a bundle after which the pc moved back at most [`REACH`] program bytes with no repeat active
//!    (`loop_ctx` 0), a branch loop's back edge. The core calls `Lead3::spin_at` there, at the head.
//! 2. Confirmed at a visit of the head when, since the previous visit, the bus saw only plain reads
//!    ([`C55xBus::quiet`]), the instruction cache missed nothing (a hit changes only its count), and the core's whole
//!    state equals that visit's: every register and the hidden state ([`crate::Regs`]), the tripwires' first pcs, and
//!    the clock's remainder and rate. An iteration is a function of its start state and what it reads, and nothing it
//!    reads changes before the run's limit (the run-ahead rule, `docs/architecture/machine.md#the-rule`), so every
//!    later iteration is the same one.
//! 3. The skip passes `k` iterations, the most that leave the core at the head before the run's limit and, when the
//!    bus will not cross it ([`StepCrossing::cross_step`](ngfxe_emu_core::StepCrossing::cross_step)), before the end of
//!    the machine's current step. The counts that are state advance by `k` iterations' worth (the local time,
//!    instructions, cycles, tripwire hits, cache hits, the bus's reads: [`C55xBus::skip_quiet`]); the registers stay;
//!    the bus gets the steps crossed. The core interprets on from the head as the unskipped run would.
//!
//! When the state differs only in the flow bookkeeping's saturating ages (a loop entered just after a repeat counts
//! them up to their ceiling), the next visit compares again as they converge. When anything else differs (a loop that
//! does work), the head is passed over for `2^n` visits after its `n`-th such difference. A new head starts afresh, and
//! so does every run: nothing here is state.

use crate::bus::{C55xBus, Quiet};
use crate::cpu::Lead3;
use crate::regs::Regs;
use crate::tripwire::N_TRIPS;

/// The longest back edge of a candidate, in program bytes: a short loop (a body of ≤ 16 bundles; the call's waiting
/// loop is 8).
pub const REACH: u32 = 64;

/// The longest a head is passed over after a difference: `2^MAX_BACKOFF` visits.
const MAX_BACKOFF: u32 = 12;

/// What the wait-loop skip did ([`Lead3::spun`]); not state.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Spun {
    /// Candidates' heads visited (the core asked).
    pub visits: u64,
    /// Visits whose state was compared with the previous visit's.
    pub compared: u64,
    /// Loops confirmed waiting.
    pub confirmed: u64,
    /// Skips made.
    pub skips: u64,
    /// The iterations they passed over.
    pub iterations: u64,
    /// The instructions those iterations would have retired.
    pub instructions: u64,
}

/// The counts an iteration advances, at a visit of the head.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Marks {
    local: u64,
    instret: u64,
    cycles: u64,
    trips: [u64; N_TRIPS],
    /// The instruction cache's counts ([`crate::ICache::counts`]).
    icache: [u64; 4],
    quiet: Quiet,
}

impl Marks {
    const ZERO: Marks = Marks {
        local: 0,
        instret: 0,
        cycles: 0,
        trips: [0; N_TRIPS],
        icache: [0; 4],
        quiet: Quiet { reads: 0, other: 0 },
    };
}

/// The detector of one run ([`Lead3::run_ahead`]'s, on its stack).
#[derive(Clone, Debug)]
pub(crate) struct Spin {
    /// The head visited last (`u32::MAX`: none).
    head: u32,
    /// 0: nothing; 1: the counts of a visit; 2: the counts and the state of a visit after a quiet iteration.
    stage: u8,
    /// Visits of the head still to pass over, and the differences met at it so far.
    backoff: u32,
    misses: u32,
    at: Marks,
    regs: Regs,
    first_pc: [u32; N_TRIPS],
    /// The clock's remainder and rate.
    clock: [u64; 3],
}

impl Spin {
    /// A run's detector, nothing seen.
    pub(crate) fn new(regs: Regs) -> Spin {
        Spin {
            head: u32::MAX,
            stage: 0,
            backoff: 0,
            misses: 0,
            at: Marks::ZERO,
            regs,
            first_pc: [0; N_TRIPS],
            clock: [0; 3],
        }
    }
}

impl<B: C55xBus> Lead3<B> {
    /// What the wait-loop skip did since the core was made; not state.
    #[must_use]
    pub fn spun(&self) -> Spun {
        self.run.spun
    }

    fn marks(&self, quiet: Quiet) -> Marks {
        Marks {
            local: self.clock.local,
            instret: self.core.instret,
            cycles: self.core.cycles,
            trips: self.core.trips.hits,
            icache: self.icache.counts(),
            quiet,
        }
    }

    /// Notes this visit's counts and state as the ones the next visit compares with.
    fn spin_note(&self, s: &mut Spin, now: Marks) {
        s.stage = 2;
        s.at = now;
        s.regs = self.core.regs;
        s.first_pc = self.core.trips.first_pc;
        s.clock = [self.clock.frac, self.clock.num, self.clock.den];
    }

    /// At a candidate's head: notes the visit and, when confirmed, skips toward `limit`, within the current step's
    /// `edge` unless the bus crosses it (`edge` then becomes the crossed step's end).
    #[cold]
    #[inline(never)]
    pub(crate) fn spin_at(&mut self, bus: &mut B, s: &mut Spin, limit: u64, edge: &mut u64) {
        let head = self.core.regs.pc;
        self.run.spun.visits += 1;
        if s.head != head {
            *s = Spin {
                head,
                ..Spin::new(s.regs)
            };
        }
        if s.backoff != 0 {
            s.backoff -= 1;
            return;
        }
        let Some(q) = bus.quiet() else { return };
        let now = self.marks(q);
        // the iteration since the last visit: only plain reads, nothing missed in the instruction cache, time spent
        let was = s.at;
        let quiet = s.stage != 0
            && now.quiet.other == was.quiet.other
            && now.icache[1..] == was.icache[1..]
            && now.local > was.local;
        if !quiet || s.stage == 1 {
            // the counts of this visit; its state too after a quiet iteration
            if quiet {
                self.spin_note(s, now);
            } else {
                s.stage = 1;
                s.at = now;
            }
            return;
        }
        self.run.spun.compared += 1;
        let clock = [self.clock.frac, self.clock.num, self.clock.den];
        if self.core.regs != s.regs || self.core.trips.first_pc != s.first_pc || clock != s.clock {
            if self.core.regs.with_ages_of(&s.regs) == s.regs
                && self.core.trips.first_pc == s.first_pc
                && clock == s.clock
            {
                // the ages converge: compare at the next visit
                self.spin_note(s, now);
            } else {
                s.misses = (s.misses + 1).min(MAX_BACKOFF);
                s.backoff = 1 << s.misses;
                s.stage = 0;
            }
            return;
        }
        // confirmed: every iteration from here is this one
        self.run.spun.confirmed += 1;
        let p = now.local - was.local;
        let mut k = (limit.saturating_sub(1).saturating_sub(now.local)) / p;
        if k != 0 && now.local + k * p >= *edge {
            match bus.cross_step(now.local + k * p) {
                Some(e) => *edge = e.min(limit),
                None => k = (edge.saturating_sub(1).saturating_sub(now.local)) / p,
            }
        }
        if k == 0 {
            s.at = now;
            return;
        }
        let d = |a: u64, b: u64| a.wrapping_sub(b).wrapping_mul(k);
        let sp = &mut self.run.spun;
        sp.skips += 1;
        sp.iterations += k;
        sp.instructions = sp.instructions.wrapping_add(d(now.instret, was.instret));
        self.clock.local = now.local + k * p;
        self.core.instret = now.instret.wrapping_add(d(now.instret, was.instret));
        self.core.cycles = now.cycles.wrapping_add(d(now.cycles, was.cycles));
        for i in 0..N_TRIPS {
            self.core.trips.hits[i] = now.trips[i].wrapping_add(d(now.trips[i], was.trips[i]));
        }
        self.icache.hits = now.icache[0].wrapping_add(d(now.icache[0], was.icache[0]));
        bus.skip_quiet(d(now.quiet.reads, was.quiet.reads));
        s.at = self.marks(bus.quiet().unwrap_or(now.quiet));
    }
}
