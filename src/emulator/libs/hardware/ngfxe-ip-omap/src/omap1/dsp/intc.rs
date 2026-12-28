// SPDX-License-Identifier: MPL-2.0

//! The DSP's second-level interrupt handler: the MPU's ([`Intc`]) with 16 sources and registers of 16 bits in another
//! order \[C:doc: SPRS197 table 3-58; the text SPRU757 §4.1, the same handler of the next chip\]. Of its two outputs
//! only the FIQ reaches the DSP, at its interrupt 3 \[C:doc: SPRS197 table 3-74\]: a source routed to the IRQ is never
//! heard.

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};

use super::super::intc::{CONTROL, FIQ, ILR0, ISR, ITR, Intc, MIR, SIR_FIQ, SIR_IRQ};

/// The sources it has.
pub const SOURCES: u32 = 16;

/// The section's leaf: the MPU's handlers' section, one copy more.
pub use super::super::intc::SECTION;

/// The handler.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DspIntc {
    /// The handler behind the registers; its sources past the 16th stay quiet.
    pub handler: Intc,
}

/// The register of [`Intc`] at the handler's offset `off`.
const fn place(off: u32) -> Option<u32> {
    // every register is on an even word
    if off & 2 != 0 {
        return None;
    }
    match off / 4 {
        0 => Some(ITR),
        1 => Some(MIR),
        2 => Some(SIR_IRQ),
        3 => Some(SIR_FIQ),
        4 => Some(CONTROL),
        5 => Some(ISR),
        n if n < 6 + SOURCES => Some(ILR0 + 4 * (n - 6)),
        _ => None,
    }
}

impl DspIntc {
    /// The handler at its reset, every line idle.
    #[must_use]
    pub const fn new() -> DspIntc {
        DspIntc { handler: Intc::new() }
    }

    /// Its output at the DSP's interrupt 3.
    #[must_use]
    pub const fn out(&self) -> bool {
        self.handler.out(FIQ)
    }

    /// The handler at its reset; its lines stay as they are driven.
    pub fn reset_all(&mut self, cx: &mut Ctx) {
        self.handler.reset(ResetKind::Block, cx);
    }

    /// Source `n`'s line goes active, or idle.
    pub fn drive(&mut self, n: u32, active: bool) {
        if n < SOURCES {
            self.handler.drive(n, active);
        }
    }
}

impl Device for DspIntc {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.dsp.intc`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.dsp.intc",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        match place(a.off) {
            Some(off) => Device::read(&mut self.handler, &Access { off, ..*a }, fx) & 0xFFFF,
            None => {
                fx.count_unknown(false);
                0
            }
        }
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        match place(a.off) {
            Some(off) => Device::write(&mut self.handler, &Access { off, ..*a }, v, fx),
            None => fx.count_unknown(true),
        }
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        place(off).map_or(Some(0), |o| self.handler.peek(o, w).map(|v| v & 0xFFFF))
    }

    fn reset(&mut self, kind: ResetKind, cx: &mut Ctx) {
        self.handler.reset(kind, cx);
    }
}
