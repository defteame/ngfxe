// SPDX-License-Identifier: MPL-2.0

//! CCP, the PDA generation's camera port: the sensor's frames and lines in, at `0x0C3CA000` (`0x40` bytes) on TIKU's
//! die \[C:fw\].
//!
//! Fifteen 32-bit registers from `+0x00` are named \[C:fw: Nokia's register database, the TIKU EDGE device\]; the
//! firmware also uses a sixteenth, [`R3C`].
//!
//! In the firmware \[C:fw: the 6230's 05.50, the camera driver\], the port's start writes `BUSCLKENR`, `LNR`, `CLR` and
//! the eight codes, then reads `STATUSR` and read-modify-writes `STATUSMASKR`. The handlers read `STATUSR` and
//! `STATUSMASKR` and clear mask bits; `FIFODATAR` is read for the pixels. `CR` is not reached.
//!
//! The model covers the camera task's start: latches at the sixteen offsets, with `STATUSR` and `FIFODATAR` reading 0
//! as no sensor is behind the port \[S\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};

use crate::lanes::{lanes, merge, peek_lanes};

/// The block's base \[C:fw\].
pub const BASE: u32 = 0x0C3C_A000;
/// The block's window in bytes \[C:fw\].
pub const SPAN: u32 = 0x40;
/// Its registers: one a word.
pub const NREGS: usize = (SPAN >> 2) as usize;

/// `LNR`.
pub const LNR: u32 = 0x00;
/// `CLR`.
pub const CLR: u32 = 0x04;
/// `FSCMR`: the frame start code, its `M` register (the names' pair \[D\]).
pub const FSCMR: u32 = 0x08;
/// `FSCLR`: the frame start code, its `L` register.
pub const FSCLR: u32 = 0x0C;
/// `FECMR`: the frame end code, its `M` register (the names' pair \[D\]).
pub const FECMR: u32 = 0x10;
/// `FECLR`: the frame end code, its `L` register.
pub const FECLR: u32 = 0x14;
/// `LSCMR`: the line start code, its `M` register (the names' pair \[D\]).
pub const LSCMR: u32 = 0x18;
/// `LSCLR`: the line start code, its `L` register.
pub const LSCLR: u32 = 0x1C;
/// `LECMR`: the line end code, its `M` register (the names' pair \[D\]).
pub const LECMR: u32 = 0x20;
/// `LECLR`: the line end code, its `L` register.
pub const LECLR: u32 = 0x24;
/// `CR` (not reached).
pub const CR: u32 = 0x28;
/// `FIFODATAR`, read-only: the pixels.
pub const FIFODATAR: u32 = 0x2C;
/// `STATUSR`, read-only.
pub const STATUSR: u32 = 0x30;
/// `STATUSMASKR`.
pub const STATUSMASKR: u32 = 0x34;
/// `BUSCLKENR`: the camera bus's clock enable.
pub const BUSCLKENR: u32 = 0x38;
/// The register at `+0x3C`, named by its offset since Nokia's register database names none there. The firmware sets and
/// then clears its bit 0, each a read-modify-write \[C:fw\]: a strobe of something \[U\].
pub const R3C: u32 = 0x3C;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The block's section leaf (`tiku.ccp` on the node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("ccp", STATE_VERSION);

/// The camera port.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, Default, PartialEq, Eq)]
pub struct Ccp {
    /// Every register's latch, indexed `off >> 2` (`STATUSR` and `FIFODATAR` unused: they read 0).
    #[state]
    pub reg: [u32; NREGS],
    /// Writes per register, the model's count; a reset keeps them.
    #[state]
    pub n_wr: [u64; NREGS],
}

impl Ccp {
    /// The port: every latch 0.
    #[must_use]
    pub const fn new() -> Ccp {
        Ccp {
            reg: [0; NREGS],
            n_wr: [0; NREGS],
        }
    }

    /// The register at `off` (word-aligned) as read: its latch, 0 for `STATUSR` and `FIFODATAR`.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        let off = off & !3;
        if off == STATUSR || off == FIFODATAR || off >= SPAN {
            return 0;
        }
        self.reg[(off >> 2) as usize]
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes(self.value(a.off), a)
    }

    fn wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let i = ((a.off & !3) >> 2) as usize;
        if let (Some(r), Some(n)) = (self.reg.get(i).copied(), self.n_wr.get(i).copied()) {
            self.reg[i] = merge(r, a, v);
            self.n_wr[i] = n.wrapping_add(1);
        }
    }
}

regs! {
    /// The port's registers at their offsets.
    pub const REGS: RegTable<Ccp> = "PDA CCP" {
        0x00 LNR         L0 off rw(Ccp::rd, Ccp::wr);
        0x04 CLR         L0 off rw(Ccp::rd, Ccp::wr);
        0x08 FSCMR       L0 off rw(Ccp::rd, Ccp::wr);
        0x0C FSCLR       L0 off rw(Ccp::rd, Ccp::wr);
        0x10 FECMR       L0 off rw(Ccp::rd, Ccp::wr);
        0x14 FECLR       L0 off rw(Ccp::rd, Ccp::wr);
        0x18 LSCMR       L0 off rw(Ccp::rd, Ccp::wr);
        0x1C LSCLR       L0 off rw(Ccp::rd, Ccp::wr);
        0x20 LECMR       L0 off rw(Ccp::rd, Ccp::wr);
        0x24 LECLR       L0 off rw(Ccp::rd, Ccp::wr);
        0x28 CR          L0 off rw(Ccp::rd, Ccp::wr);
        0x2C FIFODATAR   L0 off r(Ccp::rd);
        0x30 STATUSR     L0 off r(Ccp::rd);
        0x34 STATUSMASKR L0 off rw(Ccp::rd, Ccp::wr);
        0x38 BUSCLKENR   L0 off rw(Ccp::rd, Ccp::wr);
        0x3C R3C         L0 off rw(Ccp::rd, Ccp::wr);
    }
}

impl Device for Ccp {
    const FIDELITY: Fidelity = Fidelity {
        device: "pda.ccp",
        rung: Rung::L0,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        REGS.write(self, a, value, fx);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(peek_lanes(self.value(off), off, w))
    }

    /// Every latch 0 \[S\]; the counters survive.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reg = [0; NREGS];
    }
}
