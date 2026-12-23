// SPDX-License-Identifier: MPL-2.0

//! The lockstep ([`McuXlatMode::Check`]): a translated run undone, its instructions run by the interpreter, and the core
//! at every block entry and at the end, the counts and the memory written compared.

use ngfxe_cpu_arm::arch::stretch::Landing;
use ngfxe_xlat_arm::dispatch::{Ran, key};
use ngfxe_xlat_arm::ti925t::guest::{JENTRY, JHOP};

use super::*;
use crate::node::stretch::End;

/// A block's entry from the journal: the run's eighths before it, its key, the registers and flags there.
struct Hop {
    units: u64,
    key: u32,
    r: [u32; 15],
    nz: u32,
    /// C bit 0, V bit 1; N and Z both set bit 2.
    cv: u32,
    /// The CPSR's bits 27-0 but T.
    psr: u32,
}

/// The flags of a hop's two words as the CPSR's bits 31–28.
const fn flags(nz: u32, cv: u32) -> u32 {
    (nz & 0x8000_0000) | ((nz == 0 || cv >> 2 != 0) as u32) << 30 | (cv & 1) << 29 | (cv >> 1 & 1) << 28
}

/// A write the journal holds: where it went in the arena, its width, the value there before it.
struct Write {
    at: usize,
    w: usize,
    old: u32,
}

/// The arena's `w` bytes at `at`.
fn get(arena: &[u8], at: usize, w: usize) -> Option<u32> {
    let b = arena.get(at..at + w)?;
    Some(b.iter().rev().fold(0u32, |v, &x| (v << 8) | u32::from(x)))
}

/// What a run leaves: the core's registers and counts, the CPSR's masks and the cache operations, the reads and the
/// writes.
pub(super) struct Left {
    pub(super) land: Landing,
    pub(super) status: (u32, u32),
    pub(super) touched: (u64, u64),
}

