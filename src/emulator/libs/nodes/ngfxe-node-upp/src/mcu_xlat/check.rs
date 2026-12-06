// SPDX-License-Identifier: MPL-2.0

//! The lockstep's comparison ([`McuXlatMode::Check`]): at each hop's step the interpreter's core against the hop's
//! record, at the run's end the core, its counts and memory against what the run left.

use super::source::{NodeSrc, get};
use super::*;

impl UppNode {
    /// The lockstep's comparison at a step's top (and a batch's end). At each hop's step of a pending check, the
    /// interpreter's core against the hop's record and the dispatcher's entry rules there; once the interpreter has run
    /// the check's steps, the core, its counts and memory against what the translated run left. Past them the check is
    /// stale (the batch ended in between), though what differed at its hops still counts.
    pub(crate) fn xlat_verify(&mut self) {
        let Some(mut x) = self.mcu_xlat.take() else { return };
        if let Some(c) = x.pending.as_deref_mut() {
            let s = self.fab.cx.steps;
            while let Some(h) = c.hops.get(c.next) {
                let at = c.start + h.steps;
                if at > s {
                    break;
                }
                if at == s {
                    let h = h.clone();
                    let d = self.xlat_hop_differs(&h);
                    if !d.is_empty() {
                        c.diff
                            .push_str(&alloc::format!(" [hop at step {at}, {:#x}:{d}]", h.key));
                    }
                    x.hops_checked += 1;
                }
                c.next += 1;
            }
            let done = if s > c.target {
                x.checks.2 += 1;
                self.fab.xlat_ilog = None;
                Some(core::mem::take(&mut c.diff))
            } else if s == c.target {
                x.checks.0 += 1;
                let mut d = core::mem::take(&mut c.diff);
                d.push_str(&self.xlat_differs(c));
                Some(d)
            } else {
                None
            };
            if let Some(mut d) = done {
                // never, the waiting loop being blind while a check is pending: a comparison with the MCU virtual
                // is void
                if self.mcu_wait.is_virtual() {
                    d.push_str(" the interpreter virtual");
                }
                self.mcu_wait.set_blind(false);
                if !d.is_empty() {
                    x.checks.1 += 1;
                    if x.first.len() < 24 {
                        x.first.push(alloc::format!(
                            "{} at {:#x}, {} step(s), at step {}{}: expected/interpreted{}",
                            if c.thumb { "Thumb" } else { "ARM" },
                            c.pc,
                            c.steps,
                            c.target,
                            if s > c.target { " (stale)" } else { "" },
                            d
                        ));
                    }
                }
                x.pending = None;
            }
        }
        self.mcu_xlat = Some(x);
    }

    /// What the interpreter left at a hop's step that the hop's record did not expect: the pc and state, the
    /// registers, the flags, the shifter's leftovers; and whether the dispatcher's entry would have taken the block
    /// there (agent 1 gated, the machine's and the core's reasons, the fetch window).
    fn xlat_hop_differs(&mut self, h: &Hop) -> String {
        let mut d = String::new();
        let at = (self.cpu.exec_pc(), self.cpu.is_thumb());
        if at != (h.key & !1, h.key & 1 != 0) {
            d.push_str(&alloc::format!(" pc {:#x}/{:#x},{}", h.key, at.0, at.1));
            return d;
        }
        let k = self.cpu.core();
        for i in 0..15 {
            if k.gprs[i] != h.r[i] {
                d.push_str(&alloc::format!(" r{i} {:#x}/{:#x}", h.r[i], k.gprs[i]));
            }
        }
        let flags = (h.nz & 0x8000_0000) | u32::from(h.nz == 0) << 30 | (h.cv & 1) << 29 | (h.cv >> 1 & 1) << 28;
        if k.cpsr & 0xF000_0000 != flags {
            d.push_str(&alloc::format!(" flags {flags:#x}/{:#x}", k.cpsr & 0xF000_0000));
        }
        if k.shifter_operand != h.so || k.shifter_carry_out != h.sco as i32 {
            d.push_str(&alloc::format!(
                " shifter {:#x},{}/{:#x},{}",
                h.so,
                h.sco as i32,
                k.shifter_operand,
                k.shifter_carry_out
            ));
        }
        if self.lle.is_some() && self.agents[1].domain.gate.is_open() {
            d.push_str(" refused: agent 1 runs");
        } else if let Some(why) = self.xlat_refused_by(|f| f.lines_now()) {
            d.push_str(&alloc::format!(" refused: {}", NO[why]));
        } else {
            let src = NodeSrc {
                f: &self.fab,
                stops: &[],
            };
            if !self.xlat_window_ok(at.0, &src) {
                d.push_str(&alloc::format!(" refused: {}", NO[11]));
            }
        }
        d
    }

    /// What the interpreter left that check `c` did not expect.
    fn xlat_differs(&mut self, c: &Check) -> String {
        let mut d = String::new();
        let k = self.cpu.core();
        for i in 0..15 {
            if k.gprs[i] != c.gprs[i] {
                d.push_str(&alloc::format!(" r{i} {:#x}/{:#x}", c.gprs[i], k.gprs[i]));
            }
        }
        if k.cpsr != c.cpsr {
            d.push_str(&alloc::format!(" cpsr {:#x}/{:#x}", c.cpsr, k.cpsr));
        }
        if k.shifter_operand != c.so || k.shifter_carry_out != c.sco {
            d.push_str(&alloc::format!(
                " shifter {:#x},{}/{:#x},{}",
                c.so,
                c.sco,
                k.shifter_operand,
                k.shifter_carry_out
            ));
        }
        if k.cycles != c.cycles || k.next_event != c.cycles.wrapping_add(1) {
            d.push_str(&alloc::format!(
                " cycles {}/{} (next {})",
                c.cycles,
                k.cycles,
                k.next_event
            ));
        }
        let at = (self.cpu.exec_pc(), self.cpu.is_thumb());
        if at != c.land {
            d.push_str(&alloc::format!(" pc {:#x},{}/{:#x},{}", c.land.0, c.land.1, at.0, at.1));
        }
        let t = &self.cpu.binding().trip;
        if (t.n_arm, t.n_thumb) != c.trip {
            d.push_str(&alloc::format!(" trip {:?}/{:?}", c.trip, (t.n_arm, t.n_thumb)));
        }
        let v = self.fab.view.counters();
        // the run's accesses, and BRAIN's units the interpreter took in its steps
        let du = brain_units(&self.fab).wrapping_sub(c.units);
        let view = (c.view.0.wrapping_add(du), c.view.1.wrapping_add(du));
        if (v.n_reads, v.n_writes) != view {
            d.push_str(&alloc::format!(" view {:?}/{:?}", view, (v.n_reads, v.n_writes)));
        }
        if self.fab.obs.poll.enabled && self.fab.obs.poll.n_blocks_seen != c.seen {
            d.push_str(&alloc::format!(" seen {}/{}", c.seen, self.fab.obs.poll.n_blocks_seen));
        }
        for &(a, w, val) in &c.mem {
            let now = get(&self.fab, a, w);
            if now != Some(val) {
                d.push_str(&alloc::format!(" mem[{a:#x}/{w}] {val:#x}/{now:x?}"));
            }
        }
        if let Some(log) = self.fab.xlat_ilog.take() {
            for &(a, w) in &log {
                if !c.mem.iter().any(|m| m.0 == a && m.1 == w) {
                    d.push_str(&alloc::format!(" missed write [{a:#x}/{w}]"));
                }
            }
        }
        d
    }
}
