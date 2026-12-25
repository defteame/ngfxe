// SPDX-License-Identifier: MPL-2.0

//! MMC001, the PDA generation's card port, at `0x0C3C8000` (`0x28` bytes) on TIKU's die \[C:fw\].
//!
//! The ten 32-bit registers are named \[C:fw: Nokia's register database, both TIKU devices\]. The firmware \[C:fw: the
//! 6230's 05.50, the card driver\] reaches all but `ID` and `DATA` at start-up, when the file system's mount probes the
//! card \[C:run\]. A command writes its index to `COMMAND` and its argument to `ARGUMENT`, then sets `CONTROL` bit 0
//! and waits for it to fall. The response's end is an interrupt, after which the driver reads `STATUS`; any bit of
//! `0x6E3` is an error.
//!
//! Alone, the model is an empty slot whose registers keep what is written, as TIKU's node has it. [`CONTROL_START`] falls as
//! it is written, and no card answers: `STATUS` says so ([`STATUS_NO_RESPONSE`]) and the two interrupts ([`MmcNets`]) are
//! raised at once \[S: no timing, and no difference for a command that has no response\]. [`run::Run`] carries commands and
//! data in their time: TIKU's node has it with a card in, WD2's always.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, NetId, ResetKind, Width};

use crate::lanes::{lanes, merge, peek_lanes};

pub mod run;

/// The block's base \[C:fw\].
pub const BASE: u32 = 0x0C3C_8000;
/// The block's window in bytes \[C:fw\].
pub const SPAN: u32 = 0x28;
/// Its registers: one a word.
pub const NREGS: usize = (SPAN >> 2) as usize;

/// `ID`.
pub const ID: u32 = 0x00;
/// `CONTROL`.
pub const CONTROL: u32 = 0x04;
/// `CONTROL` bit 0: starts a command; the driver waits for it to fall \[C:fw\].
pub const CONTROL_START: u32 = 1;
/// The `STATUS` an empty slot answers a command with: bit 6, no response in time ([`run::STATUS_RESPONSE_TIMEOUT`]).
pub const STATUS_NO_RESPONSE: u32 = run::STATUS_RESPONSE_TIMEOUT;
/// `DATABLOCKSIZE`.
pub const DATABLOCKSIZE: u32 = 0x08;
/// `BUSYTIMEOUT`.
pub const BUSYTIMEOUT: u32 = 0x0C;
/// `DATATIMEOUT`.
pub const DATATIMEOUT: u32 = 0x10;
/// `RESPONSETIMEOUT`.
pub const RESPONSETIMEOUT: u32 = 0x14;
/// `STATUS`.
pub const STATUS: u32 = 0x18;
/// `COMMAND`.
pub const COMMAND: u32 = 0x1C;
/// `ARGUMENT`.
pub const ARGUMENT: u32 = 0x20;
/// `DATA`.
pub const DATA: u32 = 0x24;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The block's section leaf (`tiku.mmc` on the node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mmc", STATE_VERSION);

/// The nets the port's command raises (the node's wiring).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct MmcNets {
    /// The command's response is over.
    pub response: Option<NetId>,
    /// Its data phase is over.
    pub data: Option<NetId>,
    /// A word of the response is in `ARGUMENT`: only a card's answer raises it.
    pub word: Option<NetId>,
}

/// The card port, a store.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, Default, PartialEq, Eq)]
pub struct Mmc {
    /// What its commands raise (wiring).
    #[skip(wiring)]
    pub nets: MmcNets,
    /// Every register's latch, indexed `off >> 2`.
    #[state]
    pub reg: [u32; NREGS],
    /// Writes per register, the model's count; a reset keeps them.
    #[state]
    pub n_wr: [u64; NREGS],
}

impl Mmc {
    /// The port: every latch 0.
    #[must_use]
    pub const fn new() -> Mmc {
        Mmc {
            nets: MmcNets {
                response: None,
                data: None,
                word: None,
            },
            reg: [0; NREGS],
            n_wr: [0; NREGS],
        }
    }

    /// The register at `off` (word-aligned): its latch.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        let off = off & !3;
        if off >= SPAN {
            return 0;
        }
        self.reg[(off >> 2) as usize]
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes(self.value(a.off), a)
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        let i = ((a.off & !3) >> 2) as usize;
        if let (Some(r), Some(n)) = (self.reg.get(i).copied(), self.n_wr.get(i).copied()) {
            self.reg[i] = merge(r, a, v);
            self.n_wr[i] = n.wrapping_add(1);
            if i == (CONTROL >> 2) as usize && self.reg[i] & CONTROL_START != 0 {
                self.reg[i] &= !CONTROL_START;
                self.reg[(STATUS >> 2) as usize] = STATUS_NO_RESPONSE;
                for net in [self.nets.data, self.nets.response].into_iter().flatten() {
                    fx.raise(net);
                }
            }
        }
    }
}

regs! {
    /// The port's registers at their offsets in Nokia's register database.
    pub const REGS: RegTable<Mmc> = "PDA MMC001" {
        0x00 ID              L0 off rw(Mmc::rd, Mmc::wr);
        0x04 CONTROL         L0 off rw(Mmc::rd, Mmc::wr);
        0x08 DATABLOCKSIZE   L0 off rw(Mmc::rd, Mmc::wr);
        0x0C BUSYTIMEOUT     L0 off rw(Mmc::rd, Mmc::wr);
        0x10 DATATIMEOUT     L0 off rw(Mmc::rd, Mmc::wr);
        0x14 RESPONSETIMEOUT L0 off rw(Mmc::rd, Mmc::wr);
        0x18 STATUS          L0 off rw(Mmc::rd, Mmc::wr);
        0x1C COMMAND         L0 off rw(Mmc::rd, Mmc::wr);
        0x20 ARGUMENT        L0 off rw(Mmc::rd, Mmc::wr);
        0x24 DATA            L0 off rw(Mmc::rd, Mmc::wr);
    }
}

impl Device for Mmc {
    const FIDELITY: Fidelity = Fidelity {
        device: "pda.mmc",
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
