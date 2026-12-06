// SPDX-License-Identifier: MPL-2.0

//! A latch block: a block with no model on this rung's path, served as counted 16-bit cells that keep what is written.
//! A block that forgot what the firmware wrote would be wrong, not unmodelled. The first time the firmware reaches one
//! is a finding, so the first access prints a line on stderr from inside the access. On the path to the scheduler the
//! MCU reaches none of them but the USB block's three words \[C:run\]; the rest are the C-DSP's RHEA bridge, the
//! A-DSP's trace interface and the radio DSP's blocks of the 2G body.
//!
//! The section is [`SECTION`]: every latch block of the node in order, each block's cells saved whole.

use alloc::boxed::Box;
use alloc::vec;

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Stream, Width};
use ngfxe_emu_state::{Visit, Visitor};

/// One latch block.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Latches {
    /// Its name.
    pub name: &'static str,
    /// Its cells.
    pub cells: Box<[u16]>,
    /// Reads.
    pub reads: u64,
    /// Writes.
    pub writes: u64,
    /// Accessed at all.
    pub touched: bool,
}

/// The section's version.
pub(crate) const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("latches", STATE_VERSION);

impl Latches {
    /// The block `name` of `size` bytes.
    #[must_use]
    pub(crate) fn new(name: &'static str, size: u32) -> Latches {
        Latches {
            name,
            cells: vec![0; (size as usize).div_ceil(2)].into_boxed_slice(),
            reads: 0,
            writes: 0,
            touched: false,
        }
    }

    fn touch(&mut self, a: &Access, write: bool, fx: &mut Effects) {
        if self.touched {
            return;
        }
        self.touched = true;
        fx.print(
            Stream::Stderr,
            format_args!(
                "LATCHES  {}+0x{:03X} {} at pc=0x{:08X}: first access to a block with no model on this path (a store, \
                 known limitation `ngfxe-node-tiku::latches`).  This is a finding.",
                self.name,
                a.off,
                if write { "write" } else { "read" },
                a.origin.pc
            ),
        );
    }
}

impl Device for Latches {
    const FIDELITY: Fidelity = Fidelity {
        device: "latches",
        rung: Rung::L0,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.touch(a, false, fx);
        self.reads = self.reads.wrapping_add(1);
        self.cells.get((a.off >> 1) as usize).copied().map_or(0, u32::from)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.touch(a, true, fx);
        self.writes = self.writes.wrapping_add(1);
        if let Some(c) = self.cells.get_mut((a.off >> 1) as usize) {
            *c = value as u16;
        }
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        self.cells.get((off >> 1) as usize).copied().map(u32::from)
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.cells.fill(0);
    }
}

/// The section: every latch block in its order.
pub(crate) struct LatchesSection<'a>(pub &'a mut [Latches]);

impl Visit for LatchesSection<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        for b in self.0.iter_mut() {
            v.field("cells");
            for c in &mut b.cells {
                v.u16(c);
            }
            v.field("reads");
            v.u64(&mut b.reads);
            v.field("writes");
            v.u64(&mut b.writes);
            v.field("touched");
            v.bool(&mut b.touched);
        }
    }
}
