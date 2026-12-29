// SPDX-License-Identifier: MPL-2.0

//! The lockstep ([`MpuXlatMode::Check`]): a translated run undone, its instructions run by the interpreter, and the core,
//! its caches, the counts and the memory written compared at the end.

use ngfxe_cpu_arm::arch::stretch::{Landing, Stretch};
use ngfxe_cpu_arm::{Ti925tCaches, psr};
use ngfxe_xlat_arm::dispatch::key;
use ngfxe_xlat_arm::ti925t::guest::{JENTRY, JHOP};

use super::*;
use crate::node::Mpu;
use crate::sdram::Rows;

/// What a run's waits move: the core's caches, the count at which the memory is done, the SDRAM's open rows.
#[derive(PartialEq, Eq)]
pub(super) struct Before {
    memory: (Ti925tCaches, u64),
    rows: Rows,
}

impl Before {
    pub(super) fn of(cpu: &Mpu, f: &Fab) -> Before {
        Before {
            memory: cpu.memory(),
            rows: f.rows.clone(),
        }
    }
}

/// A write the journal holds: where it went in the arena, its width, the value there before it.
struct Write {
    at: usize,
    w: usize,
    old: u32,
}

impl Omap1Node {
    /// The journal's `j` entries: the writes, in order, and the keys of the blocks entered. A write's place is its TLB
    /// entry's, which is as the run found it: no entry changes in a run, and the one it left at is filled after its
    /// check.
    fn xlat_journal(&self, x: &MpuXlat, i: usize, j: u32) -> (Vec<Write>, Vec<u32>) {
        let a = self.fab.stores.arena(x.owner);
        let word = |o: usize| {
            a.get(o..o + 4)
                .and_then(|b| b.try_into().ok())
                .map_or(0, u32::from_le_bytes)
        };
        let (mut writes, mut keys) = (Vec::new(), Vec::new());
        let mut k = 0u32;
        while k < j {
            let e = JPHYS + (JENTRY * k) as usize;
            let w = word(e + 8) as usize;
            if w == 0 {
                keys.push(word(e));
                k += JHOP;
            } else {
                let va = word(e);
                let t = &x.sides[i].dispatcher.regs.tlb[tlb_index(va)];
                writes.push(Write {
                    at: t.addend.wrapping_add(u64::from(va)) as usize,
                    w,
                    old: word(e + 4),
                });
                k += 1;
            }
        }
        (writes, keys)
    }

    /// The run of side `i` from here that would land as `land`, with the interrupt masks `masks`, the cache operations
    /// `orders` and the reads and writes `touched`: undone, `before` put back, its instructions interpreted, what differs
    /// counted. The interpreter's result stands.
    pub(super) fn xlat_check(
        &mut self,
        x: &mut MpuXlat,
        i: usize,
        before: Before,
        land: &Landing,
        (masks, orders): (u32, u32),
        touched: (u64, u64),
    ) {
        let j = core::mem::take(&mut x.sides[i].dispatcher.regs.jidx);
        let (writes, keys) = self.xlat_journal(x, i, j);
        let mut d = String::new();
        let after = Before::of(&self.cpu, &self.fab);
        if land.n == 0 {
            if after != before || !writes.is_empty() {
                x.differs("a run of no instruction moved the memory".into());
            }
            return;
        }
        let mut mem: Vec<(usize, usize, Vec<u8>)> = Vec::new();
        {
            let arena = self.fab.stores.arena_mut(x.owner);
            for w in &writes {
                if !mem.iter().any(|m| m.0 == w.at && m.1 == w.w) {
                    mem.push((
                        w.at,
                        w.w,
                        arena.get(w.at..w.at + w.w).map_or(Vec::new(), <[u8]>::to_vec),
                    ));
                }
            }
            for w in writes.iter().rev() {
                if let Some(to) = arena.get_mut(w.at..w.at + w.w) {
                    to.copy_from_slice(&w.old.to_le_bytes()[..w.w]);
                }
            }
        }
        self.cpu.set_memory(before.memory);
        self.fab.rows = before.rows;
        x.unready = true;

        let from = (self.cpu.pc(), self.cpu.is_thumb());
        let (start, steps) = (self.cpu.count(), self.cpu.counts().steps);
        let (census, cpsr) = (*self.cpu.census(), self.cpu.cpsr());
        let (seen, ordered) = (*self.fab.view.counters(), self.cpu.events().cp_writes);
        let how = self.cpu.run_stretch(&mut *self.fab, start + land.units, false);
        if how != Stretch::Count {
            d.push_str(&format!(" the interpreter ended by {how:?}"));
        }
        let regs = self.cpu.regs();
        for k in 0..15 {
            if regs.r[k] != land.r[k] {
                d.push_str(&format!(" r{k} {:#x}/{:#x}", land.r[k], regs.r[k]));
            }
        }
        if key(self.cpu.pc(), self.cpu.is_thumb()) != key(land.pc, land.thumb) {
            d.push_str(&format!(" pc {:#x}/{:#x}", land.pc, self.cpu.pc()));
        }
        let moved = psr::I | psr::F;
        let want = (cpsr & !(0xF000_0000 | psr::T | moved))
            | (masks & moved)
            | land.nzcv
            | if land.thumb { psr::T } else { 0 };
        if self.cpu.cpsr() != want {
            d.push_str(&format!(" cpsr {want:#x}/{:#x}", self.cpu.cpsr()));
        }
        let ran = self.cpu.counts().steps.wrapping_sub(steps);
        let took = self.cpu.count().wrapping_sub(start);
        let fold = self.cpu.census().fold.wrapping_sub(census.fold);
        if (ran, took, fold) != (land.n, land.units, land.fold) {
            d.push_str(&format!(
                " instructions, eighths, waits {:?}/{:?}",
                (land.n, land.units, land.fold),
                (ran, took, fold)
            ));
        }
        let v = self.fab.view.counters();
        let made = (v.n_reads - seen.n_reads, v.n_writes - seen.n_writes);
        if made != touched {
            d.push_str(&format!(" accesses {touched:?}/{made:?}"));
        }
        let ordered = self.cpu.events().cp_writes.wrapping_sub(ordered);
        if ordered != u64::from(orders) {
            d.push_str(&format!(" cache operations {orders}/{ordered}"));
        }
        let now = Before::of(&self.cpu, &self.fab);
        for (what, same) in [
            ("the caches", now.memory.0 == after.memory.0),
            ("the memory's time", now.memory.1 == after.memory.1),
            ("the open rows", now.rows == after.rows),
        ] {
            if !same {
                d.push_str(&format!(" {what}"));
            }
        }
        let arena = self.fab.stores.arena(x.owner);
        for (at, w, val) in &mem {
            let now = arena.get(*at..at + w).unwrap_or(&[]);
            if now != val {
                d.push_str(&format!(" arena[{at:#x}/{w}] {val:x?}/{now:x?}"));
            }
        }
        self.fab.note_code();
        x.checks.0 += 1;
        if !d.is_empty() {
            x.differs(format!(
                "{} at {:#x}, {} instruction(s) at {}: translated/interpreted{d}; blocks {keys:x?}",
                if from.1 { "Thumb" } else { "ARM" },
                from.0,
                land.n,
                self.fab.now().0
            ));
        }
    }
}

impl MpuXlat {
    fn differs(&mut self, what: String) {
        self.checks.1 += 1;
        if self.first.len() < 24 {
            self.first.push(what);
        }
    }
}
