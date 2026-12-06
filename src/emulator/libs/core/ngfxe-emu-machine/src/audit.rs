// SPDX-License-Identifier: MPL-2.0

//! Audit mode: each skip is checked against the work it replaces, by the nodes' state visits
//! (`docs/architecture/machine.md#the-fast-variants`).
//!
//! * **The quiet window** (item 18): when the node says nothing is due, its skipped device phase is compared with a
//!   forced one that ticks every model ([`StepNode::device_phase_forced`]). This checks rules 1 and 2 of the
//!   contract: every timed behaviour is in its model's due function, and an idle tick changes nothing.
//! * **The sleep skip** (item 21): the jump is compared with the gated steps it replaces, each with a forced device
//!   phase, so a node whose due function misses a timed behaviour is caught at the step it happened.
//! * **The plain batch** (item 5): the batch is compared with as many general steps (items 6–16, 16b and 18; no
//!   cadence falls inside a batch).
//! * **The DSP-only batch**: as the plain batch, with each general step's device phase forced where the node says
//!   nothing is due. This catches a batch that runs over a due its node hides (a timer's edge skipped with the phase).
//!
//! Item 16b runs in every long way. A skip, and a plain batch that does not interleave, run only while every other
//! agent is gated, so there it runs nothing unless a gate opened inside the stretch (a release the node's due function
//! hid, or a batch step that let another agent run without its item 16b). Either shows as a state the fast way did not
//! reach.
//!
//! Each check saves the nodes' sections, runs both ways from the same state and keeps the fast way, dropping the other
//! way's lines. A restore re-derives a node's caches as after `--snapshot-in`, so audit mode runs more ticks than a
//! plain run, reaching the same state by the contract.
//!
//! **Sampled** ([`Audit::Sampled`], the `default` tier's): a sample of the skips ([`Sampling`]), each checked in
//! place. The skipped tick runs forced where it was skipped, between two saves of the node's ticked sections, which
//! must be equal. An equal check leaves nothing to undo, since the forced tick changed nothing and put the node's time
//! where the skipped one did. A difference stops the run.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::ControlFlow;

use ngfxe_emu_core::{AgentId, DiagEvent, Jump, Plain, StepNode, Time, VisitError, Visitor};
use ngfxe_emu_state::diff::{self, SectionDiff};
use ngfxe_emu_state::{Registry, SectionSource};

use crate::config::{Audit, Sampling};
use crate::machine::{AuditFinding, Machine, Slot};

/// The sampled audit's bookkeeping (not state: a load or a restore leaves it as it is).
#[derive(Clone, Debug, Default)]
pub(crate) struct Sampler {
    /// Quiet stretches, sleep skips and batches seen.
    skips: u64,
    /// Batches seen, plain and DSP-only.
    batches: u64,
    /// The draws' state (xorshift64*).
    rng: u64,
    /// Inside a quiet stretch: its first phase has been seen (and, when picked, checked).
    in_stretch: bool,
    /// The stretch was picked: its last phase is checked too.
    stretch_picked: bool,
    /// The node's ticked sections: a registry of them and their slots, built at the first check.
    probe: Option<(Registry, Vec<Slot>)>,
}

impl Sampler {
    fn draw(&mut self, seed: u64) -> u64 {
        if self.rng == 0 {
            self.rng = seed | 1;
        }
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Whether the next skip is checked (one in `every`).
    fn pick(&mut self, s: &Sampling) -> bool {
        self.skips += 1;
        s.every <= 1 || self.skips.is_multiple_of(u64::from(s.every))
    }
}

/// The node's ticked sections as [`SectionSource`] (the sampled audit's saves).
struct ProbeView<'a, N: StepNode> {
    m: &'a mut Machine<N>,
    slots: &'a [Slot],
}

impl<N: StepNode> SectionSource for ProbeView<'_, N> {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        match self.slots.get(index).copied() {
            Some(s) => self.m.visit_slot(s, v),
            None => v.fail(ngfxe_emu_core::ResultCode::ErrInval, format!("no section {index}")),
        }
    }
}

fn first_difference(a: &[u8], b: &[u8]) -> Option<String> {
    match diff::buffers(a, b) {
        Err(e) => Some(format!("an unreadable state ({})", e.why)),
        Ok(d) => d.first().map(|d| match d {
            SectionDiff::Bytes { name, first, .. } => format!("section '{name}' from byte {first}"),
            SectionDiff::OnlyInA { name } | SectionDiff::OnlyInB { name } => format!("section '{name}'"),
            SectionDiff::Version { name, .. } => format!("section '{name}' (its version)"),
        }),
    }
}

impl<N: StepNode> Machine<N> {
    fn finding(&self, at: u64, what: &'static str, e: &VisitError) -> AuditFinding {
        AuditFinding {
            at,
            what,
            section: format!("nothing it can compare: {}", e.why),
        }
    }

