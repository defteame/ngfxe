// SPDX-License-Identifier: MPL-2.0

//! DSPSIO, a Lead3 DSP's serial port: `DSPSIODRR` (the received word) at `+0x00`, `DSPSIODXR` (the word to send) at
//! `+0x02` and `DSPSIOSPC` (the control) at `+0x04`. There is one block per DSP, placed by its node (TIKU's map,
//! `ngfxe_node_tiku::map`) \[C:fw: Nokia's register tool, its device "TikuEdge v1.1"; the 6230's register-block table,
//! 05.50's listing the C-DSP's alone\].
//!
//! The tool lists each register as read and written \[C:fw\]. TI's C54x serial port has three registers of these names
//! in this order (`DRR`, `DXR`, `SPC`: received, to send, the control and its ready bits), an analogy only \[S\]. The
//! MCU never uses the block: it is in the tables, never in a literal the code loads \[C:fw: the 6230's 05.50\]. The
//! DSP's use, and what the port is wired to on the board, are not read \[U\].
//!
//! The model is three latches: nothing is sent or received and no ready bit moves (its known-limitations row,
//! `ngfxe-ip-lead3::lead3.dspsio`). Reset values are 0 \[S\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};

use crate::latches::{SideLatches, kind};

/// The window: three words.
pub const SIZE: u32 = 6;
/// Halfword slots.
pub const NREGS: usize = (SIZE / 2) as usize;
/// `DSPSIODRR`'s offset: the received word.
pub const DRR: u32 = 0x00;
/// `DSPSIODXR`'s offset: the word to send.
pub const DXR: u32 = 0x02;
/// `DSPSIOSPC`'s offset: the control.
pub const SPC: u32 = 0x04;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf; the node adds the DSP as its instance.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3.dspsio", STATE_VERSION);

/// One DSP's serial port: the megacell's two-sided latches.
pub type DspSio = SideLatches<{ kind::DSPSIO }, NREGS>;

regs! {
    /// The port's registers (the register tool's names \[C:fw\]): latches for both masters.
    pub const REGS: RegTable<DspSio> = "lead3.dspsio" {
        0x00 DSPSIODRR L0 off rw(DspSio::rd, DspSio::wr);
        0x02 DSPSIODXR L0 off rw(DspSio::rd, DspSio::wr);
        0x04 DSPSIOSPC L0 off rw(DspSio::rd, DspSio::wr);
    }
}

impl Device for DspSio {
    const FIDELITY: Fidelity = Fidelity {
        device: "lead3.dspsio",
        rung: Rung::L0,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        REGS.write(self, a, value, fx);
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(u32::from(self.latch(off)))
    }

    /// The latches to 0 \[S\]; the counters stay.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.clear();
    }
}
