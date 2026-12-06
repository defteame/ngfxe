// SPDX-License-Identifier: MPL-2.0

//! The boot guard (`--fold-at`): an FNV-1a-64 fold of {exec pc, `r0`–`r15`, CPSR} **before** the instruction of chosen
//! steps (item 11), each word big-endian ([`ngfxe_digest::fold::boot_guard`]). It prints `FOLD` lines, which
//! `boot-guard.json` pins.
//!
//! # Where the node calls it
//!
//! | Item | Call |
//! |---|---|
//! | 11 | [`BootGuard::step`] (step count, exec pc, `r0`–`r15` as the core holds them, CPSR), clock running or not |
//! | 19, 21 | [`BootGuard::next`] (`StepNode::next_general_step`): the plain horizon and sleep skip stop before it |
//! | 4 | nothing: the off branch never folds (a point there prints `NOT REACHED`) |
//! | `runner` section | [`BootGuard::visit_taken`] at the end of the node's part (`StepNode::visit_runner_part`) |
//! | end of run | [`BootGuard::report`], on stdout, even under `--quiet` |

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_core::{ResultCode, Visitor};

use ngfxe_digest::fold;

/// The cap on fold points.
pub const MAX_POINTS: usize = 16;

/// One requested fold point.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct FoldPoint {
    /// The step count, before whose instruction the fold is taken.
    pub step: u64,
    /// The fold, once taken.
    pub fold: u64,
    /// Whether the machine reached it.
    pub taken: bool,
}

impl fmt::Display for FoldPoint {
    /// The report line: `FOLD step=N h=0x…` or `FOLD step=N NOT REACHED`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.taken {
            write!(f, "FOLD step={} h=0x{:016X}", self.step, self.fold)
        } else {
            write!(f, "FOLD step={} NOT REACHED", self.step)
        }
    }
}

/// The boot guard: at most [`MAX_POINTS`] points, in the order given.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct BootGuard {
    pt: Vec<FoldPoint>,
}

impl BootGuard {
    /// No points.
    #[must_use]
    pub const fn new() -> BootGuard {
        BootGuard { pt: Vec::new() }
    }

    /// Adds a point.
    ///
    /// # Errors
    ///
    /// [`ResultCode::ErrInval`] for a step already there, [`ResultCode::ErrNomem`] when the guard is full.
    pub fn at(&mut self, step: u64) -> Result<(), ResultCode> {
        if self.pt.iter().any(|p| p.step == step) {
            return Err(ResultCode::ErrInval);
        }
        if self.pt.len() >= MAX_POINTS {
            return Err(ResultCode::ErrNomem);
        }
        self.pt.push(FoldPoint {
            step,
            fold: 0,
            taken: false,
        });
        Ok(())
    }

    /// The points, in the order given.
    #[must_use]
    pub fn points(&self) -> &[FoldPoint] {
        &self.pt
    }

    /// Whether any point was asked for: the node takes the fold at item 11 only then.
    #[must_use]
    pub fn armed(&self) -> bool {
        !self.pt.is_empty()
    }

    /// Item 11: takes the fold if `step` is a point not yet taken. A later visit of the same step does not overwrite
    /// it.
    pub fn step(&mut self, step: u64, pc: u32, gprs: &[u32; 16], cpsr: u32) {
        for p in &mut self.pt {
            if p.step == step && !p.taken {
                p.fold = fold::boot_guard(pc, gprs, cpsr);
                p.taken = true;
            }
        }
    }

    /// The first point at or after `from` not yet taken, or `None`; [`BootGuard::step`] does nothing before it.
    #[must_use]
    pub fn next(&self, from: u64) -> Option<u64> {
        self.pt
            .iter()
            .filter(|p| !p.taken && p.step >= from)
            .map(|p| p.step)
            .min()
    }

