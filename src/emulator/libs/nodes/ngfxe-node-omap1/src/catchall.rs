// SPDX-License-Identifier: MPL-2.0

//! What answers a block no model answers: each access is counted by block and as an unknown access; a read gives the
//! fault value, zero; a write is dropped. The first [`LOG_LEN`] accesses are kept in order, with the instruction's
//! address. Not state: the counts and the log are the run's.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::{Access, AccessKind, Effects};

use crate::map::BLOCKS;

/// The catch-all's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // a block with no model: its accesses logged, a read zero
    Fidelity {
        device: "catch-all",
        rung: Rung::L0,
        target: Rung::L1,
    },
];

/// How many accesses the log keeps.
pub const LOG_LEN: usize = 4096;

/// One access.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Logged {
    /// The block's row in [`BLOCKS`].
    pub row: u16,
    /// The bus address.
    pub addr: u32,
    /// The access's width in bytes.
    pub size: u8,
    /// The value written; `None` for a read.
    pub written: Option<u32>,
    /// The instruction's address.
    pub pc: u32,
}

/// The counts and the log.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CatchAll {
    /// Reads and writes by row.
    counts: Vec<(u64, u64)>,
    /// The first [`LOG_LEN`] accesses.
    pub log: Vec<Logged>,
}

impl Default for CatchAll {
    fn default() -> Self {
        CatchAll::new()
    }
}

impl CatchAll {
    /// No access yet.
    #[must_use]
    pub fn new() -> CatchAll {
        CatchAll {
            counts: alloc::vec![(0, 0); BLOCKS.len()],
            log: Vec::new(),
        }
    }

    /// An access to row `row`'s block; `value` is a write's. A read's answer.
    pub fn access(&mut self, row: usize, a: &Access, value: u32, fx: &mut Effects) -> u32 {
        let write = a.kind == AccessKind::Write;
        fx.count_unknown(write);
        if let Some((reads, writes)) = self.counts.get_mut(row) {
            let n = if write { writes } else { reads };
            *n = n.wrapping_add(1);
        }
        if self.log.len() < LOG_LEN {
            self.log.push(Logged {
                row: row as u16,
                addr: BLOCKS.get(row).map_or(0, |b| b.base).wrapping_add(a.off),
                size: a.size(),
                written: write.then_some(value),
                pc: a.origin.pc,
            });
        }
        if write { 0 } else { fx.fault_value(a.size()) }
    }

    /// The blocks the run reached, by name, with their reads and writes.
    pub fn reached(&self) -> impl Iterator<Item = (&'static str, u64, u64)> + '_ {
        self.counts
            .iter()
            .zip(BLOCKS)
            .filter(|((r, w), _)| r + w != 0)
            .map(|(&(r, w), b)| (b.name, r, w))
    }

    /// The report's line of them; `None` where the run reached none.
    #[must_use]
    pub fn line(&self) -> Option<String> {
        let each: Vec<String> = self
            .reached()
            .map(|(name, r, w)| format!("{name} {r} read(s) {w} write(s)"))
            .collect();
        (!each.is_empty()).then(|| {
            format!(
                "unknown   the MPU reached {} block(s) with no model: {}",
                each.len(),
                each.join(", ")
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_core::{AccessCtx, AddrSpace, FaultPolicy, Time, Width};

    use super::*;

    #[test]
    fn the_report_names_the_blocks_reached() {
        let mut c = CatchAll::new();
        assert_eq!(c.line(), None);
        let mut fx = Effects::new(FaultPolicy::Zero);
        let row = BLOCKS.iter().position(|b| b.name == "FAC").expect("a row");
        for kind in [AccessKind::Read, AccessKind::Write, AccessKind::Write] {
            let a = Access::new(&AccessCtx::harness(Time::ZERO), AddrSpace::Data, 0x10, Width::W8, kind);
            c.access(row, &a, 5, &mut fx);
        }
        assert_eq!(
            c.line().as_deref(),
            Some("unknown   the MPU reached 1 block(s) with no model: FAC 1 read(s) 2 write(s)")
        );
        assert_eq!(c.log[1].addr, 0xFFFB_A810);
        assert_eq!((c.log[0].written, c.log[1].written), (None, Some(5)));
    }
}
