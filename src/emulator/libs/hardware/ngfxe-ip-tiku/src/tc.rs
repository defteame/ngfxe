// SPDX-License-Identifier: MPL-2.0

//! TC, the memory (traffic) controller at `0x08000000` (`0x60` bytes) on TIKU's die: the SDRAM's and the flash's
//! configuration words \[C:fw\]. It is in the block tables of the builds to 04.44, and its code is still in 05.50's.
//!
//! The register names are Nokia's register tool's, device "Tiku v1.1" ("TikuEdge v1.1" has no group for it) \[C:fw\]:
//! 21 words ([`REGS`]). Among them are the frame registers (`Frame_read_ptr` read-only), the flash-to-SDRAM copy
//! engine's words (`SCR_stop` to `SCR_start`) and the LCD controller's (`LCD_ctrl` to `LCD_Timing_2`).
//!
//! The software \[C:fw: the 6230's 05.50\] read-modify-writes `FLASH_config_0`/`1` bits 20–21 under the IRQ
//! controller's critical section, and `SDRAM_cfg` with `0x140` or'd in. The clock switch saves `TC_ctrl` and
//! `SDRAM_cfg`, changes them and restores them. The display port's start (`0x0AE694`–`0x0AE69E`) writes `0x80` to
//! `LCD_ctrl` and `0x00900000` to `LCD_Timing_2` on every power-up.
//!
//! The model is a store: every word keeps what is written (reset values 0 \[U\]). What `LCD_ctrl`'s `0x80` does is
//! \[U\]: the register tool names no bit of it, and the panel is driven through the display port.
//!
//! No driver of 05.50 starts the flash-to-SDRAM copy engine, so a non-zero write of `SCR_start`, taken as its start
//! \[S: its name; the register tool names no bit\], is refused: not kept, counted, and reported on stderr the first
//! time.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Stream, Width};
use ngfxe_emu_state::Visit;

/// The block's base on TIKU's die \[C:fw\].
pub const BASE: u32 = 0x0800_0000;
/// Its window \[C:fw\].
pub const SIZE: u32 = 0x60;
/// Its words.
pub const WORDS: usize = (SIZE / 4) as usize;
/// `SCR_start`'s offset: the copy engine's start.
pub const SCR_START: u32 = 0x3C;
/// `LCD_ctrl`'s offset: the LCD controller's, a store.
pub const LCD_CTRL: u32 = 0x40;
/// `LCD_Timing_2`'s offset.
pub const LCD_TIMING_2: u32 = 0x58;

/// The block. Its fields are its section's, in order.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "t->")]
pub struct Tc {
    /// Every word, by its offset / 4.
    #[state]
    pub words: [u32; WORDS],
    /// Writes of `SCR_start` refused.
    #[state]
    pub n_refused: u64,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`tiku.tc` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("tc", STATE_VERSION);

impl Default for Tc {
    fn default() -> Self {
        Tc::new()
    }
}

impl Tc {
    /// The block at its reset.
    #[must_use]
    pub const fn new() -> Tc {
        Tc {
            words: [0; WORDS],
            n_refused: 0,
        }
    }

    /// The word at `off`.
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
        if let Some(w) = self.words.get_mut((a.off / 4) as usize) {
            *w = v;
        }
    }

    /// `SCR_start`: a 0 kept, anything else refused.
    fn start_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if v == 0 {
            self.word_wr(a, fx, v);
            return;
        }
        if self.n_refused == 0 {
            fx.print(
                Stream::Stderr,
                format_args!(
                    "TC  the flash-to-SDRAM copy engine is not modelled: a write of 0x{v:08X} at +0x{:02X} refused",
                    a.off
                ),
            );
        }
        self.n_refused = self.n_refused.wrapping_add(1);
    }
}

regs! {
    /// TC's table, in the register tool's names.
    pub const REGS: RegTable<Tc> = "TC" {
        0x0000 "TC_ctrl"          L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0004 "SDRAM_cfg"        L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0008 "SDRAM_mode"       L0 off rw(Tc::word_rd, Tc::word_wr);
        0x000C "dummy"            L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0010 "FLASH_config_0"   L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0014 "FLASH_config_1"   L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0018 "FLASH_config_2"   L0 off rw(Tc::word_rd, Tc::word_wr);
        0x001C "FLASH_config_3"   L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0020 "Frame_start_addr" L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0024 "Frame_end_addr"   L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0028 "Frame_read_ptr"   L0 off r(Tc::word_rd);
        0x002C "SCR_stop"         L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0030 "SDRAM_start_addr" L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0034 "FLASH_start_addr" L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0038 "Transfer_size"    L0 off rw(Tc::word_rd, Tc::word_wr);
        0x003C "SCR_start"        L0 off rw(Tc::word_rd, Tc::start_wr);
        0x0040 "LCD_ctrl"         L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0044 "LCD_status"       L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0050 "LCD_Timing_0"     L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0054 "LCD_Timing_1"     L0 off rw(Tc::word_rd, Tc::word_wr);
        0x0058 "LCD_Timing_2"     L0 off rw(Tc::word_rd, Tc::word_wr);
    }
}

impl Device for Tc {
    const FIDELITY: Fidelity = Fidelity {
        device: "tc",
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