    /// The end-of-run report: one line per point, in the order given, `NOT REACHED` included. Printed on stdout even
    /// under `--quiet`.
    pub fn report(&self) -> impl Iterator<Item = String> + '_ {
        self.pt.iter().map(|p| format!("{p}"))
    }

    /// The boot guard's part of the `runner` section: the count of folds taken, then each taken point's step and fold,
    /// in point order. On load, a configured point with the pair's step takes its fold, so a restored run reports the
    /// fold its history took there; a pair for an unconfigured step is read and dropped.
    pub fn visit_taken(&mut self, v: &mut dyn Visitor) {
        let mut n = self.pt.iter().filter(|p| p.taken).count() as u32;
        v.field("n");
        v.u32(&mut n);
        if !v.ok() {
            return;
        }
        if n as usize > MAX_POINTS {
            v.fail(ResultCode::ErrFormat, format!("{n} folds"));
            return;
        }
        if !v.loading() {
            for p in self.pt.iter_mut().filter(|p| p.taken) {
                v.field("r->guard->pt[k].step");
                v.u64(&mut p.step);
                v.field("r->guard->pt[k].fold");
                v.u64(&mut p.fold);
            }
            return;
        }
        for _ in 0..n {
            if !v.ok() {
                break;
            }
            let (mut step, mut f) = (0u64, 0u64);
            v.field("step");
            v.u64(&mut step);
            v.field("fold");
            v.u64(&mut f);
            if !v.ok() {
                break;
            }
            for p in self.pt.iter_mut().filter(|p| p.step == step) {
                p.fold = f;
                p.taken = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64_byte};

    #[test]
    fn fold_is_sensitive_to_every_input() {
        let mut g = [0u32; 16];
        for (i, r) in g.iter_mut().enumerate() {
            *r = 0x1111_1111u32.wrapping_mul(i as u32 + 1);
        }
        let (pc, cpsr) = (0x0109_0000u32, 0x0000_00D3u32);
        let base = fold::boot_guard(pc, &g, cpsr);
        assert_eq!(fold::boot_guard(pc, &g, cpsr), base, "pure");
        assert_ne!(fold::boot_guard(pc + 2, &g, cpsr), base);
        assert_ne!(fold::boot_guard(pc, &g, cpsr ^ 0x20), base);
        for i in 0..16 {
            let save = g[i];
            g[i] ^= 1;
            assert_ne!(fold::boot_guard(pc, &g, cpsr), base, "the fold ignores r{i}");
            g[i] = save;
        }
        g.swap(3, 7);
        assert_ne!(fold::boot_guard(pc, &g, cpsr), base, "order matters");
    }

    #[test]
    fn fold_is_big_endian_by_construction() {
        let mut g = [0u32; 16];
        for (i, r) in g.iter_mut().enumerate() {
            *r = 0xDEAD_BEEF ^ (i as u32).wrapping_mul(0x0101_0101);
        }
        let (pc, cpsr) = (0x0134_CF78u32, 0x6000_00D3u32);
        let mut seq = [0u32; 18];
        seq[0] = pc;
        seq[1..17].copy_from_slice(&g);
        seq[17] = cpsr;
        let mut h = FNV1A64_OFFSET;
        for w in seq {
            for s in [24, 16, 8, 0] {
                h = fnv1a64_byte(h, (w >> s) as u8);
            }
        }
        assert_eq!(fold::boot_guard(pc, &g, cpsr), h);
    }

    /// A guard with `steps` as its points, in that order.
    fn guard(steps: &[u64]) -> BootGuard {
        let mut g = BootGuard::new();
        for &s in steps {
            g.at(s).unwrap();
        }
        g
    }

    #[test]
    fn fold_points() {
        let mut g = guard(&[1, 100, 1000, 16]);
        assert_eq!(g.points().len(), 4);
        let steps: Vec<u64> = g.points().iter().map(|p| p.step).collect();
        assert_eq!(steps, [1, 100, 1000, 16], "in the order given");
        assert_eq!(g.at(100), Err(ResultCode::ErrInval), "duplicates are refused");

        let mut regs = [0u32; 16];
        g.step(100, 0x1000, &regs, 0x13);
        assert!(g.points()[1].taken);
        assert!(!g.points()[0].taken, "step 1 never happened");
        let first = g.points()[1].fold;
        regs[0] = 0xFFFF_FFFF;
        g.step(100, 0x2000, &regs, 0x13);
        assert_eq!(
            g.points()[1].fold,
            first,
            "the first arrival is the one the count names"
        );
    }

    #[test]
    fn next_and_the_report() {
        let mut g = guard(&[500, 20, 300]);
        assert_eq!(g.next(0), Some(20));
        assert_eq!(g.next(21), Some(300));
        g.step(300, 0, &[0; 16], 0);
        assert_eq!(g.next(21), Some(500), "a taken point is behind");
        assert_eq!(g.next(501), None);
        let lines: Vec<String> = g.report().collect();
        assert_eq!(lines[0], "FOLD step=500 NOT REACHED");
        assert_eq!(lines[1], "FOLD step=20 NOT REACHED");
        assert_eq!(
            lines[2],
            format!("FOLD step=300 h=0x{:016X}", fold::boot_guard(0, &[0; 16], 0))
        );
        assert_eq!(BootGuard::new().report().count(), 0, "no points, no lines");
        assert!(!BootGuard::new().armed(), "no points, not armed");
        let mut full = BootGuard::new();
        for s in 0..16 {
            full.at(s).unwrap();
        }
        assert_eq!(full.at(99), Err(ResultCode::ErrNomem));
    }
}
