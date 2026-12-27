// SPDX-License-Identifier: MPL-2.0

//! The poll wait: a two-bundle loop that tests one I/O port, whose answer the bus declares steady, passes as time in
//! closed form. The later DSP generation's audio handler waits for the codec interface's frame sync this way:
//! `BAND port(#821Fh), #4, TC1` and a `BCC` back to it while the sync is high, then the same while it is low (3220
//! 06.22 `0x01D373`–`0x01D382`). On the 3220's boot it waits there while the interface is stopped: 6.85 M reads in its
//! second guest second \[C:run\]. The rule is a shape, never an address list:
//!
//! 1. A candidate, in the pre-decoded code: bundle H is one `BAND port(#p), #k, TCx`, `BTST #k, port(#p), TCx` or
//!    `CMP port(#p) == #K, TCx` (a read of absolute I/O port `p` into a test flag, nothing else), or one
//!    `MOV port(#p), dst`, and bundle J, right after it, one conditional branch back to H that reads no memory and,
//!    after a `MOV`, asks its register against a constant. Both are fetched from the instruction cache, or outside it
//!    with no wait or from the bus's plain range ([`crate::C55xBus::PLAIN_FETCH`]: a fixed wait, nothing noted), with
//!    no qualifier but the port's, no pair, no stop and no rule broken. The core meets one when a J sends it back to
//!    its H.
//! 2. Confirmed when the core, interpreting, went once around (H, J, H, an instruction retired at each) and stands at
//!    H in the previous H's state (every register and the hidden pipeline state but the flow bookkeeping's saturating
//!    ages, the tripwires' first pcs, the interrupt inputs), with no instruction cache line missed or filled. An
//!    iteration is a function of its start state, the inputs and the read's answer, so while the answer holds every
//!    iteration repeats the confirmed one and its measured counts. The confirmation keeps the answer the bus gives
//!    right after the read ([`crate::C55xBus::port_steady`]), and the count of the cache's changes: a cached loop
//!    passes only while its lines, which the confirmed round found held, are as they were. A later answer needs none of its own
//!    ([`Lead3::poll_answers`]): all an iteration leaves of the answer is H's flag, the same flag for it, or H's register,
//!    the answer itself, with which J branches back too. So a wait on a counter goes on from one of its values to the
//!    next.
//! 3. The pass ([`Lead3::poll_pass`]) runs the bundles that start before a time `t` and leaves the core where the
//!    interpreter would: the landing phase's registers, the ages up by the instructions (saturating), the counts and
//!    the clock ([`crate::Clock::advance`]); the bus counts the reads ([`crate::C55xBus::pass_port_reads`]). It passes
//!    nothing past the read's steady end, and only after the step took the boundary the core stands at, taking and
//!    changing nothing: with the inputs and registers the confirmation saw, every boundary of the loop does likewise.
//!
//! It runs inside a run ([`crate::Lead3::run_ahead_with`]) up to the run's end (its limit, or its step's end when the
//! bus will not cross it) and the read's steady end, and outside one when the node's gate (`ngfxe-node-upp`) idles the
//! core in such a wait. Nothing here is state: the record (`PollNote`) holds only while the core stands where it last
//! noted it, is forgotten at every visit of the core's section and at a write to the loop's code, and is found again
//! by running.

use ngfxe_emu_core::IrqInputs;

use crate::bus::C55xBus;
use crate::cpu::{Last, Lead3, Pending};
use crate::predecode::Bundle;
use crate::regs::{AC_MASK, Reg, Regs};
use crate::status::Mode;
use crate::tripwire::N_TRIPS;
use crate::unit::cond::Cond;

/// `port(#k16)`'s operand byte: an absolute I/O address (`ngfxe_isa_c55x::operand::MemMode::Port16`).
const PORT16: u8 = 0x51;

/// What the poll wait did ([`Lead3::poll_waits`]); not state.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct PollWaits {
    /// Loops confirmed.
    pub confirmed: u64,
    /// Passes made.
    pub passes: u64,
    /// The bundles they passed.
    pub bundles: u64,
    /// The port reads among them.
    pub reads: u64,
}

/// A confirmed poll the core stands in ([`Lead3::poll_wait`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PollWait {
    /// The port it reads.
    pub port: u16,
    /// Where the core stands: 0 at the boundary before the read (H), 1 before the branch (J).
    pub phase: u8,
    /// Each phase's bundle's cycles: H's, J's.
    pub cycles: [u64; 2],
    /// The confirmed read's answer, which the bus must still give.
    pub answer: u16,
}

/// The counts at one boundary of a candidate loop.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Visit {
    regs: Regs,
    first_pc: [u32; N_TRIPS],
    lines: IrqInputs,
    instret: u64,
    cycles: u64,
    trips: [u64; N_TRIPS],
    /// The instruction cache's counts ([`crate::ICache::counts`]).
    icache: [u64; 4],
    /// Its changes so far ([`crate::ICache::changes`]).
    changes: u64,
    /// At J: the read's answer, if the bus declares it steady.
    answer: Option<u16>,
}

/// A bundle's counts: its cycles, tripwire hits and cache hits.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Delta {
    cycles: u64,
    trips: [u64; N_TRIPS],
    hits: u64,
}

/// A confirmed loop: the state at each phase and each phase's bundle's counts.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Confirmed {
    regs: [Regs; 2],
    first_pc: [u32; N_TRIPS],
    lines: IrqInputs,
    d: [Delta; 2],
    answer: u16,
    /// The instruction cache's changes when it was confirmed.
    changes: u64,
}