impl Wd2Node {
    /// The journal's `j` entries: the writes, in order, and the block entries. A write's place is its TLB entry's, which
    /// is as the run found it: no entry changes in a run, and the one it left at is filled after its check.
    fn xlat_journal(&self, x: &McuXlat, i: usize, j: u32) -> (Vec<Write>, Vec<Hop>) {
        let a = self.fab.mem.stores.arena(x.owner);
        let word = |o: usize| {
            a.get(o..o + 4)
                .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let (mut writes, mut hops) = (Vec::new(), Vec::new());
        let mut k = 0u32;
        while k < j {
            let e = JPHYS + (JENTRY * k) as usize;
            let w = word(e + 8);
            if w == 0 {
                let at = |i: usize| word(e + 4 * i);
                hops.push(Hop {
                    units: u64::from(at(21)) | u64::from(at(22)) << 32,
                    key: at(0),
                    r: core::array::from_fn(|i| at(4 + i)),
                    nz: at(19),
                    cv: at(20),
                    psr: at(23),
                });
                k += JHOP;
            } else {
                let va = word(e);
                let at = x.sides[i].dispatcher.regs.tlb[tlb_index(va)]
                    .addend
                    .wrapping_add(u64::from(va));
                writes.push(Write {
                    at: at as usize,
                    w: w as usize,
                    old: word(e + 4),
                });
                k += 1;
            }
        }
        (writes, hops)
    }

    /// The run `ran` of side `side` from here, which leaves `left` within `budget` (eighths): undone, its instructions
    /// interpreted, what differs counted (their eighths at every block's entry and at the end among it). The
    /// interpreter's result stands.
    pub(super) fn xlat_check(&mut self, x: &mut McuXlat, side: usize, ran: &Ran, left: &Left, budget: u64) {
        let Left { land, status, touched } = left;
        let j = core::mem::take(&mut x.sides[side].dispatcher.regs.jidx);
        let (writes, hops) = self.xlat_journal(x, side, j);
        let mut mem: Vec<(usize, usize, Option<u32>)> = Vec::new();
        {
            let arena = self.fab.mem.stores.arena_mut(x.owner);
            for w in &writes {
                if !mem.iter().any(|m| m.0 == w.at && m.1 == w.w) {
                    mem.push((w.at, w.w, get(arena, w.at, w.w)));
                }
            }
            for w in writes.iter().rev() {
                if let Some(d) = arena.get_mut(w.at..w.at + w.w) {
                    d.copy_from_slice(&w.old.to_le_bytes()[..w.w]);
                }
            }
        }
        if land.n == 0 {
            return;
        }
        let mut d = String::new();
        let from = (self.cpu.pc(), self.cpu.is_thumb());
        let start = self.cpu.count();
        let steps = self.cpu.counts().steps;
        let census = *self.cpu.census();
        let cpsr = self.cpu.cpsr();
        let caches = self.cpu.events().cp_writes;
        let seen = *self.fab.view.counters();
        for h in &hops {
            // a record counts from its first block's start
            let at = h.units.wrapping_sub(ran.owed);
            if at > land.units {
                d.push_str(&alloc::format!(" an entry at +{at} eighths past the run's end"));
                break;
            }
            self.xlat_to(start + at, &mut d);
            x.hops_checked += 1;
            let here = key(self.cpu.pc(), self.cpu.is_thumb());
            let regs = self.cpu.regs();
            let t = ngfxe_cpu_arm::psr::T;
            if here != h.key || regs.r[..15] != h.r || regs.cpsr & !t != flags(h.nz, h.cv) | h.psr {
                d.push_str(&alloc::format!(
                    " [entry +{at} {:#x}/{here:#x}, r {:x?}/{:x?}, flags {:#x}/{:#x}]",
                    h.key,
                    h.r,
                    &regs.r[..15],
                    flags(h.nz, h.cv) | h.psr,
                    regs.cpsr
                ));
                break;
            }
            if let Some(why) = self.xlat_refused() {
                d.push_str(&alloc::format!(" an entry at +{at} refused: {}", NO[why]));
            }
        }
        self.xlat_to(start + land.units, &mut d);
        let regs = self.cpu.regs();
        for i in 0..15 {
            if regs.r[i] != land.r[i] {
                d.push_str(&alloc::format!(" r{i} {:#x}/{:#x}", land.r[i], regs.r[i]));
            }
        }
        if key(self.cpu.pc(), self.cpu.is_thumb()) != key(land.pc, land.thumb) {
            d.push_str(&alloc::format!(" pc {:#x}/{:#x}", land.pc, self.cpu.pc()));
        }
        let t = ngfxe_cpu_arm::psr::T;
        let masks = ngfxe_cpu_arm::psr::I | ngfxe_cpu_arm::psr::F;
        let want =
            (cpsr & !(0xF000_0000 | t | masks)) | (status.0 & masks) | land.nzcv | if land.thumb { t } else { 0 };
        if self.cpu.cpsr() != want {
            d.push_str(&alloc::format!(" cpsr {want:#x}/{:#x}", self.cpu.cpsr()));
        }
        if self.cpu.counts().steps.wrapping_sub(steps) != land.n {
            d.push_str(" the core's instructions");
        }
        let ops = self.cpu.events().cp_writes.wrapping_sub(caches);
        if ops != u64::from(status.1) {
            d.push_str(&alloc::format!(" cache operations {}/{ops}", status.1));
        }
        // the eighths: each instruction started below the budget, the count's and the fold's sums the run's
        let took = self.cpu.count().wrapping_sub(start);
        let fold = self.cpu.census().fold.wrapping_sub(census.fold);
        if (took, fold) != (land.units, land.fold) {
            d.push_str(&alloc::format!(
                " eighths {}/{took}, the fold {}/{fold}",
                land.units,
                land.fold
            ));
        }
        if land.n != 0 && land.units.wrapping_sub(u64::from(self.cpu.took())) >= budget {
            d.push_str(&alloc::format!(" the budget {budget}/{}", land.units));
        }
        let v = self.fab.view.counters();
        let made = (v.n_reads - seen.n_reads, v.n_writes - seen.n_writes);
        if made != *touched {
            d.push_str(&alloc::format!(" accesses {touched:?}/{made:?}"));
        }
        let arena = self.fab.mem.stores.arena(x.owner);
        for &(at, w, val) in &mem {
            let now = get(arena, at, w);
            if now != val {
                d.push_str(&alloc::format!(" arena[{at:#x}/{w}] {val:x?}/{now:x?}"));
            }
        }
        x.checks.0 += 1;
        if !d.is_empty() {
            x.checks.1 += 1;
            if x.first.len() < 24 {
                x.first.push(alloc::format!(
                    "{} at {:#x}, {} instruction(s) in step {}: translated/interpreted{d}",
                    if from.1 { "Thumb" } else { "ARM" },
                    from.0,
                    land.n,
                    self.fab.cx.steps
                ));
            }
        }
    }

    /// The interpreter to count `to` (eighths), its ending early noted.
    fn xlat_to(&mut self, to: u64, d: &mut String) {
        if self.cpu.count() < to {
            let how = self.run_long(to, false);
            if how != End::Steps {
                d.push_str(&alloc::format!(
                    " the interpreter stopped ({how:?}) {} short",
                    to - self.cpu.count()
                ));
            }
        }
    }
}
