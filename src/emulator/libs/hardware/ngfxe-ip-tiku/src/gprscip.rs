// SPDX-License-Identifier: MPL-2.0

//! GPRSCIP, the GPRS cipher block, 32-bit, at `0x0C3CD000` (`0x20` bytes) on TIKU's die \[C:fw\].
//!
//! The registers are eight words with the names of Nokia's register tool, device "TikuEdge v1.1" \[C:fw\]; the tool
//! lists `IDR`, `SR`, `BDR` and `LDR` read-only ([`REGS`]).
//!
//! The driver \[C:fw: the 6230's 05.50, its one driver\] refuses to start while `SR` bit 0 is set. It writes `CR` (2),
//! the 64-bit key into `KR1` and `KR2`, `MKR`, then `CR` 1, a direction (`0x10` or `0x20`), a mode (`0x40` or `0x80`)
//! and 4. For each word of data it waits for `SR` bit 0 clear (a million polls, then it fails) and XORs the data with
//! `LDR`. It ends with `CR` 8 and 2. Around the run it writes `0x80` to the 2G body's CTSI at `+0x36` and `+0x34`.
//!
//! The model is a store: the four read-write words keep what is written, and the read-only words read 0 \[S\]. So `SR`
//! is never busy and `LDR` holds no keystream: data passes unchanged. The emulated network never asks the driver to
//! cipher; its known-limitations row (`ngfxe-ip-tiku::gprscip`) says what a ciphering network would show. The reset
//! values are 0 \[U\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

/// The block's base on TIKU's die \[C:fw\].
pub const BASE: u32 = 0x0C3C_D000;
/// Its window \[C:fw\].
pub const SIZE: u32 = 0x20;
/// Its words.
pub const WORDS: usize = (SIZE / 4) as usize;
/// `CR`'s offset: the control.
pub const CR: u32 = 0x04;
/// `SR`'s offset: the status, bit 0 busy.
pub const SR: u32 = 0x08;
/// `MKR`'s offset.
pub const MKR: u32 = 0x0C;
/// `KR1`'s offset: the key's first word.
pub const KR1: u32 = 0x10;
/// `KR2`'s offset: its second.
pub const KR2: u32 = 0x14;
/// `LDR`'s offset: the keystream word the driver XORs data with.
pub const LDR: u32 = 0x1C;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`tiku.gprscip` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("gprscip", STATE_VERSION);

/// GPRSCIP. Its fields are its section's, in order.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Gprscip {
    /// Every word, by its offset / 4; the read-only words stay 0.
    #[state]
    pub words: [u32; WORDS],
    /// Writes to `CR`: the driver's steps.
    #[state]
    pub n_cr: u64,
}

impl Default for Gprscip {
    fn default() -> Self {
        Gprscip::new()
    }
}

impl Gprscip {
    /// The block at its reset.
    #[must_use]
    pub const fn new() -> Gprscip {
        Gprscip {
            words: [0; WORDS],
            n_cr: 0,
        }
    }

    /// The word at `off`; 0 outside the window.
    #[must_use]
    pub const fn word(&self, off: u32) -> u32 {
        if off < SIZE { self.words[(off / 4) as usize] } else { 0 }
    }

    /// The reset: every word 0, the count kept.
    pub fn reset_state(&mut self) {
        self.words = [0; WORDS];
    }

    fn word_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.word(a.off)
    }

    fn word_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        if a.off == CR {
            self.n_cr = self.n_cr.wrapping_add(1);
        }
        if let Some(w) = self.words.get_mut((a.off / 4) as usize) {
            *w = v;
        }
    }
}

regs! {
    /// GPRSCIP's table, in the register tool's names and access.
    pub const REGS: RegTable<Gprscip> = "GPRSCIP" {
        0x00 IDR L0 off r(Gprscip::word_rd);
        0x04 CR  L0 off rw(Gprscip::word_rd, Gprscip::word_wr);
        0x08 SR  L0 off r(Gprscip::word_rd);
        0x0C MKR L0 off rw(Gprscip::word_rd, Gprscip::word_wr);
        0x10 KR1 L0 off rw(Gprscip::word_rd, Gprscip::word_wr);
        0x14 KR2 L0 off rw(Gprscip::word_rd, Gprscip::word_wr);
        0x18 BDR L0 off r(Gprscip::word_rd);
        0x1C LDR L0 off r(Gprscip::word_rd);
    }
}

impl Device for Gprscip {
    const FIDELITY: Fidelity = Fidelity {
        device: "gprscip",
        rung: Rung::L0,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// Side-effect free: a word; 0 outside the window.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.word(off))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
