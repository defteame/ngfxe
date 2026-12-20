// SPDX-License-Identifier: MPL-2.0

//! The catch-all: what answers a row of the SoC table no model answers.
//!
//! Every access is counted against its row and, the MCU's, as an unknown access (the discovery hook's count, so a run's
//! unknown accesses name the rows they reached); the DSP's, through its I/O view, are counted apart by row; a read is
//! the fault value, zero under the node's policy; a write is dropped. The first [`LOG_LEN`] accesses are kept in order
//! with the instruction's address and the master. That is what the core-alone trial's test bus answered for every
//! register but its six stand-ins (`tests/tests/wd2_mcu_boot.rs`). Known-limitations row:
//! `ngfxe-node-wd2::catch-all`. Not state: the counts and the log are the run's, and a restored machine starts them
//! afresh.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::{Access, AccessKind, Effects};

use crate::map::BLOCKS;

/// The catch-all's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // a row with no model: its accesses logged, a read zero
    Fidelity {
        device: "catch-all",
        rung: Rung::L0,
        target: Rung::L1,
    },
];

/// How many accesses the log keeps.
pub const LOG_LEN: usize = 4096;

/// One access a catch-all answered.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CatchRec {
    /// The row's index in [`BLOCKS`].
    pub row: u16,
    /// The bus address.
    pub addr: u32,
    /// The access's width in bytes.
    pub size: u8,
    /// A write.
    pub write: bool,
    /// The value written; 0 for a read.
    pub value: u32,
    /// The instruction's address.
    pub pc: u32,
    /// The DSP's access (through its I/O view), not the MCU's.
    pub dsp: bool,
}

/// The counts and the log of the rows no model answers.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct CatchAll {
    /// The MCU's reads and writes by row, as `BLOCKS` orders them.
    pub counts: Vec<(u64, u64)>,
    /// The DSP's reads and writes by row.
    pub dsp_counts: Vec<(u64, u64)>,
    /// The first [`LOG_LEN`] accesses.
    pub log: Vec<CatchRec>,
    /// Accesses past the log's end.
    pub n_unlogged: u64,
}

impl CatchAll {
    /// No access yet.
    #[must_use]
    pub fn new() -> CatchAll {
        CatchAll {
            counts: alloc::vec![(0, 0); BLOCKS.len()],
            dsp_counts: alloc::vec![(0, 0); BLOCKS.len()],
            log: Vec::new(),
            n_unlogged: 0,
        }
    }

    /// An access to row `row`'s block at offset `a.off`: counted, logged, a read the fault value.
    pub fn access(&mut self, row: usize, a: &Access, value: u32, fx: &mut Effects) -> u32 {
        let write = a.kind == AccessKind::Write;
        let dsp = a.master == crate::masters::DSP;
        if !dsp {
            fx.count_unknown(write);
        }
        let counts = if dsp { &mut self.dsp_counts } else { &mut self.counts };
        if let Some(c) = counts.get_mut(row) {
            if write {
                c.1 = c.1.wrapping_add(1);
            } else {
                c.0 = c.0.wrapping_add(1);
            }
        }
        let base = BLOCKS.get(row).and_then(|b| b.span()).map_or(0, |s| s.base);
        if self.log.len() < LOG_LEN {
            self.log.push(CatchRec {
                row: row as u16,
                addr: base.wrapping_add(a.off),
                size: a.size(),
                write,
                value: if write { value } else { 0 },
                pc: a.origin.pc,
                dsp,
            });
        } else {
            self.n_unlogged = self.n_unlogged.wrapping_add(1);
        }
        if write { 0 } else { fx.fault_value(a.size()) }
    }

    /// The rows the MCU reached, by name, with their reads and writes.
    pub fn reached(&self) -> impl Iterator<Item = (&'static str, u64, u64)> + '_ {
        self.counts
            .iter()
            .zip(BLOCKS)
            .filter(|((r, w), _)| r + w != 0)
            .map(|(&(r, w), b)| (b.name, r, w))
    }

    /// The rows the DSP reached, by name, with its reads and writes.
    pub fn reached_dsp(&self) -> impl Iterator<Item = (&'static str, u64, u64)> + '_ {
        self.dsp_counts
            .iter()
            .zip(BLOCKS)
            .filter(|((r, w), _)| r + w != 0)
            .map(|(&(r, w), b)| (b.name, r, w))
    }

    /// `unknown`: the blocks with no model the run reached, the MCU's accesses and the DSP's on a line each; none
    /// where it reached none.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let by: [(&str, Vec<_>); 2] = [("MCU", self.reached().collect()), ("DSP", self.reached_dsp().collect())];
        by.iter()
            .filter(|(_, rows)| !rows.is_empty())
            .map(|(who, rows)| {
                let each: Vec<String> = rows
                    .iter()
                    .map(|(name, r, w)| format!("{name} {r} read(s) {w} write(s)"))
                    .collect();
                format!(
                    "unknown   the {who} reached {} block(s) with no model: {}",
                    rows.len(),
                    each.join(", ")
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_core::{AccessCtx, AddrSpace, FaultPolicy, Time, Width};

    use super::*;

    /// A run that reached no such block says nothing; one that did names each with its reads and writes.
    #[test]
    fn a_report_names_the_blocks_it_reached() {
        let row = |name: &str| BLOCKS.iter().position(|b| b.name == name).expect("a row of the table");
        let mut c = CatchAll::new();
        assert!(c.lines().is_empty());
        let mut fx = Effects::new(FaultPolicy::Zero);
        for (name, kind) in [
            ("CCP", AccessKind::Read),
            ("CCP", AccessKind::Write),
            ("CCP", AccessKind::Write),
            ("USB", AccessKind::Read),
        ] {
            let cx = AccessCtx::harness(Time::ZERO);
            let a = Access::new(&cx, AddrSpace::Data, 0x10, Width::W16, kind);
            c.access(row(name), &a, 5, &mut fx);
        }
        assert_eq!(
            c.lines(),
            ["unknown   the MCU reached 2 block(s) with no model: USB 1 read(s) 0 write(s), CCP 1 read(s) 2 write(s)"]
        );
    }
}