/// The poll wait's record of the candidate the core met last (its pcs are `Lead3::poll_pcs`): its last visits and its
/// confirmation. Not state.
#[derive(Clone, Debug, Default)]
pub(crate) struct PollNote {
    port: u16,
    /// The last visit of each phase.
    at: [Option<Visit>; 2],
    ok: Option<Confirmed>,
}

impl PollNote {
    /// Nothing seen.
    pub(crate) const fn new() -> PollNote {
        PollNote {
            port: 0,
            at: [None, None],
            ok: None,
        }
    }
}

/// All a candidate's H leaves of the port's answer.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Use {
    /// A test flag: whether a bit of these is set.
    Any(u16),
    /// A test flag: whether the answer is this word.
    Equal(u16),
    /// This register: the answer ([`loaded`]).
    Load(Reg),
}

/// Whether bundle `b` is fetched the same way each time and nothing is noted of it: outside the cache, with no wait or
/// whole within the bus's plain range; or through the cache, where the confirmation asks that it holds the bundle.
fn plain_fetch<B: C55xBus>(b: &Bundle<B>) -> bool {
    b.cacheable || b.fetch_wait == 0 || B::PLAIN_FETCH.is_some_and(|(lo, hi, _)| lo <= b.a.pc && b.next <= hi)
}

/// Word `a` as `MOV port(#p), dst` leaves it in `r`, as a comparison sees it: 16 bits signed in a T or AR register,
/// extended by SXMD (`sx`) in an accumulator.
const fn loaded(r: Reg, a: u16, sx: bool) -> i64 {
    if r.is_acc() && !sx { a as i64 } else { a as i16 as i64 }
}

/// The port bundle `b` reads and what it does with the answer, if it is a candidate's H (the module's rule 1).
fn head<B: C55xBus>(b: &Bundle<B>) -> Option<(u16, Use)> {
    let o = &b.a;
    let plain = b.b().is_none() && b.stop().is_none() && b.rule == 0 && !b.second_alone && !b.xcc;
    if !plain || !plain_fetch(b) || o.handler.is_none() {
        return None;
    }
    let Some((PORT16, p)) = o.mem() else { return None };
    let u = match o.row().syntax {
        "BAND {M}, {k}, TC1" | "BAND {M}, {k}, TC2" => Use::Any(o.f(b'k') as u16),
        "BTST {k}, {M}, TC1" | "BTST {k}, {M}, TC2" => Use::Any(1 << (o.f(b'k') & 0xF)),
        "CMP {M} == {K}, TC1" | "CMP {M} == {K}, TC2" => Use::Equal(o.f(b'K') as u16),
        "MOV {M}, {D}" => Use::Load(Reg::of(o.f(b'D'))),
        _ => return None,
    };
    // at most the port's qualifier (`readport()`); the operand an absolute I/O address
    if o.insn.quals().0 & !ngfxe_isa_c55x::Qual::PortRead.bit() != 0 {
        return None;
    }
    Some((u16::try_from(p).ok()?, u))
}

/// The port bundle `b` tests, if it is a candidate's H (the module's rule 1). A translator asks this before it decodes
/// the next bundle for [`poll_port_of`].
#[must_use]
pub fn poll_head_port<B: C55xBus>(b: &Bundle<B>) -> Option<u16> {
    head(b).map(|(p, _)| p)
}

/// Whether branch `j` is taken with register `r` at `v` ([`loaded`]); `None` where it asks anything else.
fn taken_with<B: C55xBus>(j: &Bundle<B>, r: Reg, v: i64) -> Option<bool> {
    let o = &j.a;
    if o.row().syntax == "BCC[u:U] {L}, {S} {R} {K}" {
        // as `crate::unit::p::flow`'s `compare_branch` on a 16-bit register
        if r.is_acc() || Reg::of(o.f(b'S')) != r {
            return None;
        }
        let k = o.f(b'K') as u8;
        let (s, k) = if o.f(b'u') == 1 {
            (i64::from(v as u16), i64::from(k))
        } else {
            (v, i64::from(k as i8))
        };
        return Some(match o.f(b'R') & 3 {
            0 => s == k,
            1 => s < k,
            2 => s >= k,
            _ => s != k,
        });
    }
    match Cond::decode(o.f(b'C')) {
        Cond::Compare(s, op) if o.has(b'C') && s == r => Some(op.holds(v)),
        _ => None,
    }
}

/// Whether bundle `b` has the shape of a candidate's J (rule 1), its target aside.
fn branch<B: C55xBus>(b: &Bundle<B>) -> bool {
    let o = &b.a;
    b.b().is_none()
        && b.stop().is_none()
        && b.rule == 0
        && !b.second_alone
        && !b.xcc
        && plain_fetch(b)
        && o.handler.is_some()
        && o.mem().is_none()
        && o.insn.quals().is_empty()
        && o.row().flow == ngfxe_isa_c55x::Flow::CondJump
}

/// The port of pre-decoded bundles `h` and `j`, if they are a candidate whose J is at `mid`.
fn poll_shape<B: C55xBus>(h: Option<&Bundle<B>>, j: Option<&Bundle<B>>, mid: u32) -> Option<u16> {
    let (h, j) = (h?, j?);
    if h.next != mid || j.a.pc != mid || !branch(j) || j.a.insn.label(j.next) != Some(h.a.pc) {
        return None;
    }
    let (port, u) = head(h)?;
    if let Use::Load(r) = u {
        // the port's answer decides, by itself
        taken_with(j, r, 0)?;
    }
    Some(port)
}