    fn drop_diags(&mut self) {
        self.nodes[0].take_diags(&mut self.scratch.diags);
        self.scratch.diags.clear();
    }

    /// Takes the node's pending diagnostics aside (the kept way's), to be handed on after the check.
    fn keep_diags(&mut self) -> Vec<DiagEvent> {
        let mut kept = Vec::new();
        self.nodes[0].take_diags(&mut kept);
        kept
    }

    fn restore_diags(&mut self, kept: Vec<DiagEvent>) {
        // hand them back to the node's queue order: the machine drains the scratch after this call
        self.scratch.pending_diags.extend(kept);
    }

    /// The sampling, when the audit is sampled.
    pub(crate) fn sampling(&self) -> Option<Sampling> {
        match self.audit {
            Audit::Sampled(s) => Some(s),
            _ => None,
        }
    }

    /// Saves the node's ticked sections, without the sampling's exclusions.
    fn probe_save(&mut self, exclude: &[&str]) -> Result<Vec<u8>, VisitError> {
        if self.sampler.probe.is_none() {
            let mut reg = Registry::new();
            let mut slots = Vec::new();
            let decls = self.nodes[0].sections().to_vec();
            for (i, d) in decls.iter().enumerate() {
                if exclude.contains(&d.name.as_str()) {
                    continue;
                }
                reg.register(&d.name, d.version)?;
                slots.push(Slot::Node { node: 0, index: i });
            }
            self.sampler.probe = Some((reg, slots));
        }
        let (reg, slots) = self.sampler.probe.take().unwrap_or_default();
        let r = reg.save(&mut ProbeView { m: self, slots: &slots });
        self.sampler.probe = Some((reg, slots));
        r
    }

    /// Checks one skipped tick in place: the saves around a device phase forced at `b` must be equal, and the tick
    /// must print nothing.
    pub(crate) fn check_tick(&mut self, b: Time, what: &'static str) -> Result<(), AuditFinding> {
        let exclude = self.sampling().map_or(&[][..], |s| s.exclude);
        let at = self.nodes[0].clock().steps;
        let pre = self.probe_save(exclude).map_err(|e| self.finding(at, what, &e))?;
        let kept = self.keep_diags();
        self.nodes[0].device_phase_forced(b);
        let mut printed: Vec<DiagEvent> = Vec::new();
        self.nodes[0].take_diags(&mut printed);
        let post = self.probe_save(exclude).map_err(|e| self.finding(at, what, &e))?;
        self.restore_diags(kept);
        self.stats.audited += 1;
        if let Some(section) = first_difference(&pre, &post) {
            return Err(AuditFinding { at, what, section });
        }
        if let Some(d) = printed.first() {
            return Err(AuditFinding {
                at,
                what,
                section: format!("the lines: the skipped tick prints `{d}`"),
            });
        }
        Ok(())
    }

    /// Item 18 under the sampled audit. In a picked quiet stretch, its first and last skipped phase (the one before
    /// the node is due) are checked in place.
    pub(crate) fn sampled_device_phase(&mut self, s: Sampling, b: Time) -> Result<(), AuditFinding> {
        let quiet = self.nodes[0].next_due() > b;
        self.nodes[0].device_phase(b);
        if !quiet {
            self.sampler.in_stretch = false;
            return Ok(());
        }
        let tps = self.tps();
        let first = !self.sampler.in_stretch;
        if first {
            self.sampler.in_stretch = true;
            self.sampler.stretch_picked = self.sampler.pick(&s);
        }
        let last = self.nodes[0].next_due() <= Time(b.0.saturating_add(tps));
        if self.sampler.stretch_picked && (first || last) {
            self.check_tick(b, "quiet window")?;
        }
        Ok(())
    }

    /// Item 21 under the sampled audit. A picked jump of `k` is taken in pieces, the skipped tick checked in place at
    /// the first step, the last and [`Sampling::extra`] drawn between. A jump of `a` then `b` equals a jump of `a + b`:
    /// steps and time move together, and the observers re-derive the same.
    pub(crate) fn sampled_sleep(&mut self, s: Sampling, k: u64) -> Result<(), AuditFinding> {
        if !self.sampler.pick(&s) {
            self.nodes[0].jump(k, Jump::Sleep);
            return Ok(());
        }
        let mut at: Vec<u64> = alloc::vec![1, k];
        if k > 2 {
            for _ in 0..s.extra {
                at.push(2 + self.sampler.draw(s.seed) % (k - 2));
            }
        }
        at.sort_unstable();
        at.dedup();
        let mut done = 0;
        for o in at {
            self.nodes[0].jump(o - done, Jump::Sleep);
            done = o;
            let now = self.nodes[0].clock().now;
            self.check_tick(now, "sleep skip")?;
        }
        Ok(())
    }

