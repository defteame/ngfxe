// SPDX-License-Identifier: MPL-2.0

//! Scratch blocks: each SoC block the node has no model for stores and returns (big-endian, as the bus assembles), as a
//! block that forgot writes would be wrong, not unmodelled. The firmware reaching one is a finding: the first access
//! prints a `SCRATCH` line on stderr, and the end-of-run census ([`write_census`]) names every block touched (the
//! scenario report's scratch rule parses it; golden runs touch none). Eight blocks are scratch with the self-test
//! wiring, nine without (TESTIF): its known-limitations row (`ngfxe-node-upp::scratch (8 blocks)`,
//! `docs/reference/known-limitations.md`).
//!
//! The section (leaf `scratch`) holds every scratch block in composition order, each store saved whole (0xC20 bytes).

use alloc::boxed::Box;
use core::fmt;

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Stream, Width};
use ngfxe_emu_state::{Visit, Visitor};

/// The largest block, CDMA's 0xC20 bytes: every store is this big.
pub const SCRATCH_MAX: usize = 0xC20;
/// The UPP's block count (22, [`crate::BLOCKS`]), the census's total.
pub const UPP_BLOCKS: u32 = crate::BLOCKS.len() as u32;

/// One scratch block.
#[derive(Clone, PartialEq, Eq, Debug, ngfxe_emu_state::Visit)]
#[schema(prefix = "b->")]
pub struct Scratch {
    /// The block's name in the access-control table.
    #[skip(wiring)]
    pub name: &'static str,
    /// Its base.
    #[fact("a scratch block's base")]
    pub base: u32,
    /// Its size, capped at [`SCRATCH_MAX`].
    #[fact("a scratch block's size")]
    pub size: u32,
    /// The store, saved whole.
    #[whole]
    pub store: Box<[u8; SCRATCH_MAX]>,
    /// Reads.
    #[state]
    pub reads: u64,
    /// Writes.
    #[state]
    pub writes: u64,
    /// The lowest offset accessed.
    #[state]
    pub touched_lo: u32,
    /// The highest offset accessed.
    #[state]
    pub touched_hi: u32,
    /// Whether it was accessed.
    #[state]
    pub any: bool,
    /// The first access's pc.
    #[state]
    pub first_pc: u32,
    /// Its offset.
    #[state]
    pub first_off: u32,
    /// Whether it wrote.
    #[state]
    pub first_is_write: bool,
}

/// The `upp.scratch` section's version.
pub const STATE_VERSION: u32 = 2;
/// The section's leaf (`upp.scratch` on a one-node board).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("scratch", STATE_VERSION);

impl Scratch {
    /// An untouched block; `size` is capped at [`SCRATCH_MAX`].
    #[must_use]
    pub fn new(name: &'static str, base: u32, size: u32) -> Scratch {
        Scratch {
            name,
            base,
            size: size.min(SCRATCH_MAX as u32),
            store: Box::new([0; SCRATCH_MAX]),
            reads: 0,
            writes: 0,
            touched_lo: 0,
            touched_hi: 0,
            any: false,
            first_pc: 0,
            first_off: 0,
            first_is_write: false,
        }
    }

    /// Announces the first access on stderr; every access widens the touched range.
    fn touch(&mut self, pc: u32, off: u32, is_write: bool, fx: &mut Effects) {
        if !self.any {
            self.any = true;
            self.touched_lo = off;
            self.touched_hi = off;
            self.first_pc = pc;
            self.first_off = off;
            self.first_is_write = is_write;
            fx.print(
                Stream::Stderr,
                format_args!(
                    "SCRATCH  {}+0x{:03X} {} at pc=0x{:08X}: first access to an UNMODELLED block (store-and-return; \
                     known limitation `ngfxe-node-upp::scratch (8 blocks)`).  This is a finding.",
                    self.name,
                    off,
                    if is_write { "write" } else { "read" },
                    pc
                ),
            );
        }
        if off < self.touched_lo {
            self.touched_lo = off;
        }
        if off > self.touched_hi {
            self.touched_hi = off;
        }
    }

    /// Big-endian bytes `off..off+size`, or 0 past the block.
    #[must_use]
    pub fn load(&self, off: u32, size: u8) -> u32 {
        if u64::from(off) + u64::from(size) > u64::from(self.size) {
            return 0;
        }
        let o = off as usize;
        self.store[o..o + usize::from(size)]
            .iter()
            .fold(0u32, |v, &b| (v << 8) | u32::from(b))
    }
}

impl Device for Scratch {
    const FIDELITY: Fidelity = Fidelity {
        device: "scratch (8 blocks)",
        rung: Rung::L0,
        target: Rung::L1,
    };

    /// Counted and touched before the bounds check.
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.reads = self.reads.wrapping_add(1);
        self.touch(a.origin.pc, a.off, false, fx);
        self.load(a.off, a.size())
    }

    /// Stored big-endian inside the block, dropped past it.
    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        self.writes = self.writes.wrapping_add(1);
        self.touch(a.origin.pc, a.off, true, fx);
        let size = a.size();
        if u64::from(a.off) + u64::from(size) > u64::from(self.size) {
            return;
        }
        for i in 0..size {
            self.store[a.off as usize + usize::from(i)] = (v >> (8 * u32::from(size - 1 - i))) as u8;
        }
    }

    /// The stored bytes, uncounted.
    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(self.load(off, w.bytes()))
    }

    /// The UPP reset: the store forgets, the counters and the first access stay.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.store.fill(0);
    }
}

/// The scratch section; the block count is a build fact of the container's own section.
#[derive(Debug)]
pub struct ScratchSection<'a>(pub &'a mut [Scratch]);

impl Visit for ScratchSection<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        for b in self.0.iter_mut().take(UPP_BLOCKS as usize) {
            b.visit(v);
        }
    }
}

/// Writes the end-of-run census (`upp8m:`): the header, a row per touched block, then the untouched ones. `nblocks` is
/// the UPP's block count.
///
/// # Errors
///
/// The writer's.
pub fn write_census(f: &mut dyn fmt::Write, nblocks: u32, blocks: &[Scratch]) -> fmt::Result {
    let (mut n_acc, mut n_blk) = (0u64, 0u32);
    for b in blocks {
        let a = b.reads.wrapping_add(b.writes);
        n_acc = n_acc.wrapping_add(a);
        n_blk += u32::from(a != 0);
    }
    let n = blocks.len() as u32;
    writeln!(
        f,
        "upp8m: {} block(s), {} modelled, {} scratch; {} scratch access(es) in {} block(s)",
        nblocks,
        nblocks.wrapping_sub(n),
        n,
        n_acc,
        n_blk
    )?;
    for b in blocks {
        if b.reads == 0 && b.writes == 0 {
            continue;
        }
        writeln!(
            f,
            "  {:<9} 0x{:08X}  r={:<6} w={:<6}  offsets 0x{:03X}..0x{:03X}  first {} +0x{:03X} pc=0x{:08X}",
            b.name,
            b.base,
            b.reads,
            b.writes,
            if b.any { b.touched_lo } else { 0 },
            if b.any { b.touched_hi } else { 0 },
            if b.first_is_write { "W" } else { "R" },
            b.first_off,
            b.first_pc
        )?;
    }
    f.write_str("  untouched:")?;
    let mut untouched = 0;
    for b in blocks {
        if b.reads == 0 && b.writes == 0 {
            write!(f, " {}", b.name)?;
            untouched += 1;
        }
    }
    writeln!(f, "{}", if untouched != 0 { "" } else { " (none)" })
}
