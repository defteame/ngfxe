// SPDX-License-Identifier: MPL-2.0

//! The repeated-NOP wait: a single repeat of a lone `NOP` passes as time, in closed form. The later DSP generation's
//! program waits in `RPT …` + `NOP` where the earlier generation executes `IDLE`: ~1,860 cycles in its idle path,
//! 29–44 % of its instructions in a call and 62 % of its boot's first seconds \[C:run\]. The rule is a shape, never an
//! address list:
//!
//! 1. A candidate ([`Lead3::nop_wait`]): the core before an iteration of a plain single repeat (`RPT`, `RPTADD`,
//!    `RPTSUB`: the loop context's bit 7, not `RPTCC`'s) of one pre-decoded `NOP` with no qualifier, stop or pair. The
//!    program-flow unit's bookkeeping holds nothing of the bundle before (no `XCC` verdict, loop decision, branch
//!    category, `ST3_55` bit or pre-2.2 INTM window), and the tripwires' memory of BRC0, BRC1 and MPNMC is current. No
//!    reset vector, debugger's pc or stall is pending; no breakpoint, no planted fault. An iteration then changes only
//!    RPTC (one down, [`crate::unit::p`]'s `next_iteration`), the instructions retired, the cycles (the plain class, no
//!    wait: the repeat's set-up made the fetch and it accesses nothing), the clock and the ages (saturating).
//! 2. The boundary before an iteration samples the interrupt inputs and may accept an interrupt
//!    ([`crate::unit::p::boundary`]). Acceptance never reads RPTC or the ages, so with the same inputs every boundary
//!    of the repeat does what the first did: after the step took the first, taking and changing nothing, the
//!    iterations pass as time until the inputs change. Acceptance stays the core's (`intr::accept`, whatever its INTM
//!    rules).
//! 3. The pass ([`Lead3::nop_pass`]) runs the `m` iterations that start before a time `t` at once, never the last
//!    (`RPTC` = 0), moving RPTC, the counts, the clock (one exact advance by the sum, [`crate::Clock::advance`]) and
//!    the ages as `m` interpreted iterations would.
//!
//! It runs inside a run ([`crate::Lead3::run_ahead_with`]) when the bus allows it ([`crate::C55xBus::pass_nops`]), up
//! to the run's end (its limit, or its step's end when the bus will not cross it), and outside one when the node's
//! gate idles the core through the repeat ([`Lead3::nop_wait_until`], [`Lead3::nop_pass`]). Nothing here is state.

use ngfxe_emu_core::time::mul_sat;

use crate::bus::C55xBus;
use crate::cost::CostClass;
use crate::cpu::{Lead3, Pending};
use crate::predecode::Bundle;
use crate::regs::loop_ctx::{COND, SINGLE};

/// What the repeated-NOP wait did ([`Lead3::nop_waits`]); not state.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct NopWaits {
    /// Passes made.
    pub passes: u64,
    /// The iterations (instructions) they passed as time.
    pub iterations: u64,
}

/// A candidate ([`Lead3::nop_wait`]): the core at the boundary before an iteration of a repeated `NOP`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NopWait {
    /// RPTC: the iterations after the one about to run.
    pub left: u16,
    /// An iteration's cycles.
    pub cycles: u64,
}

impl<B: C55xBus> Lead3<B> {
    /// What the repeated-NOP wait did since the core was made; not state.
    #[must_use]
    pub fn nop_waits(&self) -> NopWaits {
        self.run.nops
    }

    /// The candidate the core stands at, if any (rule 1). The boundary itself is not asked: an interrupt may still be
    /// due there (rule 2).
    #[must_use]
    pub fn nop_wait(&self) -> Option<NopWait> {
        if !self.plain_repeat() || !self.cache.peek(self.core.regs.pc).is_some_and(lone_nop) {
            return None;
        }
        Some(NopWait {
            left: self.core.regs.rptc,
            cycles: u64::from(self.core.cfg.cost.of(CostClass::Plain)),
        })
    }

    /// Whether the core stands before an iteration of a plain single repeat, not the last, with nothing left of the
    /// bundle before and nothing pending (rule 1, whatever the bundle repeated).
    #[inline]
    pub(crate) fn plain_repeat(&self) -> bool {
        let r = &self.core.regs;
        if r.loop_ctx & (SINGLE | COND) != SINGLE
            || r.rptc == 0
            || r.idle
            || r.intm_window != 0
            || self.run.stop.is_some()
            || self.run.pending != Pending::None
            || !self.run.bps.is_empty()
            || !self.run.predecode
            || self.planted()
        {
            return false;
        }
        let f = &r.flow;
        !(f.rpt_new
            || f.xcc != 0
            || f.loop_back != 0
            || f.branch_cat != 0
            || f.st3_bit
            || f.brc_seen != r.brc
            || f.mpnmc_seen != self.mode(crate::Mode::Mpnmc))
    }

