// SPDX-License-Identifier: MPL-2.0

//! The interpreter's decoded block cache: each block of the MCU's code is decoded once (each instruction's word,
//! handler and static tripwire answer) and stepped from the cache as [`Arm7tdmi::step`] would run it, with no fetch,
//! table lookup or form test. Not state: a run is the same with the cache on or off ([`Arm7tdmi::set_blocks`]).
//!
//! A block starts at any instruction the core reaches and ends at the first that may write the PC or the CPSR's mode
//! (`arm_ends`, `thumb_ends`), at [`MAX_INSNS`] or at its 4 KiB page's end; it keeps the two words its last step
//! prefetches. Correctness does not depend on where blocks end: a step takes the block's next instruction only when
//! the core stands at its address in its state.
//!
//! Exactness: a step always runs the core's `prefetch[0]`, as in mGBA, using the block's handler only when the block's
//! word is that word (a word fetched before a store changed it runs as fetched). The prefetched word (`prefetch[1]`)
//! comes from the block, so every write that reaches a code page drops the cache before the next step: the cache marks
//! its blocks' pages in the code pages (`crate::mgba::code`), and each of their reports drops it and ends the block a
//! store was in. A new view generation ([`Arm7tdmi::follow_code_gen`]) drops it too. While on, the cache keeps the code
//! pages on.
//!
//! [`Arm7tdmi::step`]: crate::mgba::Arm7tdmi::step
//! [`Arm7tdmi::set_blocks`]: crate::mgba::Arm7tdmi::set_blocks
//! [`Arm7tdmi::follow_code_gen`]: crate::mgba::Arm7tdmi::follow_code_gen

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use crate::mgba::MgbaBus;
use crate::mgba::code::PAGE_SHIFT;
use crate::mgba::cpu::{Arm7tdmi, Handler};
use crate::variant::CoreVariant;

/// The most instructions a block holds.
pub const MAX_INSNS: usize = 32;
/// The block table's slots (a power of two), in sets of two. The hot set is ~10^4 blocks, one per entry point; a
/// direct-mapped table of 8 Ki slots remade Phantom Spider's blocks over and over.
const TABLE: usize = 1 << 15;
/// The arena's entries past which the cache starts again (hot blocks hold 4–6 instructions, measured).
const ARENA_CAP: usize = 1 << 19;

/// One instruction of a block, or one of its two trailing words.
pub(crate) struct Entry<V: CoreVariant, B: MgbaBus> {
    /// The word as fetched (a Thumb halfword in the low 16 bits).
    pub(crate) word: u32,
    /// Its handler.
    pub(crate) f: Handler<V, B>,
    /// The tripwire passes it by when no C taint is live (`Tripwire::insn_plain`'s static part).
    pub(crate) plain: bool,
}

impl<V: CoreVariant, B: MgbaBus> Clone for Entry<V, B> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<V: CoreVariant, B: MgbaBus> Copy for Entry<V, B> {}

/// A block's place in the arena.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Block {
    /// Its first instruction's address.
    pub(crate) start: u32,
    /// Thumb state.
    pub(crate) thumb: bool,
    /// The fetch window it was read through (a bus region id).
    pub(crate) window: u32,
    /// Its first entry in the arena.
    pub(crate) at: u32,
    /// Its instructions (the arena holds two more entries after them: the trailing words).
    pub(crate) n: u32,
}

/// Where the next step stands in a block, valid when the core stands at `pc` in the state and fetch window `tag`
/// names ([`tag`]).
#[derive(Copy, Clone, Debug)]
pub(crate) struct Cursor {
    /// The instruction's entry in the arena.
    pub(crate) at: u32,
    /// The entry past its block's last instruction; 0 means no cursor (a code-page write sets it).
    pub(crate) end: u32,
    /// The instruction's address.
    pub(crate) pc: u32,
    /// The window the block was read through, and its state.
    pub(crate) tag: u32,
}

impl Cursor {
    /// No cursor.
    pub(crate) const NONE: Cursor = Cursor {
        at: 0,
        end: 0,
        pc: 0,
        tag: 0,
    };
}

/// A cursor's tag: the fetch window (a bus region id, below 2^31: the sentinel is never cached) and Thumb state.
#[inline(always)]
pub(crate) const fn tag(window: u32, thumb: bool) -> u32 {
    window | (thumb as u32) << 31
}