/// The port bundles `h` and `j` (at `h.next`) poll, if they are a candidate's H and J. A translator leaves them to the
/// core when its bus may hold the port steady, as it leaves a repeated `NOP` ([`crate::nopwait::lone_nop`]).
#[must_use]
pub fn poll_port_of<B: C55xBus>(h: &Bundle<B>, j: &Bundle<B>) -> Option<u16> {
    poll_shape(Some(h), Some(j), j.a.pc)
}

impl<B: C55xBus> Lead3<B> {
    /// What the poll wait did since the core was made; not state.
    #[must_use]
    pub fn poll_waits(&self) -> PollWaits {
        self.run.polls
    }

    /// Forgets the record (the section visited, a reset, code written).
    pub(crate) fn poll_forget(&mut self) {
        if self.poll_pcs[0] != u32::MAX {
            *self.poll = PollNote::new();
            self.poll_pcs = [u32::MAX; 2];
        }
    }

    /// Code written over program bytes `[lo, hi)`: forgets the record when they hold its loop.
    pub(crate) fn poll_code(&mut self, lo: u32, hi: u32) {
        let [head, mid] = self.poll_pcs;
        if head != u32::MAX && lo < mid.saturating_add(8) && head < hi {
            self.poll_forget();
        }
    }

    fn visit_now(&self) -> Visit {
        Visit {
            regs: self.core.regs,
            first_pc: self.core.trips.first_pc,
            lines: self.run.lines,
            instret: self.core.instret,
            cycles: self.core.cycles,
            trips: self.core.trips.hits,
            icache: self.icache.counts(),
            changes: self.icache.changes,
            answer: None,
        }
    }

    /// After an interpreted bundle at `from`: notes the visit, finds and confirms candidates (rules 1–2). Two compares
    /// unless the core stands at a candidate's J or a branch just sent it back at most 8 bytes (H and J lie within 8).
    #[inline(always)]
    pub(crate) fn poll_visit(&mut self, bus: &mut B, from: u32) {
        let pc = self.core.regs.pc;
        if pc == self.poll_pcs[1] || from.wrapping_sub(pc).wrapping_sub(1) < 8 {
            self.poll_visit_at(bus, pc, from);
        }
    }

    /// [`Lead3::poll_visit`]'s work, at `pc` after the bundle at `from`.
    #[inline(never)]
    fn poll_visit_at(&mut self, bus: &mut B, pc: u32, from: u32) {
        let [head, mid] = self.poll_pcs;
        let phase = if pc == head && from == mid {
            0
        } else if pc == mid && from == head {
            1
        } else if from > pc && from - pc <= 8 && self.core.regs.loop_ctx == 0 {
            // a branch back over one bundle: a new candidate, when its shape is one
            let Some(port) = poll_shape(self.cache.peek(pc), self.cache.peek(from), from) else {
                return;
            };
            *self.poll = PollNote {
                port,
                ..PollNote::new()
            };
            self.poll_pcs = [pc, from];
            0
        } else {
            return;
        };
        self.poll_note(bus, phase);
    }

    /// After a translated run from `pc0` that began at instruction count `n0`: a one-bundle run is noted as an
    /// interpreted bundle (the translator's lockstep), so a J run as a block (H is left to the core) counts as J's run
    /// back to H.
    #[inline(always)]
    pub(crate) fn poll_after_block(&mut self, bus: &mut B, pc0: u32, n0: u64) {
        if self.core.instret == n0.wrapping_add(1) {
            self.poll_visit(bus, pc0);
        }
    }

    #[cold]
    #[inline(never)]
    fn poll_note(&mut self, bus: &mut B, phase: usize) {
        let mut v = self.visit_now();
        if phase == 1 {
            // right after the read, in its step: what it answered, if the bus holds it steady
            v.answer = bus.port_steady(self.poll.port).map(|(a, _)| a);
        }
        let n = &mut *self.poll;
        if phase == 1 {
            // J one instruction after H; otherwise the H seen is not this J's
            n.at[1] = Some(v);
            if n.at[0].is_none_or(|h| h.instret.wrapping_add(1) != v.instret) {
                n.at[0] = None;
            }
            return;
        }
        let (Some(h), Some(j)) = (n.at[0], n.at[1]) else {
            n.at = [Some(v), None];
            return;
        };
        n.at = [Some(v), None];
        let round = h.instret.wrapping_add(1) == j.instret && j.instret.wrapping_add(1) == v.instret;
        let same = round
            && j.answer.is_some()
            && v.regs.with_ages_of(&h.regs) == h.regs
            && v.first_pc == h.first_pc
            && h.lines == j.lines
            && j.lines == v.lines
            && h.icache[1..] == v.icache[1..]
            // a bundle of cacheable memory came from the cache: with the cache off its fetch is the bus's to note
            && self.poll_cached(h.icache[0] != j.icache[0], j.icache[0] != v.icache[0]);
        let n = &mut *self.poll;
        if !same {
            n.ok = None;
            return;
        }
        let delta = |a: &Visit, b: &Visit| {
            let mut trips = [0; N_TRIPS];
            for (i, t) in trips.iter_mut().enumerate() {
                *t = b.trips[i].wrapping_sub(a.trips[i]);
            }
            Delta {
                cycles: b.cycles.wrapping_sub(a.cycles),
                trips,
                hits: b.icache[0].wrapping_sub(a.icache[0]),
            }
        };
        let c = Confirmed {
            regs: [v.regs, j.regs],
            first_pc: v.first_pc,
            lines: v.lines,
            d: [delta(&h, &j), delta(&j, &v)],
            answer: j.answer.unwrap_or(0),
            changes: v.changes,
        };
        if n.ok.is_none() {
            self.run.polls.confirmed += 1;
        }
        n.ok = Some(c);
    }

