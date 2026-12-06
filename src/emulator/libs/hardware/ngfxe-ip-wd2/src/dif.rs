// SPDX-License-Identifier: MPL-2.0

//! DIF, the PDA generation's display port: the panel's parallel port, at `0x0C3CB000` (`0x0C` bytes) on TIKU's die
//! \[C:fw\].
//!
//! The three 32-bit registers are named \[C:fw: Nokia's register database\]; `FIFO` is write-only in one TIKU device
//! and read-write in the other.
//!
//! In the firmware \[C:fw: the 6230's 05.50, the display driver\], a transfer writes a set-up word into `INIT1` (bits
//! 14 up carry a length), then words into `FIFO`, and waits on `INIT2` bit 2 after every sixteen words and at the end.
//! The port's start writes `INIT2 ← 2`, then `INIT2 ← 1`. A read of the panel reads `FIFO` twice after its set-up. SDMA
//! feeds the same `FIFO` through the bus.
//!
//! The model hands each `FIFO` access to the panel inside the access ([`DifPorts`]), so `INIT2` bit 2, the FIFO
//! drained, always reads 1 \[D: the driver waits on that bit and nothing else; what writing it does is \[U\]\]. `INIT1`
//! and `INIT2` are latches.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};

use crate::lanes::{lanes, merge, peek_lanes};

/// The block's base \[C:fw\].
pub const BASE: u32 = 0x0C3C_B000;
/// The block's window in bytes \[C:fw\].
pub const SPAN: u32 = 0x0C;

/// `INIT1`: a transfer's set-up.
pub const INIT1: u32 = 0x00;
/// `INIT2`: control, and the drained bit.
pub const INIT2: u32 = 0x04;
/// `FIFO`: the panel's words.
pub const FIFO: u32 = 0x08;

/// `INIT2`'s bit the driver waits on: the FIFO drained.
pub const DRAINED: u32 = 1 << 2;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The block's section leaf (`tiku.dif` on the node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("dif", STATE_VERSION);

/// The panel behind the port. Every method runs inside the `FIFO` access that caused it.
pub trait DifPorts {
    /// A word written into the FIFO, with the transfer's set-up (`INIT1`).
    fn on_word(&mut self, init1: u32, word: u32, fx: &mut Effects);
    /// A word read from the FIFO: the panel's answer; `None` reads 0. `fx` is the access's context, which gives a
    /// starved read its fault value.
    fn read_word(&mut self, init1: u32, fx: &Effects) -> Option<u32>;
}

/// No panel: the words go nowhere, a read is 0.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NoPanel;

impl DifPorts for NoPanel {
    fn on_word(&mut self, _: u32, _: u32, _: &mut Effects) {}
    fn read_word(&mut self, _: u32, _: &Effects) -> Option<u32> {
        None
    }
}

/// What an access owes the panel once the table has returned.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
enum Owed {
    #[default]
    Nothing,
    /// A word written.
    Word(u32),
    /// A word read: the lanes of the access.
    Read,
}

/// The display port.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, Default, PartialEq, Eq)]
pub struct Dif {
    /// `INIT1`'s latch.
    #[state]
    pub init1: u32,
    /// `INIT2`'s latch.
    #[state]
    pub init2: u32,
    /// Words written into the FIFO.
    #[state]
    pub n_words: u64,
    /// Words read from it.
    #[state]
    pub n_reads: u64,
    /// Writes of the set-up registers, `INIT1` and `INIT2`, the model's count; a reset keeps them.
    #[state]
    pub n_wr: [u64; 2],
    /// What the access owes the panel.
    #[skip(transient)]
    owed: Owed,
}

impl Dif {
    /// The port: every latch 0.
    #[must_use]
    pub const fn new() -> Dif {
        Dif {
            init1: 0,
            init2: 0,
            n_words: 0,
            n_reads: 0,
            n_wr: [0; 2],
            owed: Owed::Nothing,
        }
    }

    /// `INIT2` as read: its latch, drained.
    #[must_use]
    const fn init2_read(&self) -> u32 {
        self.init2 | DRAINED
    }

    fn rd_init1(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes(self.init1, a)
    }

    fn wr_init1(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.n_wr[0] = self.n_wr[0].wrapping_add(1);
        self.init1 = merge(self.init1, a, v);
    }

    fn rd_init2(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes(self.init2_read(), a)
    }

    fn wr_init2(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.n_wr[1] = self.n_wr[1].wrapping_add(1);
        self.init2 = merge(self.init2, a, v);
    }

    fn rd_fifo(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_reads = self.n_reads.wrapping_add(1);
        self.owed = Owed::Read;
        0
    }

    fn wr_fifo(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.n_words = self.n_words.wrapping_add(1);
        self.owed = Owed::Word(merge(0, a, v));
    }

    /// A read with the panel wired: a `FIFO` read asks the panel, here, inside the access.
    pub fn read_with<P: DifPorts + ?Sized>(&mut self, a: &Access, fx: &mut Effects, ports: &mut P) -> u32 {
        self.owed = Owed::Nothing;
        let v = REGS.read(self, a, fx);
        match core::mem::take(&mut self.owed) {
            Owed::Read => lanes(ports.read_word(self.init1, fx).unwrap_or(0), a),
            _ => v,
        }
    }

    /// A write with the panel wired: a `FIFO` word reaches the panel here, inside the access.
    pub fn write_with<P: DifPorts + ?Sized>(&mut self, a: &Access, value: u32, fx: &mut Effects, ports: &mut P) {
        self.owed = Owed::Nothing;
        REGS.write(self, a, value, fx);
        if let Owed::Word(w) = core::mem::take(&mut self.owed) {
            ports.on_word(self.init1, w, fx);
        }
    }
}

regs! {
    /// The port's registers at their offsets in Nokia's register database.
    pub const REGS: RegTable<Dif> = "PDA DIF" {
        0x00 INIT1 L1 off rw(Dif::rd_init1, Dif::wr_init1);
        0x04 INIT2 L1 off rw(Dif::rd_init2, Dif::wr_init2);
        0x08 FIFO  L1 off rw(Dif::rd_fifo, Dif::wr_fifo);
    }
}

impl Device for Dif {
    const FIDELITY: Fidelity = Fidelity {
        device: "pda.dif",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The port alone ([`Dif::read_with`] with no panel).
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.read_with(a, fx, &mut NoPanel)
    }

    /// The port alone ([`Dif::write_with`] with no panel).
    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.write_with(a, value, fx, &mut NoPanel);
    }

    /// The latches; a `FIFO` read would ask the panel, so it answers `None`.
    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        let v = match off & !3 {
            INIT1 => self.init1,
            INIT2 => self.init2_read(),
            _ => return None,
        };
        Some(peek_lanes(v, off, w))
    }

    /// The latches to 0 \[S\]; the counters survive.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.init1 = 0;
        self.init2 = 0;
    }
}