/// What the cache did (this process's work, not state).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockStats {
    /// Blocks made.
    pub made: u64,
    /// Their instructions.
    pub made_insns: u64,
    /// Steps run from the cache.
    pub steps: u64,
    /// Steps that entered a block by its table (not the next instruction of the last).
    pub lookups: u64,
    /// Steps the cache could not take (its window's code not kept: [`MgbaBus::code_writes_reported`]).
    pub declined: u64,
    /// Whole-cache drops on a code-page write or whole drop.
    pub drops: u64,
    /// Whole-cache drops because the view's generation moved.
    pub regens: u64,
    /// Whole-cache drops because the arena was full.
    pub flushes: u64,
}

/// The cache: what every step reads inline, the rest boxed (the core is built on its node's stack).
pub(crate) struct Blocks<V: CoreVariant, B: MgbaBus> {
    /// Steps may run from it (the node's switch).
    pub(crate) on: bool,
    /// The code pages reported a write or a whole drop: the next block's entry drops the cache first.
    pub(crate) dirty: bool,
    pub(crate) cursor: Cursor,
    pub(crate) arena: Vec<Entry<V, B>>,
    /// Steps run from the cache ([`BlockStats::steps`]).
    pub(crate) steps: u64,
    pub(crate) cold: Box<Cold>,
}

/// The cache's parts a block's entry reads, not every step.
pub(crate) struct Cold {
    /// The view's generation the blocks were made under (its low 32 bits).
    pub(crate) code_gen: u32,
    /// Block index + 1 by its start's key (0: empty), in sets of two.
    table: Box<[(u32, u32)]>,
    pub(crate) blocks: Vec<Block>,
    pub(crate) stats: BlockStats,
}

/// A block's key: its start, with the Thumb state in bit 0 (free: every instruction address is halfword-aligned).
#[inline(always)]
const fn key(pc: u32, thumb: bool) -> u32 {
    pc | thumb as u32
}

/// The first slot of a key's set of two.
#[inline(always)]
const fn slot(k: u32) -> usize {
    (((k >> 1) ^ (k >> 15)) as usize & (TABLE / 2 - 1)) * 2
}

impl<V: CoreVariant, B: MgbaBus> Blocks<V, B> {
    /// An empty cache, off.
    pub(crate) fn new() -> Self {
        Self {
            on: false,
            dirty: false,
            cursor: Cursor::NONE,
            arena: Vec::new(),
            steps: 0,
            cold: Box::new(Cold {
                code_gen: 0,
                table: Box::default(),
                blocks: Vec::new(),
                stats: BlockStats::default(),
            }),
        }
    }

    /// On or off; either way the cache starts empty. The table is allocated the first time it goes on.
    pub(crate) fn set_on(&mut self, on: bool) {
        if on && self.cold.table.is_empty() {
            self.cold.table = vec![(0u32, 0u32); TABLE].into_boxed_slice();
        }
        self.on = on;
        self.drop_all();
    }

    /// Drops every block (table, arena, cursor); the code pages stay marked.
    pub(crate) fn drop_all(&mut self) {
        if !self.cold.blocks.is_empty() {
            self.cold.table.fill((0, 0));
            self.cold.blocks.clear();
            self.arena.clear();
        }
        self.cursor = Cursor::NONE;
        self.dirty = false;
    }

    /// A code-page write or whole drop: the cache drops before the next block entry, and the current block ends.
    #[inline(always)]
    pub(crate) fn heard(&mut self) {
        self.dirty = true;
        self.cursor.end = 0;
    }

    /// The block starting at `pc` in state `thumb` read through window `window`, if made.
    #[inline(always)]
    pub(crate) fn find(&self, pc: u32, thumb: bool, window: u32) -> Option<u32> {
        let k = key(pc, thumb);
        let s = slot(k);
        let (t0, b0) = *self.cold.table.get(s)?;
        let (t1, b1) = *self.cold.table.get(s + 1)?;
        let b = if t0 == k && b0 != 0 {
            b0
        } else if t1 == k && b1 != 0 {
            b1
        } else {
            return None;
        };
        let i = b - 1;
        self.cold
            .blocks
            .get(i as usize)
            .filter(|blk| blk.window == window && blk.start == pc && blk.thumb == thumb)
            .map(|_| i)
    }

