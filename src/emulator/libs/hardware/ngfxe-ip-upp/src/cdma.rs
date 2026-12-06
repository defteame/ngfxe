// SPDX-License-Identifier: MPL-2.0

//! The `0x06011000` block (`CDMA` in the node's table; DSP ports `0x8800`–`0x8E0F`), the largest on the chip. In LLE
//! mode it is named latches ([`crate::lle::Latches`]); its behaviour is not modelled.
//!
//! It is ESIM's `CDMA` by elimination \[D\], the weakest row of that assignment and contested (one reading finds the
//! window named by no source). The DSP's accesses agree \[C: 04.08; D: the agreement\]. Of the five registers its
//! reached code addresses, four carry a name in the ESIM block, and each access matches the list's class: writes to
//! `CDMACHANCTRLR` (`+0x100`), `CDMAVITERBIMASKR` (`+0x110`) and `CDMAVITRAMPAGER` (`+0x112`), and three reads of
//! `CDMAMAXSTATER` (`+0x10C`, read-only in the list). The fifth, `+0x200`, is a slot the list leaves unmodelled. The
//! linear sweep adds `+0x05E` (`CDMASRCTRLR`) and `+0x104` (`CDMARESTSTATER`), both storage in the list, and a write
//! to the read-only `+0x106` (`CDMATOTALNORMR`) that no path reaches.
//!
//! The group at `+0x100..+0x112` names a Viterbi decoder (channel control, zero and rest states, a total norm, symbol
//! errors, a CRC status, the maximum state, an identifier, a mask, a RAM page), whose interrupt the source enum names
//! (`HW_CDViterbiDecoderInt`, id 42) \[C: the names; S: that the DSP uses the block as its Viterbi accelerator\].
//! Names and offsets are ESIM's list (block `CDMA`) \[C\]. The list leaves `+0x114..+0x11C` and `+0x200` unmodelled;
//! those the DSP also reaches are declared by offset \[U\].
//!
//! The MCU never reaches the block \[C\]; in HLE mode it is a scratch block.

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Width};
use ngfxe_emu_state::{Visit, Visitor};

use crate::lle::{Class, LatchBlock, LatchReg, Latches, reg};

/// The block's first MCU byte \[C\] (the firmware's access-control table).
pub const BASE: u32 = 0x0601_1000;
/// Its window \[C\].
pub const SIZE: u32 = 0xC20;

/// The registers the DSP reaches, and the Viterbi group around them (ESIM's names \[C\] where it has them, the
/// `CDMA+0x...` rows named by no source \[U\]; classes \[R\]).
pub const REGS: [LatchReg; 17] = [
    reg(0x05E, "CDMASRCTRLR", Class::Rw),
    reg(0x100, "CDMACHANCTRLR", Class::Rw),
    reg(0x102, "CDMAZEROSTATER", Class::Rw),
    reg(0x104, "CDMARESTSTATER", Class::Rw),
    reg(0x106, "CDMATOTALNORMR", Class::Ro),
    reg(0x108, "CDMASYMERRORSR", Class::Ro),
    reg(0x10A, "CDMACRCSTATUSR", Class::Ro),
    reg(0x10C, "CDMAMAXSTATER", Class::Ro),
    reg(0x10E, "CDMAVITERBIIDR", Class::Rw),
    reg(0x110, "CDMAVITERBIMASKR", Class::Rw),
    reg(0x112, "CDMAVITRAMPAGER", Class::Rw),
    reg(0x114, "CDMA+0x114", Class::Rw),
    reg(0x116, "CDMA+0x116", Class::Rw),
    reg(0x118, "CDMA+0x118", Class::Rw),
    reg(0x11A, "CDMA+0x11A", Class::Rw),
    reg(0x11C, "CDMA+0x11C", Class::Rw),
    reg(0x200, "CDMA+0x200", Class::Rw),
];

/// The block: [`REGS`] in the window at [`BASE`].
pub const BLOCK: LatchBlock = LatchBlock {
    device: <Cdma as Device>::FIDELITY.device,
    base: BASE,
    size: SIZE,
    regs: &REGS,
};

/// The section leaf (LLE mode only): the block's `lle` sub-section.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("cdma", "lle", crate::lle::LLE_STATE_VERSION);

/// The `0x06011000` block's DSP side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cdma {
    /// The named latches (the block's section, [`SECTION`]).
    pub latches: Latches,
}

impl Cdma {
    /// The block's latches for a node whose DSP agent is bus master `dsp`.
    #[must_use]
    pub fn new(dsp: MasterId) -> Cdma {
        Cdma {
            latches: Latches::new(&BLOCK, dsp),
        }
    }
}

impl Visit for Cdma {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.latches.visit(v);
    }
}

impl Device for Cdma {
    // named latches: the Viterbi decoder's runs, results and interrupt are not modelled
    const FIDELITY: Fidelity = Fidelity {
        device: "CDMA",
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
