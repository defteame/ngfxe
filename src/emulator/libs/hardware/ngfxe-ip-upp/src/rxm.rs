// SPDX-License-Identifier: MPL-2.0

//! RxM, the RX modem (`HW_RxModemWordFlagInt1/2`, the FIQ `HW_RxModemInt`): in LLE mode, named latches
//! ([`crate::lle::Latches`]); its behaviour is not modelled.
//!
//! It sits at `0x06010600` \[S\], the window the node's block table calls `SCU`: the other half of the pair
//! [`crate::scu`] orders. No port the DSP's code addresses falls in it \[C\], and the MCU never reaches it \[C\].
//! Names \[C: name and offset\]: ESIM's list (block `RxM`).

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Width};
use ngfxe_emu_state::{Visit, Visitor};

use crate::lle::{Class, LatchBlock, LatchReg, Latches, reg};

/// The block's first MCU byte \[C\] (the firmware's access-control table; that it is RxM's is \[S\]).
pub const BASE: u32 = 0x0601_0600;
/// Its window \[C\].
pub const SIZE: u32 = 0x016;

/// The registers (ESIM's names \[C\]; classes \[R\]).
pub const REGS: [LatchReg; 11] = [
    reg(0x000, "RXMODEMDAR", Class::Rw),
    reg(0x002, "RXMODEMDBR", Class::Rw),
    reg(0x004, "RXMODEMSAR", Class::Rw),
    reg(0x006, "RXMODEMTSR", Class::Rw),
    reg(0x008, "RXMODEMCAR", Class::Rw),
    reg(0x00A, "RXMODEMCBR", Class::Rw),
    reg(0x00C, "RXMODEMCCR", Class::Rw),
    reg(0x00E, "RXMODEMCDR", Class::Rw),
    reg(0x010, "RXMODEMFDRA", Class::Rw),
    reg(0x012, "RXMODEMFDRB", Class::Rw),
    reg(0x014, "RXMODEMDSPSR", Class::Rw),
];

/// The block: of the pair {SCU, RxM}, matched by size, the half the DSP does not drive ([`crate::scu`]) \[D\].
pub const BLOCK: LatchBlock = LatchBlock {
    device: <Rxm as Device>::FIDELITY.device,
    base: BASE,
    size: SIZE,
    regs: &REGS,
};

/// The section's leaf (LLE mode only): the block's and its `lle` sub-section.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("rxm", "lle", crate::lle::LLE_STATE_VERSION);

/// RxM's DSP side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rxm {
    /// The named latches (the block's section, [`SECTION`]).
    pub latches: Latches,
}

impl Rxm {
    /// The block's latches for a node whose DSP agent is bus master `dsp`.
    #[must_use]
    pub fn new(dsp: MasterId) -> Rxm {
        Rxm {
            latches: Latches::new(&BLOCK, dsp),
        }
    }
}

impl Visit for Rxm {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.latches.visit(v);
    }
}

impl Device for Rxm {
    // latches only: no samples, word flags or interrupts
    const FIDELITY: Fidelity = Fidelity {
        device: "RxM",
        rung: Rung::L0,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.latches.read(a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.latches.write(a, value, fx);
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.latches.peek(off))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.latches.reset();
    }
}
