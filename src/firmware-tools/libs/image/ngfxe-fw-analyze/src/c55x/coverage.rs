// SPDX-License-Identifier: MPL-2.0

//! Per-KiB coverage of the DSP region and its code/data classification (an earlier analysis's method, on this crate's
//! decoder; the crate's README): the region decoded linearly from the vector table on, each 1 KiB block of flash
//! scored by the bytes the descent reached and by branch-landing consistency (of the relative branches in the block
//! whose target lies within 1 KiB, how many land on an instruction the linear decode also starts) and classed:
//! code if over 5 % reached, or if at least three branches were tested and at least 90 % landed; data if at least
//! three were tested and fewer than 60 % landed; unclear otherwise (measured: 99.7 % landing in covered blocks, 46 % on
//! the high-entropy data block) \[C: the earlier analysis's thresholds\].

use std::collections::BTreeSet;

use ngfxe_fw_mcu::dsp::{Flash, VECTORS_AT, flash_of_program, program_of_flash};
use ngfxe_isa_c55x::decode::{Insn, decode};
use ngfxe_isa_c55x::table::Flow;

use super::descent::Reach;

/// A block's class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockClass {
    /// Code.
    Code,
    /// Data.
    Data,
    /// Neither test decides.
    Unclear,
}

/// One 1 KiB block of the region.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Block {
    /// Its first flash address (a multiple of `0x400`; the first block starts at the region).
    pub start: u32,
    /// Its bytes inside the region.
    pub bytes: u32,
    /// Of them, reached by the descent.
    pub reached: u32,
    /// Relative branches tested.
    pub tested: u32,
    /// Of them, landing on a linear instruction start.
    pub landed: u32,
    /// The class.
    pub class: BlockClass,
}

/// The linear decode of the region from the vector table: `(program address, instruction)` in order.
#[must_use]
pub fn linear(flash: &Flash<'_>) -> Vec<(u32, Insn)> {
    let (_, hi) = flash.region().program();
    let mut a = program_of_flash(VECTORS_AT);
    let mut out = Vec::new();
    while a < hi {
        let Some(code) = flash.code_xip(a) else { break };
        let i = decode(code);
        out.push((a, i));
        a = a.wrapping_add(u32::from(i.len.max(1)));
    }
    out
}

/// The blocks of `flash`'s region, scored against `reach` (its flash bytes) and the linear decode `lin`.
#[must_use]
pub fn coverage(flash: &Flash<'_>, reach: &Reach, lin: &[(u32, Insn)]) -> Vec<Block> {
    let region = flash.region();
    let (lo, hi) = region.program();
    let covered = reach.covered();
    let starts: BTreeSet<u32> = lin.iter().map(|(a, _)| *a).collect();
    // relative jumps (not calls) of the linear decode, their targets counted from the end of the pair
    let mut tests: Vec<(u32, bool)> = Vec::new();
    for (k, (a, i)) in lin.iter().enumerate() {
        let Some(row) = i.row() else { continue };
        if !matches!(row.flow, Flow::Jump | Flow::CondJump) || !(row.bits.contains('L') || row.bits.contains('l')) {
            continue;
        }
        let end = a.wrapping_add(u32::from(i.len));
        let base = match lin.get(k.wrapping_add(1)) {
            Some((_, j)) if j.parallel() => end.wrapping_add(u32::from(j.len)),
            _ => end,
        };
        if let Some(t) = i.label(base)
            && t.abs_diff(*a) < 0x400
        {
            tests.push((*a, starts.contains(&t)));
        }
    }
    let mut out = Vec::new();
    let mut start = lo & !0x3FF;
    while start < hi {
        let b_lo = start.max(lo);
        let b_hi = start.wrapping_add(0x400).min(hi);
        let reached = covered.range(b_lo..b_hi).count() as u32;
        let (tested, landed) = tests
            .iter()
            .filter(|(a, _)| (b_lo..b_hi).contains(a))
            .fold((0u32, 0u32), |(t, l), (_, ok)| (t + 1, l + u32::from(*ok)));
        let bytes = b_hi - b_lo;
        let class = if reached * 20 > bytes || (tested >= 3 && landed * 10 >= tested * 9) {
            BlockClass::Code
        } else if tested >= 3 && landed * 10 < tested * 6 {
            BlockClass::Data
        } else {
            BlockClass::Unclear
        };
        out.push(Block {
            start: flash_of_program(start),
            bytes,
            reached,
            tested,
            landed,
            class,
        });
        start = start.wrapping_add(0x400);
    }
    out
}
