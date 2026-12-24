// SPDX-License-Identifier: MPL-2.0

//! A read-only poll inside a single quiet part of a plain batch. The candidate starts after an
//! empty controller read. Run the ordinary core to every instruction boundary until the registers
//! recur. Record the clock, fold, bus and poll counts at each boundary. A write, another device,
//! an interrupt, a mapping change or an active DSP ends the observation. No pass survives a
//! device phase or the return to the machine. The instruction bytes (including the load
//! interlock's lookahead) and plain data cannot change within that interval.
//!
//! Breakpoints stay armed. The read before recording has already run at least one instruction,
//! consuming any one-shot resume. The ordinary core checks every pc in the pass. A hit rejects
//! the pass before even the ISA tap can resume it. The machine cannot change the breakpoint set
//! inside the batch.

use alloc::vec::Vec;
use ngfxe_cpu_arm::arch::{ArchEvents, ArchMark};
use ngfxe_cpu_arm::{TlbCounts, psr};
use ngfxe_emu_core::{PowerMode, RunExit, Time};
use ngfxe_emu_instruments::polldet::{PollDet, PollLevel};
use ngfxe_part_mem::nor::die::{mode, op};

use super::Wd2Node;
use crate::fabric::ticks;

const MAX_INSNS: usize = 256;
const MAX_SITES: usize = 32;
const MAX_STEPS: u64 = 4096;
const CONTROL: u32 = psr::MODE | psr::I | psr::F | psr::T;

#[derive(Copy, Clone, PartialEq, Eq)]
struct Site {
    pc: u32,
    pa: u32,
}

impl Site {
    // Reports, first visits and changes of value must take the ordinary path.
    fn quiet(self, p: &PollDet, extra: u32) -> bool {
        !p.enabled
            || p.site(self.pc, self.pa).is_some_and(|s| {
                s.size == 4
                    && s.last_value == 0
                    && s.level() >= PollLevel::D1
                    && (s.reported || p.quiet)
                    && s.reads.checked_add(extra).is_some()
            })
    }
}

#[derive(Copy, Clone)]
struct Phase {
    mark: ArchMark,
    reads: u64,
    sources: usize,
}

impl Phase {
    fn same_regs(&self, other: &Self) -> bool {
        self.mark.r == other.mark.r && self.mark.cpsr == other.mark.cpsr && self.mark.spsr == other.mark.spsr
    }
}

struct World {
    events: ArchEvents,
    tlb: TlbCounts,
    view: u64,
}

/// Temporary observation. The vectors keep their storage between plain batches.
#[derive(Default)]
pub(crate) struct Log {
    armed: bool,
    failed: bool,
    last: Option<Site>,
    world: Option<World>,
    phases: Vec<Phase>,
    period: Option<usize>,
    sites: Vec<Site>,
    passes: u64,
    skipped: u64,
}

impl Log {
    #[inline]
    pub(crate) fn recording(&self) -> bool {
        self.world.is_some() && !self.failed
    }

    #[inline]
    pub(crate) fn before(&mut self) {
        self.armed = true;
        self.last = None;
    }

    /// The passes repeated since construction.
    #[inline]
    pub(crate) const fn passes(&self) -> u64 {
        self.passes
    }

    pub(super) fn clear(&mut self) {
        self.armed = false;
        self.failed = false;
        self.last = None;
        self.world = None;
        self.phases.clear();
        self.period = None;
        self.sites.clear();
    }

    #[inline]
    pub(crate) fn reject(&mut self) {
        self.failed |= self.armed;
    }

    pub(crate) fn source(&mut self, pc: u32, pa: u32) {
        if !self.armed {
            return;
        }
        let site = Site { pc, pa };
        self.last = Some(site);
        if self.recording() {
            if self.sites.len() < MAX_SITES {
                self.sites.push(site)
            } else {
                self.reject()
            }
        }
    }