    /// A candidate whose next boundary is known to take and change nothing (rule 2): the core stands where a pass left
    /// it, and that boundary samples the lines the pass's boundary latched. The node's gate idles such a core.
    #[must_use]
    pub fn nop_steady(&self) -> Option<NopWait> {
        let r = &self.core.regs;
        if self.run.nop_at != Some((self.clock.local, self.core.instret)) || self.run.lines.0 != r.lines {
            return None;
        }
        self.nop_wait()
    }

    /// The local time at which the repeat's last iteration (`RPTC` = 0) starts, the core at candidate `w`'s boundary.
    #[must_use]
    pub fn nop_wait_until(&self, w: NopWait) -> u64 {
        self.nop_time(w, u64::from(w.left)).0
    }

    /// The local time and the clock's remainder after `m` iterations of candidate `w`, in one advance (the same result
    /// as one by one, [`crate::Clock::advance`]).
    fn nop_time(&self, w: NopWait, m: u64) -> (u64, u64) {
        let c = self.clock.advanced(mul_sat(m, w.cycles));
        (c.local, c.frac)
    }

    /// The iterations of candidate `w` that start before local time `t` (at most all but the last), and the local time
    /// after them: where [`Lead3::nop_pass`] would leave the core, without moving it. In 64 bits whenever the products
    /// fit: the node asks at every sampling while it idles the core.
    #[must_use]
    pub fn nop_landing(&self, w: NopWait, t: u64) -> (u64, u64) {
        // the first iteration whose boundary is at or after `t`
        let m = self.clock.first_at(w.cycles, t);
        let m = m.min(u64::from(w.left));
        (m, self.nop_time(w, m).0)
    }

    /// Passes the iterations of candidate `w` that start before local time `t` (rule 3) and returns how many. The
    /// caller has taken the boundary the core stands at, which took and changed nothing (rule 2), or knows the inputs
    /// are those of the skipped runs.
    pub fn nop_pass(&mut self, w: NopWait, t: u64) -> u64 {
        let (m, _) = self.nop_landing(w, t);
        self.nop_apply(w, m);
        m
    }

    /// Passes `m` iterations of candidate `w` (at most `w.left`), for runs counted in bundles rather than time
    /// (`ngfxe-xlat-c55x`'s replay of a recording); the caller holds rule 2.
    pub fn nop_apply(&mut self, w: NopWait, m: u64) {
        if m == 0 {
            return;
        }
        let m = m.min(u64::from(w.left));
        let (local, frac) = self.nop_time(w, m);
        self.clock.local = local;
        self.clock.frac = frac;
        self.core.cycles = self.core.cycles.wrapping_add(m.wrapping_mul(w.cycles));
        self.core.instret = self.core.instret.wrapping_add(m);
        let r = &mut self.core.regs;
        r.rptc -= m as u16;
        // the ages count instructions since BRC0, BRC1 and MPNMC last changed, saturating (`unit::p::remember`)
        r.flow.age(u8::try_from(m).unwrap_or(u8::MAX));
        self.run.last = crate::cpu::Last {
            entry: None,
            bundle: Some(r.pc),
        };
        self.run.nops.passes += 1;
        self.run.nops.iterations += m;
        self.run.nop_at = Some((local, self.core.instret));
    }
}

/// Whether bundle `b` is one plain `NOP` or `NOP_16` (no qualifier, pair, stop or broken rule): the wait's repeated
/// body, which a translator leaves to the core.
#[must_use]
pub fn lone_nop<B: C55xBus>(b: &Bundle<B>) -> bool {
    let o = &b.a;
    b.b().is_none()
        && b.stop().is_none()
        && b.rule == 0
        && !b.second_alone
        && !b.xcc
        && matches!(o.row().syntax, "NOP" | "NOP_16")
        && o.insn.quals().is_empty()
        && o.handler.is_some()
}

#[cfg(test)]
mod tests {
    use super::NopWait;
    use crate::harness::BareBus;
    use crate::{Clock, Config, Lead3};

    /// [`Lead3::nop_landing`], on its 64-bit path and its 128-bit fallback (huge local times), is the first boundary at
    /// or after the time asked for, as iterating the clock finds it, capped by the repeat's last iteration.
    #[test]
    fn the_landing_is_the_iterated_clocks() {
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut c: Lead3<BareBus> = Lead3::new(Config::lead3());
        for k in 0..20_000u32 {
            let (num, den) = [(18, 1), (90, 7), (13, 3), (1_000_003, 999_983)][(k % 4) as usize];
            let huge = k % 5 == 0;
            let local = if huge {
                u64::MAX / 8 + next() % 1_000_000
            } else {
                next() % 10_000_000
            };
            c.clock = Clock {
                num,
                den,
                local,
                frac: next() % den,
            };
            let w = NopWait {
                left: (1 + next() % 2_000) as u16,
                cycles: 1 + next() % 3,
            };
            let t = local + next() % 40_000;
            let (m, land) = c.nop_landing(w, t);
            // expected: the clock advanced one iteration at a time
            let mut r = c.clock;
            let mut n = 0u64;
            while r.local < t && n < u64::from(w.left) {
                r.advance(w.cycles);
                n += 1;
            }
            assert_eq!((m, land), (n, r.local), "{num}/{den} from {local} to {t}: {w:?}");
        }
    }
}