    /// Records a block made at `pc` from `entries` (its instructions, then its two trailing words) and returns its
    /// index. A full arena starts the cache again first.
    pub(crate) fn add(&mut self, pc: u32, thumb: bool, window: u32, entries: &[Entry<V, B>]) -> u32 {
        if self.arena.len() + entries.len() > ARENA_CAP {
            self.drop_all();
            self.cold.stats.flushes += 1;
        }
        let n = entries.len() as u32 - 2;
        let at = self.arena.len() as u32;
        self.arena.extend_from_slice(entries);
        let i = self.cold.blocks.len() as u32;
        self.cold.blocks.push(Block {
            start: pc,
            thumb,
            window,
            at,
            n,
        });
        // into its set's first slot; the old first moves to the second, and the old second goes
        let k = key(pc, thumb);
        let s = slot(k);
        if let Some(pair) = self.cold.table.get_mut(s..s + 2) {
            pair[1] = pair[0];
            pair[0] = (k, i + 1);
        }
        self.cold.stats.made += 1;
        self.cold.stats.made_insns += u64::from(n);
        i
    }
}

/// Whether an ARM instruction ends a block: it may write the PC or the CPSR's mode.
#[must_use]
pub(crate) const fn arm_ends(op: u32) -> bool {
    let rd15 = (op >> 12) & 0xF == 15;
    let rn15 = (op >> 16) & 0xF == 15;
    if op >> 28 == 0xF {
        return true;
    }
    match (op >> 25) & 7 {
        // data processing, multiplies, SWP, the halfword transfers, MRS/MSR, BX
        0 | 1 => {
            if (op & 0x0FFF_FFF0) == 0x012F_FF10 {
                return true;
            }
            // MSR, either form
            if (op & 0x0FB0_FFF0) == 0x0120_F000 || (op & 0x0FB0_F000) == 0x0320_F000 {
                return true;
            }
            // a halfword transfer writing back a PC base
            let half = (op & 0x0E00_0090) == 0x0000_0090 && (op >> 5) & 3 != 0;
            if half && rn15 && (op & 0x0020_0000 != 0 || op & 0x0100_0000 == 0) {
                return true;
            }
            // a multiply's destinations (RdHi in bits 19:16)
            let mul = (op & 0x0F00_00F0) == 0x0000_0090;
            rd15 || (mul && rn15)
        }
        // single transfers: a load of the PC, a PC base written back, the undefined space
        2 | 3 => {
            let l = op & 0x0010_0000 != 0;
            let wb = op & 0x0020_0000 != 0 || op & 0x0100_0000 == 0;
            ((op >> 25) & 1 == 1 && op & 0x10 != 0) || (l && rd15) || (rn15 && wb)
        }
        // block transfers: the PC loaded, the user bank, a PC base written back
        4 => (op & 0x0010_8000) == 0x0010_8000 || op & 0x0040_0000 != 0 || (rn15 && op & 0x0020_0000 != 0),
        // B, BL, the coprocessors, SWI
        _ => true,
    }
}