    /// Whether each of the record's bundles in cacheable memory hit the cache (`h`, `j`: H's fetch did, J's did).
    fn poll_cached(&self, h: bool, j: bool) -> bool {
        let [head, mid] = self.poll_pcs;
        let held = |pc, hit| self.cache.peek(pc).is_some_and(|b: &Bundle<B>| !b.cacheable || hit);
        held(head, h) && held(mid, j)
    }

    /// Where the core stands in a confirmed poll, if it does: at H or J in the confirmed state (rule 2), nothing
    /// pending, the loop's code as decoded. The boundary is not asked: an interrupt may still be due there. Two
    /// compares unless the core stands at a candidate's H or J.
    #[must_use]
    #[inline(always)]
    pub fn poll_wait(&self) -> Option<PollWait> {
        let pc = self.core.regs.pc;
        if pc != self.poll_pcs[0] && pc != self.poll_pcs[1] {
            return None;
        }
        self.poll_wait_at()
    }

    /// [`Lead3::poll_wait`]'s work, the core at a candidate's H or J.
    #[inline(never)]
    fn poll_wait_at(&self) -> Option<PollWait> {
        let n = &*self.poll;
        let ok = n.ok.as_ref()?;
        let r = &self.core.regs;
        let [head, mid] = self.poll_pcs;
        let phase = if r.pc == head {
            0
        } else if r.pc == mid {
            1
        } else {
            return None;
        };
        if r.idle
            || self.run.stop.is_some()
            || self.run.pending != Pending::None
            || !self.run.bps.is_empty()
            || !self.run.predecode
            || self.planted()
            || self.run.lines != ok.lines
            || self.icache.changes != ok.changes
            || self.core.trips.first_pc != ok.first_pc
            || n.at[phase].is_none_or(|v| v.instret != self.core.instret)
            || r.with_ages_of(&ok.regs[phase]) != ok.regs[phase]
            || poll_shape(self.cache.peek(head), self.cache.peek(mid), mid) != Some(n.port)
        {
            return None;
        }
        Some(PollWait {
            port: n.port,
            phase: phase as u8,
            cycles: [ok.d[0].cycles, ok.d[1].cycles],
            answer: ok.answer,
        })
    }

    /// Whether confirmed poll `w` goes on alike with answer `a` in place of the confirmed one, which the record then
    /// takes (rule 2): H's flag is the same for both; or H loads the answer and J branches back with it, the core at H,
    /// so that nothing of the last answer is read again.
    #[must_use]
    pub fn poll_answers(&mut self, w: PollWait, a: u16) -> bool {
        let [head_pc, mid] = self.poll_pcs;
        let sx = crate::status::get(self.core.cfg.status, &self.core.regs, Mode::Sxmd);
        let (Some(h), Some(j)) = (self.cache.peek(head_pc), self.cache.peek(mid)) else {
            return false;
        };
        let (Some((_, u)), Some(ok)) = (head(h), self.poll.ok.as_mut()) else {
            return false;
        };
        match u {
            Use::Any(k) if (a & k != 0) == (ok.answer & k != 0) => {}
            Use::Equal(k) if (a == k) == (ok.answer == k) => {}
            Use::Load(r) if w.phase == 0 && taken_with(j, r, loaded(r, a, sx)) == Some(true) => {
                for regs in &mut ok.regs {
                    match r {
                        Reg::T(n) => regs.t[usize::from(n & 3)] = a,
                        Reg::Ar(n) => regs.ar[usize::from(n & 7)] = a,
                        Reg::Ac(n) => regs.ac[usize::from(n & 3)] = loaded(r, a, sx) as u64 & AC_MASK,
                    }
                }
            }
            _ => return false,
        }
        ok.answer = a;
        true
    }

    /// The local time at which the `i`th read (from 0) of a pass of poll `w` from where the core stands starts.
    #[must_use]
    pub(crate) fn poll_read_at(clock: &crate::Clock, w: PollWait, i: u64) -> u64 {
        let per = w.cycles[0].wrapping_add(w.cycles[1]);
        let first = if w.phase == 0 { 0 } else { w.cycles[1] };
        clock.advanced(first.wrapping_add(i.wrapping_mul(per))).local
    }

    /// The cycles of `m` bundles from `w`'s phase: whole iterations, plus the phase's bundle when `m` is odd.
    fn poll_cycles(w: PollWait, m: u64) -> u64 {
        let per = w.cycles[0].wrapping_add(w.cycles[1]);
        (m / 2)
            .wrapping_mul(per)
            .wrapping_add(if m % 2 == 1 { w.cycles[usize::from(w.phase)] } else { 0 })
    }