    pub(super) fn instruction(&mut self, mark: ArchMark, reads: u64, exit: RunExit) {
        if exit == RunExit::Limit {
            return;
        }
        let head = self.phases[0];
        let prev = *self.phases.last().expect("recording a pass");
        let index = self.phases.len();
        if exit != RunExit::Yield
            || index > MAX_INSNS
            || ((mark.cpsr ^ head.mark.cpsr) & CONTROL) != 0
            || mark.steps.checked_sub(head.mark.steps) != Some(index as u64)
            || mark.since <= prev.mark.since
            || mark.fold < prev.mark.fold
            || reads < prev.reads
        {
            self.reject();
            return;
        }
        let phase = Phase {
            mark,
            reads,
            sources: self.sites.len(),
        };
        if let Some(p) = self.period {
            // A step may finish inside the next pass. Confirm its whole observed prefix.
            let i = index - p;
            let end = self.phases[p];
            let prefix = self.phases[i];
            if i >= p
                || !phase.same_regs(&prefix)
                || phase.mark.since - end.mark.since != prefix.mark.since - head.mark.since
                || phase.mark.fold - end.mark.fold != prefix.mark.fold - head.mark.fold
                || phase.reads - end.reads != prefix.reads - head.reads
                || self.sites[end.sources..] != self.sites[..prefix.sources]
            {
                self.reject();
                return;
            }
        } else if phase.same_regs(&head) && phase.sources > 0 {
            self.period = Some(index);
        }
        self.phases.push(phase);
    }
}

struct Landing {
    mark: ArchMark,
    reads: u64,
    passes: u64,
    phase: usize,
}

/// The first instruction boundary at or beyond the target, as for a held TIKU pass.
/// The current phase may already include a prefix. The recorded counts are absolute at
/// the original head. The index of the last recorded phase is the pass length.
fn landing(phases: &[Phase], from: usize, current: Phase, last: u64) -> Option<Landing> {
    let head = *phases.first()?;
    let end = *phases.last()?;
    let p = phases.len() - 1;
    if from >= p || last <= current.mark.since {
        return None;
    }
    let prior = phases[from];
    let cost = end.mark.since.checked_sub(head.mark.since)?;
    let start = current
        .mark
        .since
        .checked_sub(prior.mark.since.checked_sub(head.mark.since)?)?;
    let delta = last.checked_sub(start)?;
    let mut q = delta.checked_div(cost)?;
    let rem = delta % cost;
    let mut r = phases.iter().position(|v| v.mark.since - head.mark.since >= rem)?;
    if r == p {
        q = q.checked_add(1)?;
        r = 0
    }
    if q == 0 {
        return None;
    }
    let ph = phases[r];
    let advance = |base: u64, was: u64, total: u64, prefix: u64| {
        total
            .checked_sub(base)?
            .checked_mul(q)?
            .checked_add(prefix.checked_sub(base)?)?
            .checked_sub(was.checked_sub(base)?)
    };
    let n = q
        .checked_mul(p as u64)?
        .checked_add(r as u64)?
        .checked_sub(from as u64)?;
    let mut mark = ph.mark;
    mark.steps = current.mark.steps.checked_add(n)?;
    mark.since = start
        .checked_add(q.checked_mul(cost)?)?
        .checked_add(ph.mark.since - head.mark.since)?;
    mark.fold =
        current
            .mark
            .fold
            .checked_add(advance(head.mark.fold, prior.mark.fold, end.mark.fold, ph.mark.fold)?)?;
    let reads = current
        .reads
        .checked_add(advance(head.reads, prior.reads, end.reads, ph.reads)?)?;
    Some(Landing {
        mark,
        reads,
        passes: q,
        phase: r,
    })
}

impl Wd2Node {
    /// Complete pass boundaries crossed and instructions skipped since construction.
    #[must_use]
    pub fn poll_replays(&self) -> (u64, u64) {
        (self.fab.poll.passes, self.fab.poll.skipped)
    }

    /// The DSP stayed gated and this whole step had no device phase, write or interrupt.
    pub(super) fn after_poll(&mut self, remaining: u64) -> u64 {
        let f = &self.fab;
        let room = remaining
            .min(MAX_STEPS)
            .min(f.quiet_until.saturating_sub(f.cx.now).saturating_sub(1));
        if f.poll.failed || room == 0 || f.mem.stores.has_hits() || f.d.uem.power_state() != PowerMode::On {
            self.fab.poll.clear();
            return 0;
        }
        if let Some(world) = &f.poll.world {
            if world.events != self.cpu.events()
                || world.tlb != self.cpu.mmu().counts()
                || world.view != f.view.generation()
            {
                self.fab.poll.clear();
                return 0;
            }
            if let Some(p) = f.poll.period {
                let ran = self.apply_poll(p, room).unwrap_or(0);
                self.fab.poll.clear();
                return ran;
            }
        } else if let Some(s) = f.poll.last {
            let events = self.cpu.events();
            if events.kept != 0
                || events.waiting
                || !s.quiet(&f.obs.poll, 0)
                || f.d
                    .nor
                    .iter()
                    .any(|v| v.nor.mode != mode::ARRAY || v.nor.op != op::NONE)
            {
                return 0;
            }
            let view = f.view.generation();
            let reads = f.view.counters().n_reads;
            let log = &mut self.fab.poll;
            log.world = Some(World {
                events,
                tlb: self.cpu.mmu().counts(),
                view,
            });
            log.phases.push(Phase {
                mark: self.cpu.mark(),
                reads,
                sources: 0,
            });
        }
        0
    }

