// SPDX-License-Identifier: MPL-2.0

//! A DSP's RHEA latch: the ports of a DSP's I/O view that no block of the node declares, answered as counted 16-bit
//! cells that keep what is written. The first access to each port prints a line on stderr from inside the access, as a
//! latch block's does (`crate::latches`). Which blocks a TIKU DSP reaches beyond those of its RHEA window that the
//! MCU's map names is unread \[U\]; a run names each port it touches. Each DSP has its own latch, with its section
//! [`SECTION`] under the DSP.

use alloc::collections::BTreeMap;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::{Effects, Stream};
use ngfxe_emu_state::{Visit, Visitor};

/// The section's leaf: each DSP's latch under its agent (`tiku.cdsp.rhea.latch`).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("rhea.latch", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 1;

/// The latch's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // each DSP's RHEA latch: the ports of its I/O view no block declares, kept, each first access printed
    Fidelity {
        device: "rhea-latch",
        rung: Rung::L0,
        target: Rung::L1,
    },
];

/// One DSP's latch.
#[derive(Clone, Debug, Default)]
pub struct RheaLatch {
    /// Each port touched, its cell.
    pub cells: BTreeMap<u16, u16>,
    /// Reads.
    pub reads: u64,
    /// Writes.
    pub writes: u64,
}

impl RheaLatch {
    /// An access of `port` by DSP `who` at `pc` (`value` `None` for a read): the cell's value read or the value
    /// written.
    pub fn access(&mut self, fx: &mut Effects, who: &str, port: u16, value: Option<u16>, pc: u32) -> u16 {
        if !self.cells.contains_key(&port) {
            fx.print(
                Stream::Stderr,
                format_args!(
                    "RHEA     {who} port 0x{port:04X} {} at pc=0x{pc:06X}: first access to a port no block of the node \
                     declares (a latch; known limitation `ngfxe-node-tiku::rhea-latch`)",
                    if value.is_some() { "write" } else { "read" }
                ),
            );
        }
        let cell = self.cells.entry(port).or_insert(0);
        match value {
            Some(v) => {
                self.writes = self.writes.wrapping_add(1);
                *cell = v;
                v
            }
            None => {
                self.reads = self.reads.wrapping_add(1);
                *cell
            }
        }
    }
}

impl Visit for RheaLatch {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let mut n = self.cells.len() as u32;
        v.field("n");
        v.u32(&mut n);
        if v.loading() {
            self.cells.clear();
            for _ in 0..n {
                let (mut port, mut cell) = (0u16, 0u16);
                v.field("port");
                v.u16(&mut port);
                v.field("cell");
                v.u16(&mut cell);
                if !v.ok() {
                    return;
                }
                self.cells.insert(port, cell);
            }
        } else {
            for (port, cell) in &mut self.cells {
                let mut p = *port;
                v.field("port");
                v.u16(&mut p);
                v.field("cell");
                v.u16(cell);
            }
        }
        v.field("reads");
        v.u64(&mut self.reads);
        v.field("writes");
        v.u64(&mut self.writes);
    }
}