    /// The bundles of poll `w` that start before local time `t`, and the local time after them: where
    /// [`Lead3::poll_pass`] would leave the core, without moving it.
    #[must_use]
    pub fn poll_landing(&self, w: PollWait, t: u64) -> (u64, u64) {
        let per = w.cycles[0].wrapping_add(w.cycles[1]);
        if self.clock.local >= t || w.cycles[0] == 0 || w.cycles[1] == 0 {
            return (0, self.clock.local);
        }
        // the first whole iteration that ends at or after `t` (as in `Lead3::nop_landing`), then whether its first
        // bundle already ends there
        let k = self.clock.first_at(per, t).max(1);
        let base = (k - 1).wrapping_mul(per);
        let odd = self
            .clock
            .advanced(base.wrapping_add(w.cycles[usize::from(w.phase)]))
            .local
            >= t;
        let m = if odd { 2 * k - 1 } else { 2 * k };
        (m, self.clock.advanced(Self::poll_cycles(w, m)).local)
    }

    /// Passes the bundles of poll `w` that start before local time `t` (rule 3) and returns their port reads, for the
    /// caller to count on the bus. The caller has taken the boundary the core stands at, which took and changed
    /// nothing, and knows the read answers as it did until `t`.
    pub fn poll_pass(&mut self, w: PollWait, t: u64) -> u64 {
        let (m, _) = self.poll_landing(w, t);
        self.poll_apply(w, m)
    }

    /// Passes `m` bundles of poll `w` from where the core stands (rule 3) and returns the reads among them.
    pub fn poll_apply(&mut self, w: PollWait, m: u64) -> u64 {
        if m == 0 {
            return 0;
        }
        let Some(ok) = self.poll.ok else { return 0 };
        let p = u64::from(w.phase);
        let c = Self::poll_cycles(w, m);
        self.clock.advance(c);
        self.core.cycles = self.core.cycles.wrapping_add(c);
        self.core.instret = self.core.instret.wrapping_add(m);
        let (whole, odd) = (m / 2, m % 2 == 1);
        for i in 0..N_TRIPS {
            let per = ok.d[0].trips[i].wrapping_add(ok.d[1].trips[i]);
            let one = if odd { ok.d[usize::from(w.phase)].trips[i] } else { 0 };
            self.core.trips.hits[i] = self.core.trips.hits[i]
                .wrapping_add(whole.wrapping_mul(per))
                .wrapping_add(one);
        }
        let per = ok.d[0].hits.wrapping_add(ok.d[1].hits);
        let one = if odd { ok.d[usize::from(w.phase)].hits } else { 0 };
        self.icache.hits = self.icache.hits.wrapping_add(whole.wrapping_mul(per)).wrapping_add(one);
        // the landing phase's registers, the ages counted on (one per instruction, saturating)
        let q = ((p + m) % 2) as usize;
        let mut r = ok.regs[q].with_ages_of(&self.core.regs);
        r.flow.age(u8::try_from(m).unwrap_or(u8::MAX));
        self.core.regs = r;
        // the last bundle passed: H when the core lands at J, J when at H
        let last = self.poll_pcs[1 - q];
        self.run.last = Last {
            entry: None,
            bundle: Some(last),
        };
        // reads: H's bundles among the `m`
        let reads = if p == 0 { m.div_ceil(2) } else { m / 2 };
        // the visit where the core lands: the record goes on from here
        let v = self.visit_now();
        self.poll.at = if q == 0 { [Some(v), None] } else { [None, Some(v)] };
        let s = &mut self.run.polls;
        s.passes += 1;
        s.bundles += m;
        s.reads += reads;
        reads
    }
}

#[cfg(test)]
mod tests {
    //! A run that passes a confirmed poll leaves the core, its counts and the bus's where the interpreted run leaves
    //! them.

    use alloc::format;
    use alloc::vec::Vec;

    use ngfxe_emu_core::{Origin, RunExit, Time};
    use ngfxe_isa_c55x::encode::encode_bits;

    use crate::bus::{BusFault, C55xBus};
    use crate::config::Config;
    use crate::harness::BareBus;
    use crate::{Lead3, Tripwires};

    /// The polled port.
    const P: u16 = 0x821F;
    /// Master ticks a step (the UPP's).
    const STEP: u64 = 90;

    fn asm(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
        let e = encode_bits(bits, fields, false, ext, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
        out.extend_from_slice(e.bytes());
    }

    /// At 0x1000, the shape of the later DSP generation's frame-sync wait: `BAND port(#P), #4, TC1` and `BCC` back
    /// while TC1, then the same while !TC1, then `B` to itself.
    fn program() -> BareBus {
        let mut code = Vec::new();
        let band = "11110010 MMMMMMMM kkkkkkkk kkkkkkkk";
        let bcc = "0000010E xCCCCCCC LLLLLLLL";
        asm(&mut code, band, &[(b'M', 0x51), (b'k', 4)], Some(u32::from(P)));
        asm(&mut code, bcc, &[(b'C', 0x64), (b'L', 0xF7)], None);
        asm(&mut code, band, &[(b'M', 0x51), (b'k', 4)], Some(u32::from(P)));
        asm(&mut code, bcc, &[(b'C', 0x74), (b'L', 0xF7)], None);
        asm(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], None);
        assert_eq!(code.len(), 0x14);
        let mut b = BareBus::new();
        b.map_ram("ram", 0, 0x2_0000);
        b.load(0x1000, &code);
        b
    }

    /// A bus with the machine's steps whose port `P` is the frame sync: while `on`, bit 2 high over the first half of
    /// each `frame` steps from step `start`, declared steady to its next edge when `steady`. It counts real and passed
    /// reads.
    struct Sync {
        bus: BareBus,
        now: u64,
        on: bool,
        start: u64,
        frame: u64,
        steady: bool,
        reads: u64,
        passed: u64,
        other: u64,
    }