    fn apply_poll(&mut self, p: usize, room: u64) -> Option<u64> {
        let f = &mut self.fab;
        let now = f.cx.now.checked_add(room)?;
        let time = Time(ticks(now));
        if time == Time::NEVER
            || f.cx.steps != f.cx.now
            || self.cpu.clock() != self.agents[0].domain
            || self.cpu.count() < self.cpu.count_by(Time(ticks(f.cx.now)))
        {
            return None;
        }
        let log = &f.poll;
        let current = *log.phases.last()?;
        if current.mark != self.cpu.mark() || current.reads != f.view.counters().n_reads {
            return None;
        }
        let from = log.phases.len() - 1 - p;
        let phases = &log.phases[..=p];
        let arrival = landing(phases, from, current, self.cpu.count_by(time))?;
        if self.cpu.end_of(arrival.mark.since) == Time::NEVER {
            return None;
        }
        let steps = arrival.mark.steps.checked_sub(current.mark.steps)?;
        let sites = &log.sites[..phases[p].sources];
        let offset = phases[from].sources;
        let stop = phases[arrival.phase].sources;
        let add = (sites.len() as u64)
            .checked_mul(arrival.passes)?
            .checked_add(stop as u64)?
            .checked_sub(offset as u64)?;
        let _ = f.obs.poll.seq.checked_add(add)?;
        let extra = u32::try_from(add).ok()?;
        if !sites.iter().all(|s| s.quiet(&f.obs.poll, extra)) {
            return None;
        }
        // Validation is complete. First the tail, then whole passes, then the new prefix.
        if f.obs.poll.enabled {
            let mut replay = |part: &[Site]| {
                for s in part {
                    let _ = f.obs.poll.read(&mut f.cx.fx, s.pc, s.pa, 0, 4, 0);
                }
            };
            replay(&sites[offset..]);
            for _ in 1..arrival.passes {
                replay(sites);
            }
            replay(&sites[..stop]);
        }
        f.view.counters_mut().n_reads = arrival.reads;
        self.cpu.set_mark(&arrival.mark);
        f.cx.now = now;
        f.cx.steps = now;
        self.agents[0].local = time;
        self.agents[1].local = time;
        f.long.polls.found(sites.iter().map(|s| (s.pc, s.pa)));
        f.poll.passes = f.poll.passes.saturating_add(arrival.passes);
        f.poll.skipped = f.poll.skipped.saturating_add(steps);
        Some(room)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The count can exceed this tick's target. Leave the excess on the clock
    // and advance only as many instructions as an ordinary run would.
    fn advance(cur: &mut Phase, i: usize, costs: &[u64]) {
        let cost = costs[i];
        cur.mark.steps += 1;
        cur.mark.since += cost;
        cur.mark.fold += cost % 8;
        cur.mark.r[0] = ((i + 1) % costs.len()) as u32;
        cur.reads += u64::from(i.is_multiple_of(2));
        cur.sources += usize::from(i == 0);
    }

    fn pass(costs: &[u64]) -> Vec<Phase> {
        let mut current = Phase {
            mark: ArchMark {
                steps: 123,
                since: 456,
                fold: 33,
                ..ArchMark::default()
            },
            reads: 31,
            sources: 0,
        };
        let mut v = alloc::vec![current];
        for i in 0..costs.len() {
            advance(&mut current, i, costs);
            v.push(current);
        }
        v
    }

    #[test]
    fn every_phase_agrees_with_stepping_to_the_deadline() {
        let mut checked = 0;
        for costs in [
            &[8u64, 24, 16, 32][..],
            &[10, 19, 24, 8, 9, 42, 8],
            &[8, 8, 8, 8, 8, 8, 8, 8, 8, 16, 56],
        ] {
            let v = pass(costs);
            for from in 0..costs.len() {
                let mut current = v[costs.len()];
                for i in 0..from {
                    advance(&mut current, i, costs);
                }
                for units in [32, 38] {
                    for ahead in 0..=56 {
                        for horizon in [1, 2, 3, 4, 5, 8, 13, 26, 63] {
                            let target = current.mark.since - ahead + units * horizon;
                            let mut expected = current;
                            let mut position = from;
                            while expected.mark.since < target {
                                advance(&mut expected, position % costs.len(), costs);
                                position += 1;
                            }
                            let candidate = landing(&v, from, current, target);
                            if position < costs.len() {
                                assert!(candidate.is_none());
                                continue;
                            }
                            let arrived = candidate.expect("crossed a complete boundary");
                            assert_eq!(arrived.mark, expected.mark);
                            assert_eq!(arrived.reads, expected.reads);
                            assert_eq!(arrived.passes, (position / costs.len()) as u64);
                            assert_eq!(arrived.phase, position % costs.len());
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(checked > 10000);
    }

    #[test]
    fn a_count_that_cannot_advance_exactly_declines() {
        let mut v = pass(&[8, 16, 24]);
        let end = v[3];
        let target = end.mark.since + 100;
        assert!(landing(&v, 3, end, target).is_none());
        assert!(landing(&v, 0, end, end.mark.since).is_none());
        for k in 0..3 {
            let mut latest = end;
            match k {
                0 => latest.mark.steps = u64::MAX,
                1 => latest.reads = u64::MAX,
                _ => latest.mark.since = u64::MAX - 1,
            }
            assert!(landing(&v, 0, latest, if k == 2 { u64::MAX } else { target }).is_none());
        }
        v[3].mark.since = v[0].mark.since;
        assert!(landing(&v, 0, end, target).is_none());
    }

    #[test]
    fn a_breakpoint_in_the_pass_rejects_it_before_a_resume() {
        use ngfxe_emu_core::Breakpoints;
        let v = pass(&[8, 16, 24]);
        for hit in [None, Some(0), Some(1), Some(2)] {
            let mut b = Breakpoints::<2>::default();
            assert!(b.add(20));
            if let Some(i) = hit {
                assert!(b.add(i * 4));
            }
            let mut rec = Log::default();
            rec.before();
            rec.phases.push(v[0]);
            rec.sites.push(Site { pc: 0, pa: 256 });
            for (i, phase) in v[1..].iter().enumerate() {
                let pc = i as u32 * 4;
                if b.stops_at(pc) {
                    rec.instruction(v[i].mark, v[i].reads, RunExit::Breakpoint { pc: u64::from(pc) });
                    assert!(rec.failed);
                    assert!(!b.stops_at(pc));
                    break;
                }
                rec.instruction(phase.mark, phase.reads, RunExit::Yield);
            }
            assert_eq!(rec.failed, hit.is_some());
            assert_eq!(rec.period.is_some(), hit.is_none());
        }
    }

    #[test]
    fn a_wrong_prefix_or_an_intervening_access_invalidates_the_pass() {
        let mut v = pass(&[10, 19, 24]);
        let mut next = v[3];
        advance(&mut next, 0, &[10, 19, 24]);
        v.push(next);
        for change in 0..7 {
            let mut rec = Log {
                armed: true,
                ..Log::default()
            };
            rec.phases.push(v[0]);
            let site = Site { pc: 44, pa: 256 };
            rec.sites.push(site);
            for phase in &v[1..=3] {
                rec.instruction(phase.mark, phase.reads, RunExit::Yield);
            }
            assert_eq!(rec.period, Some(3));
            rec.sites.push(site);
            let mut m = next.mark;
            let mut reads = next.reads;
            match change {
                0 => {}
                1 => m.r[1] = 12,
                2 => m.since += 1,
                3 => m.fold += 1,
                4 => reads += 1,
                5 => rec.sites[1].pa += 4,
                _ => rec.reject(),
            }
            rec.instruction(m, reads, RunExit::Yield);
            assert_eq!(rec.failed, change != 0);
            rec.clear();
            assert!(!rec.failed && rec.period.is_none() && rec.phases.is_empty() && rec.sites.is_empty());
        }
    }
}