/// Whether a Thumb instruction ends a block: it may write the PC or the CPSR's mode.
#[must_use]
pub(crate) const fn thumb_ends(op: u32) -> bool {
    let h = op & 0xFFFF;
    match h >> 11 {
        // the conditional branches, SWI and the undefined `1101 1110`; B; BLX(1) (undefined here); BL's second half
        0x1A | 0x1B | 0x1C | 0x1D | 0x1F => true,
        // format 5: BX, BLX, and ADD/MOV with the PC as Rd
        0x08 if (h & 0xFC00) == 0x4400 => {
            let op2 = (h >> 8) & 3;
            op2 == 3 || (op2 != 1 && h & 0x87 == 0x87)
        }
        // the miscellaneous space: POP with the PC, and everything but ADD SP, PUSH and POP (undefined, BKPT)
        0x16 | 0x17 => {
            let m = h & 0x0F00;
            (h & 0xFF00) == 0xBD00 || !(m == 0x0000 || m == 0x0400 || m == 0x0500 || m == 0x0C00 || m == 0x0D00)
        }
        _ => false,
    }
}

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// Makes the block at `pc`, the core's next instruction, reading each word as the step fetches it. Returns its
    /// index, or `None` where the window is the sentinel or its code writes are not reported
    /// ([`MgbaBus::code_writes_reported`]).
    #[inline(never)]
    pub(crate) fn make_block(&mut self, bus: &mut B, pc: u32) -> Option<u32> {
        let thumb = self.core.thumb;
        if self.win.id == crate::mgba::cpu::SENTINEL || !bus.code_writes_reported(self.win.id) {
            return None;
        }
        let width: u32 = if thumb { 2 } else { 4 };
        let page_end = (pc >> PAGE_SHIFT).wrapping_add(1) << PAGE_SHIFT;
        let mut entries: [Entry<V, B>; MAX_INSNS + 2] = [Entry {
            word: 0,
            f: crate::mgba::exec_arm::ill,
            plain: false,
        }; MAX_INSNS + 2];
        let mut n = 0usize;
        let mut a = pc;
        loop {
            let e = self.decode_at(bus, a);
            let ends = if thumb { thumb_ends(e.word) } else { arm_ends(e.word) };
            entries[n] = e;
            n += 1;
            a = a.wrapping_add(width);
            if ends || n == MAX_INSNS || (page_end != 0 && a >= page_end) || a == 0 {
                break;
            }
        }
        // the two words after the last: what its step prefetches, and the next one's
        entries[n] = self.decode_at(bus, a);
        entries[n + 1] = self.decode_at(bus, a.wrapping_add(width));
        // mark the pages it read: its first instruction's (a block stays in that page) and its last trailing word's
        // (which may lie in the next page, or wrap to the space's first)
        let tail = a.wrapping_add(width);
        self.code.mark(u64::from(pc), u64::from(pc) + 1);
        self.code.mark(u64::from(tail), u64::from(tail) + 1);
        let window = self.win.id;
        Some(self.blocks.add(pc, thumb, window, &entries[..n + 2]))
    }

    /// The entry for the instruction at `a`, read as the fetch reads it.
    #[inline(always)]
    fn decode_at(&mut self, bus: &mut B, a: u32) -> Entry<V, B> {
        let off = a & self.win.mask;
        if self.core.thumb {
            let word = self.fetch16(bus, off);
            Entry {
                word,
                f: self.thumb_handler(word),
                plain: crate::mgba::tripwire::thumb_plain(word & 0xFFFF),
            }
        } else {
            let word = self.fetch32(bus, off);
            Entry {
                word,
                f: self.arm_handler(word),
                plain: crate::mgba::tripwire::arm_plain(word),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{arm_ends, thumb_ends};

    /// The PC and mode writers end a block; plain instructions do not.
    #[test]
    fn the_ends_are_the_pc_and_mode_writers() {
        for op in [
            0xEA00_0000u32, // B
            0xEB00_0000,    // BL
            0xE12F_FF1E,    // BX lr
            0xEF00_0000,    // SWI
            0xE1A0_F00E,    // MOV pc, lr
            0xE59F_F000,    // LDR pc, [pc]
            0xE8BD_8000,    // LDM sp!, {pc}
            0xE8D0_0001,    // LDM r0, {r0}^
            0xE129_F000,    // MSR CPSR_fc, r0
            0xE321_F01F,    // MSR CPSR_c, #0x1F
            0xEE00_0000,    // a coprocessor
            0xF000_0000,    // the unconditional space
            0xE5BF_0004,    // LDR r0, [pc, #4]!
            0x0A00_0000,    // BEQ
        ] {
            assert!(arm_ends(op), "{op:08X}");
        }
        for op in [
            0xE1A0_0001u32, // MOV r0, r1
            0xE590_0000,    // LDR r0, [r0]
            0xE580_F000,    // STR pc, [r0]
            0xE10F_0000,    // MRS r0, CPSR
            0xE92D_4000,    // STMDB sp!, {lr}
            0xE000_0291,    // MUL r0, r1, r2
            0xE59F_0010,    // LDR r0, [pc, #16]
        ] {
            assert!(!arm_ends(op), "{op:08X}");
        }
        for op in [
            0xD000u32, 0xDF00, 0xDE00, 0xE000, 0xF800, 0xE800, 0x4770, 0x4778, 0x4487, 0x46F7, 0xBD00, 0xBE00,
        ] {
            assert!(thumb_ends(op), "{op:04X}");
        }
        for op in [
            0x2000u32, 0x4340, 0x4685, 0x4566, 0xB500, 0xBC01, 0xB082, 0x6800, 0xF000, 0x4800,
        ] {
            assert!(!thumb_ends(op), "{op:04X}");
        }
    }
}