    /// After a batch of agent `a` under the sampled audit: when picked, its last step's quiet device phase is checked
    /// in place.
    pub(crate) fn sampled_after_batch(&mut self, s: Sampling, a: AgentId) -> Result<(), AuditFinding> {
        self.sampler.in_stretch = false;
        let now = self.nodes[0].clock().now;
        if self.nodes[0].next_due() > now && self.sampler.pick(&s) {
            let what = if a == AgentId(0) {
                "plain batch's quiet window"
            } else {
                "DSP-only batch's quiet window"
            };
            self.check_tick(now, what)?;
        }
        Ok(())
    }

    /// Whether this batch is the one in [`Sampling::batch_every`] run against the general steps.
    pub(crate) fn sampled_batch_whole(&mut self, s: Sampling) -> bool {
        self.sampler.batches += 1;
        s.batch_every != 0 && self.sampler.batches.is_multiple_of(u64::from(s.batch_every))
    }

    /// Runs the fast way, then the long way from the same state, and keeps the fast way's state and lines. `Break`
    /// from the fast way skips the compare. Unequal states give a finding at the starting step, naming the first
    /// section that differs.
    fn compare_ways<R>(
        &mut self,
        what: &'static str,
        fast: impl FnOnce(&mut Self) -> ControlFlow<R, R>,
        long: impl FnOnce(&mut Self, &R),
    ) -> Result<R, AuditFinding> {
        let at = self.nodes[0].clock().steps;
        let s0 = self.audit_save().map_err(|e| self.finding(at, what, &e))?;
        let r = match fast(self) {
            ControlFlow::Break(r) => return Ok(r),
            ControlFlow::Continue(r) => r,
        };
        let kept = self.keep_diags();
        let fast_state = self.audit_save().map_err(|e| self.finding(at, what, &e))?;
        self.audit_restore(&s0).map_err(|e| self.finding(at, what, &e))?;
        long(self, &r);
        self.drop_diags();
        let long_state = self.audit_save().map_err(|e| self.finding(at, what, &e))?;
        self.audit_restore(&fast_state)
            .map_err(|e| self.finding(at, what, &e))?;
        self.restore_diags(kept);
        self.stats.audited += 1;
        match first_difference(&fast_state, &long_state) {
            None => Ok(r),
            Some(section) => Err(AuditFinding { at, what, section }),
        }
    }

    /// Item 18 under audit: the skipped device phase at `b` against a forced one.
    pub(crate) fn audited_device_phase(&mut self, b: Time) -> Result<(), AuditFinding> {
        self.compare_ways(
            "quiet window",
            |m| {
                m.nodes[0].device_phase(b);
                ControlFlow::Continue(())
            },
            |m, ()| m.nodes[0].device_phase_forced(b),
        )
    }

    /// Item 21 under audit: the jump of `k` against `k` gated steps, each with item 16b and a forced device phase.
    pub(crate) fn audited_sleep(&mut self, k: u64) -> Result<(), AuditFinding> {
        let tps = self.tps();
        self.compare_ways(
            "sleep skip",
            |m| {
                m.nodes[0].jump(k, Jump::Sleep);
                ControlFlow::Continue(())
            },
            |m, ()| {
                for _ in 0..k {
                    let b = Time(m.nodes[0].clock().now.0.saturating_add(tps));
                    let _ = m.nodes[0].run_agent(AgentId(0), b);
                    let _ = m.run_others(b);
                    m.nodes[0].device_phase_forced(b);
                }
            },
        )
    }

    /// Item 5 under audit: a batch against as many general steps (items 6–16, 16b and 18). For a DSP-only batch (`a`
    /// not agent 0), their device phase is forced where the node says nothing is due.
    pub(crate) fn audited_plain(&mut self, until_step: u64, events: &[u16], a: AgentId) -> Result<Plain, AuditFinding> {
        let what = if a == AgentId(0) {
            "plain batch"
        } else {
            "DSP-only batch"
        };
        let tps = self.tps();
        self.compare_ways(
            what,
            |m| {
                let p = m.nodes[0].run_plain(a, until_step, events);
                // a batch that ran no step: nothing to compare
                if p.steps == 0 {
                    ControlFlow::Break(p)
                } else {
                    ControlFlow::Continue(p)
                }
            },
            |m, p| {
                for _ in 0..p.steps {
                    let b = Time(m.nodes[0].clock().now.0.saturating_add(tps));
                    let _ = m.nodes[0].run_agent(AgentId(0), b);
                    let _ = m.run_others(b);
                    if a != AgentId(0) && m.nodes[0].next_due() > b {
                        m.nodes[0].device_phase_forced(b);
                    } else {
                        m.nodes[0].device_phase(b);
                    }
                }
            },
        )
    }
}