    impl Sync {
        fn new(on: bool, steady: bool) -> Sync {
            Sync {
                bus: program(),
                now: 0,
                on,
                start: 7,
                frame: 26,
                steady,
                reads: 0,
                passed: 0,
                other: 0,
            }
        }

        fn high(&self, now: u64) -> bool {
            self.on && now.saturating_sub(self.start) % self.frame < self.frame / 2
        }
    }

    impl C55xBus for Sync {
        fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
            self.bus.fetch(addr, buf)
        }
        fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
            self.other += 1;
            self.bus.read(word, at)
        }
        fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
            self.other += 1;
            self.bus.write(word, value, at)
        }
        fn io_read(&mut self, port: u16, _: Origin) -> Result<u16, BusFault> {
            if port != P {
                self.other += 1;
                return Ok(0);
            }
            self.reads += 1;
            Ok(if self.high(self.now) { 4 } else { 0 })
        }
        fn io_write(&mut self, _: u16, _: u16, _: Origin) -> Result<(), BusFault> {
            self.other += 1;
            Ok(())
        }

        fn pass_nops(&mut self) -> bool {
            true
        }
        fn port_steady(&mut self, port: u16) -> Option<(u16, u64)> {
            if !self.steady || port != P {
                return None;
            }
            let s = self.high(self.now);
            let v = if s { 4 } else { 0 };
            if !self.on {
                return Some((v, u64::MAX));
            }
            let mut t = self.now + 1;
            while self.high(t) == s {
                t += 1;
            }
            Some((v, t * STEP))
        }
        fn pass_port_reads(&mut self, port: u16, n: u64) {
            assert_eq!(port, P);
            self.reads += n;
            self.passed += n;
        }
    }

    impl ngfxe_emu_core::StepCrossing for Sync {
        fn cross_step(&mut self, local: u64) -> Option<u64> {
            let to = local / STEP;
            self.now = to;
            Some((to + 1) * STEP)
        }
    }

    fn core(num: u64, den: u64) -> Lead3<Sync> {
        let mut c = Lead3::new(Config::lead3());
        c.force_pc(0x1000);
        c.set_rate(num, den);
        c
    }

    /// Where a core stands: its registers, counts, time and remainder, tripwires and instruction cache counts.
    fn whole<B: C55xBus>(c: &Lead3<B>) -> (crate::Regs, u64, u64, u64, u64, Tripwires, [u64; 4]) {
        (
            *c.regs(),
            c.instret(),
            c.cycles(),
            c.local().0,
            c.clock().frac,
            *c.tripwires(),
            c.icache().counts(),
        )
    }

    /// Runs `c` on `b` in runs of `run` master ticks, each across the steps to its limit, to `end`.
    fn runs(c: &mut Lead3<Sync>, b: &mut Sync, run: u64, end: u64) {
        let mut t = 0;
        while t < end {
            t = (t + run).min(end);
            if c.local().0 >= t {
                continue;
            }
            // the machine at the step the core's time is in, as the node runs it
            b.now = c.local().0 / STEP;
            let edge = ((b.now + 1) * STEP).min(t);
            assert_eq!(c.run_ahead(b, Time(t), Time(edge)), RunExit::Limit);
        }
    }

    /// In runs of many lengths (shorter than a bundle, a step, longer than a frame), at 18 ticks a cycle and the
    /// 3220's 90/7, the sync running or stopped; the core gets past both waits once the sync rises.
    #[test]
    fn the_poll_wait_leaves_the_core_where_the_interpreter_does() {
        let end = 200 * 26 * STEP;
        for (num, den) in [(18, 1), (90, 7)] {
            for on in [true, false] {
                for run in [7, 90, 133, 900, 9_001, 50_000] {
                    let (mut a, mut ab) = (core(num, den), Sync::new(on, true));
                    let (mut b, mut bb) = (core(num, den), Sync::new(on, false));
                    runs(&mut a, &mut ab, run, end);
                    runs(&mut b, &mut bb, run, end);
                    let what = format!("{num}/{den}, on {on}, runs of {run}");
                    assert_eq!(whole(&a), whole(&b), "{what}");
                    assert_eq!((ab.reads, ab.now, ab.other), (bb.reads, bb.now, bb.other), "{what}");
                    assert_eq!(bb.passed, 0);
                    let p = a.poll_waits();
                    assert!(p.confirmed > 0 && p.reads == ab.passed, "{what}: {p:?}");
                    if run >= 900 {
                        assert!(
                            ab.passed * 2 > ab.reads,
                            "{what}: most reads passed ({} of {})",
                            ab.passed,
                            ab.reads
                        );
                    }
                    if on {
                        assert_eq!(a.regs().pc, 0x1012, "{what}: past both waits");
                    } else {
                        assert!((0x1009..0x1012).contains(&a.regs().pc), "{what}: in the second wait");
                    }
                }
            }
        }
    }

    /// A translator that runs the poll's branch J (at 0x1006 or 0x100F) as a one-bundle block (the core's step) and
    /// declines everywhere else.
    struct JBlocks;

    impl crate::xlat::Blocks<Sync> for JBlocks {
        fn run_blocks(&mut self, core: &mut Lead3<Sync>, bus: &mut Sync, limit: u64, _: u64) -> u64 {
            let pc = core.regs().pc;
            if (pc == 0x1006 || pc == 0x100F) && core.local().0 < limit {
                let _ = core.bundle(bus);
                return 1;
            }
            0
        }
    }

    /// With every J run as a translated block, the core counts the block back to the head as a visit, so it still
    /// confirms and passes the poll, and ends where the interpreted run does.
    #[test]
    fn a_poll_whose_branch_runs_translated_is_passed_as_the_interpreter_runs_it() {
        let end = 60 * 26 * STEP;
        for run in [900, 9_001] {
            let (mut a, mut ab) = (core(90, 7), Sync::new(true, true));
            let (mut b, mut bb) = (core(90, 7), Sync::new(true, false));
            let mut t = 0;
            while t < end {
                t = (t + run).min(end);
                for (c, bus) in [(&mut a, &mut ab), (&mut b, &mut bb)] {
                    if c.local().0 >= t {
                        continue;
                    }
                    bus.now = c.local().0 / STEP;
                    let edge = ((bus.now + 1) * STEP).min(t);
                    let _ = c.run_ahead_with(bus, Time(t), Time(edge), Some(&mut JBlocks));
                }
            }
            assert_eq!(whole(&a), whole(&b), "runs of {run}");
            assert_eq!((ab.reads, ab.now), (bb.reads, bb.now), "runs of {run}");
            assert!(
                ab.passed > 0 && a.poll_waits().confirmed > 0,
                "runs of {run}: {:?}",
                a.poll_waits()
            );
        }
    }

    use crate::status::Mode;

    /// Steps between two of the counter's edges.
    const EDGE: u64 = 24;

    /// A bus with the machine's steps whose port `P` is a counter, up by one each `EDGE` steps from `base`, declared
    /// steady to its next edge when `steady`; its program memory cacheable where `cached`. It keeps each read's step and
    /// answer, real or passed, and counts the passed ones and what a fetch outside the cache notes.
    struct Counter {
        bus: BareBus,
        now: u64,
        base: u16,
        steady: bool,
        cached: bool,
        reads: Vec<(u64, u16)>,
        passed: u64,
        fetched: u64,
    }

    impl Counter {
        fn at(&self, now: u64) -> u16 {
            self.base.wrapping_add((now / EDGE) as u16)
        }
    }

    impl C55xBus for Counter {
        fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
            self.bus.fetch(addr, buf)
        }
        fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
            self.bus.read(word, at)
        }
        fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
            self.bus.write(word, value, at)
        }
        fn io_read(&mut self, port: u16, _: Origin) -> Result<u16, BusFault> {
            assert_eq!(port, P);
            let v = self.at(self.now);
            self.reads.push((self.now, v));
            Ok(v)
        }
        fn io_write(&mut self, _: u16, _: u16, _: Origin) -> Result<(), BusFault> {
            Ok(())
        }
        fn fetch_wait(&mut self, _: u32, len: u32) -> u64 {
            if self.cached {
                45 * u64::from(len.div_ceil(2))
            } else {
                0
            }
        }
        fn cacheable(&mut self, _: u32) -> bool {
            self.cached
        }
        fn fill_wait(&mut self, _: u32, bytes: u32) -> u64 {
            u64::from(bytes)
        }
        fn fetched(&mut self, _: u32, _: u32) {
            self.fetched += 1;
        }
        fn pass_nops(&mut self) -> bool {
            true
        }
        fn port_steady(&mut self, port: u16) -> Option<(u16, u64)> {
            (self.steady && port == P).then(|| (self.at(self.now), (self.now / EDGE + 1) * EDGE * STEP))
        }
        fn pass_port_reads_at(&mut self, port: u16, pc: u32, n: u64, at: &dyn Fn(u64) -> u64) {
            assert_eq!((port, pc), (P, 0x1000));
            for i in 0..n {
                let step = at(i) / STEP;
                self.reads.push((step, self.at(step)));
            }
            self.passed += n;
        }
    }

    impl ngfxe_emu_core::StepCrossing for Counter {
        fn cross_step(&mut self, local: u64) -> Option<u64> {
            self.now = local / STEP;
            Some((self.now + 1) * STEP)
        }
    }

    /// The waits on a counter, each at 0x1000 with `B` to itself after it: the wait, the counter's first word and
    /// whether the wait ends within the test, first with SXMD set, then with it clear.
    fn counter_waits() -> Vec<(&'static str, Vec<u8>, u16, [bool; 2])> {
        let (mov, cmp) = ("1010DDDD MMMMMMMM", "11110000 MMMMMMMM KKKKKKKK KKKKKKKK");
        let (bcc, bcck) = ("0000010E xCCCCCCC LLLLLLLL", "01101111 SSSSRRxu KKKKKKKK LLLLLLLL");
        let port = Some(u32::from(P));
        let load = |d: u32, j: &str, fields: &[(u8, u32)], back: u32| {
            let mut c = Vec::new();
            asm(&mut c, mov, &[(b'D', d), (b'M', 0x51)], port);
            let mut f = fields.to_vec();
            f.push((b'L', back));
            asm(&mut c, j, &f, None);
            asm(&mut c, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], None);
            c
        };
        let mut equal = Vec::new();
        asm(&mut equal, cmp, &[(b'M', 0x51), (b'K', 0x0123)], port);
        asm(&mut equal, bcc, &[(b'C', 0x74), (b'L', 0xF7)], None);
        asm(&mut equal, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], None);
        let k = |s: u32, r: u32, u: u32, k: u32| [(b'S', s), (b'R', r), (b'u', u), (b'K', k)];
        alloc::vec![
            ("T1 != 0", load(5, bcc, &[(b'C', 0x15)], 0xF9), 0xFFE0, [true; 2]),
            ("AR2 < 0", load(10, bcc, &[(b'C', 0x2A)], 0xF9), 0xFFD8, [true; 2]),
            ("AC1 != 0", load(1, bcc, &[(b'C', 0x11)], 0xF9), 0xFFE8, [true; 2]),
            ("AC1 >= 0", load(1, bcc, &[(b'C', 0x51)], 0xF9), 0x7FE0, [true, false]),
            ("T0 >= -128", load(4, bcck, &k(4, 2, 0, 0x80), 0xF8), 0x7FE8, [true; 2]),
            (
                "AR3 < 240 without a sign",
                load(11, bcck, &k(11, 1, 1, 0xF0), 0xF8),
                0x00D0,
                [true; 2]
            ),
            (
                "AC0 < 100, a branch the wait leaves alone",
                load(0, bcck, &k(0, 1, 0, 100), 0xF8),
                0x0050,
                [true; 2]
            ),
            ("the word is not 0x0123", equal, 0x0100, [true; 2]),
            (
                "T1 != 0, which stays",
                load(5, bcc, &[(b'C', 0x15)], 0xF9),
                0x0001,
                [false; 2]
            ),
        ]
    }

    /// A wait on a counter goes on from one of its words to the next without another confirmation, up to the word that
    /// ends it, and leaves the core, its clock and each read's step and answer as the interpreted run does; its code in
    /// memory that does not wait, or in the instruction cache. With the cache off the fetches are the bus's to note, and
    /// nothing passes.
    #[test]
    fn a_wait_on_a_counter_goes_on_over_its_words() {
        let end = 60 * EDGE * STEP;
        for (i, (what, code, base, ends)) in (0..2).flat_map(|i| counter_waits().into_iter().map(move |w| (i, w))) {
            for (cached, on) in [(false, false), (true, true), (true, false)] {
                for run in [7, 90, 900, 9_001, end] {
                    let make = |steady| {
                        let mut bus = BareBus::new();
                        bus.map_ram("ram", 0, 0x2_0000);
                        bus.load(0x1000, &code);
                        let b = Counter {
                            bus,
                            now: 0,
                            base,
                            steady,
                            cached,
                            reads: Vec::new(),
                            passed: 0,
                            fetched: 0,
                        };
                        let mut c: Lead3<Counter> = Lead3::new(Config::lead3());
                        c.force_pc(0x1000);
                        c.set_rate(18, 1);
                        assert!(c.set_mode(Mode::Caen, on) && c.set_mode(Mode::Sxmd, i == 0));
                        (c, b)
                    };
                    let ((mut a, mut ab), (mut b, mut bb)) = (make(true), make(false));
                    let what = format!("{what}, SXMD {}, cached {cached}, cache on {on}, runs of {run}", 1 - i);
                    let (mut t, mut n) = (0, 0);
                    while t < end {
                        t = (t + run).min(end);
                        if a.local().0 >= t {
                            continue;
                        }
                        n += 1;
                        for (c, bus) in [(&mut a, &mut ab), (&mut b, &mut bb)] {
                            // now and then the cache loses its lines between two runs
                            if n % 5 == 0 {
                                c.icache.clear();
                            }
                            bus.now = c.local().0 / STEP;
                            let edge = ((bus.now + 1) * STEP).min(t);
                            assert_eq!(c.run_ahead(bus, Time(t), Time(edge)), RunExit::Limit);
                        }
                        // wherever a run ends: before the read too, with the register as the last read left it
                        assert_eq!(whole(&a), whole(&b), "{what}: the run to {t}");
                    }
                    assert!(ab.reads == bb.reads, "{what}: the reads");
                    assert_eq!((ab.now, ab.fetched), (bb.now, bb.fetched), "{what}");
                    assert_eq!(a.regs().pc >= 0x1007, ends[i], "{what}: ended at {:#x}", a.regs().pc);
                    let p = a.poll_waits();
                    if (cached && !on) || what.starts_with("AC0") {
                        assert_eq!((p.passes, p.confirmed), (0, 0), "{what}");
                        continue;
                    }
                    assert_eq!(p.reads, ab.passed, "{what}");
                    if run >= 9_001 {
                        let words = 1 + ab.reads.last().map_or(0, |r| r.0) / EDGE;
                        assert!(
                            ab.passed * 4 > ab.reads.len() as u64 * 3,
                            "{what}: {p:?} of {}",
                            ab.reads.len()
                        );
                        assert!(p.confirmed <= 5 && words > 20, "{what}: {p:?} over {words} words");
                    }
                }
            }
        }
    }

    /// A poll confirmed in one half of a frame passes nothing in the next, where the read answers otherwise (runs of 7
    /// master ticks), and the core leaves each wait at the interpreted run's edge.
    #[test]
    fn a_poll_confirmed_before_its_answer_moved_passes_nothing_after() {
        let end = 4 * 26 * STEP;
        for (num, den) in [(18, 1), (90, 7)] {
            let (mut a, mut ab) = (core(num, den), Sync::new(true, true));
            let (mut b, mut bb) = (core(num, den), Sync::new(true, false));
            runs(&mut a, &mut ab, 7, end);
            runs(&mut b, &mut bb, 7, end);
            assert_eq!(whole(&a), whole(&b), "{num}/{den}");
            assert_eq!((ab.reads, ab.now), (bb.reads, bb.now), "{num}/{den}");
            assert!(ab.passed > 0, "{num}/{den}: passes made");
            assert_eq!(a.regs().pc, 0x1012, "{num}/{den}: past both waits");
        }
    }
}
