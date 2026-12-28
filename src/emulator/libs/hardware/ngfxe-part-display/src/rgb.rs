// SPDX-License-Identifier: MPL-2.0

//! A panel with no picture RAM, by the port that commands it ([`RgbPanel`]): its pixels come on the lines of a display
//! controller, which reads them from the system's memory frame after frame, and a serial port of nine bits a word
//! switches the panel and tells its state.
//!
//! The 9500's inner display is one, its lines on the application engine's LCD controller and its port on the
//! MicroWire \[C:fw\]. The commands and answers are the MIPI DCS set's \[R\], as far as that phone's driver sends them
//! \[C:fw: 05.22's `VideoDriver.dll`\]:
//!
//! - `SLPIN`/`SLPOUT` and `DISPOFF`/`DISPON`; `NORON`, the mode the panel is in anyhow;
//! - `GAMSET`: the gamma curve, a bit a curve; the driver chooses the contrast by it (`0x500566EC`). It is stored and
//!   shown in the status, and changes no pixel;
//! - `RDDST`: an empty clock, then the status, 32 bits, the highest first. The driver takes the display as working where
//!   it is on and its curve is the one asked for (`0x5005752C`), else starts it again, and after the second time leaves
//!   it off (`0x500575DC`);
//! - `RDDID`: an empty clock, then the three id bytes. The driver compares them with nothing and asks again at each
//!   start while they are 0 (`0x50056EF0`);
//! - `RDRED`, `RDGREEN` and `RDBLUE`: eight bits, that colour of the picture's first pixel in as many bits as the
//!   interface has for it, five, six and five: the driver's self-test fills the picture with `0xAAAA`, then `0x5555`,
//!   and wants `15 15 0A`, then `0A 2A 15` (`0x500569EC`).
//!
//! Any other command is unknown: counted, its operands absorbed. A node shows the picture while the panel is lit
//! ([`RgbPanel::lit`]).

use ngfxe_emu_core::{Fidelity, Rung};

use crate::dcs16::{op, status};

/// One panel of this kind.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RgbPanelDesc {
    /// Its catalogue name.
    pub name: &'static str,
    /// What `RDDID` answers after its empty clock: ID1, ID2, ID3.
    pub id: [u8; 3],
}

/// The panels of this kind.
pub static RGB_PANELS: [RgbPanelDesc; 1] = [
    // The 9500's inner display module 4850839, a 640 x 200 transflective active matrix. Its controller is named
    // nowhere and its id is not read: zero [S].
    RgbPanelDesc {
        name: "4850839",
        id: [0; 3],
    },
];

/// The panel of this kind called `name`.
#[must_use]
pub fn rgb_panel_by_name(name: &str) -> Option<&'static RgbPanelDesc> {
    RGB_PANELS.iter().find(|p| p.name == name)
}

/// `RDRED`: the red of the picture's first pixel.
pub const RDRED: u8 = 0x06;
/// `RDGREEN`: its green.
pub const RDGREEN: u8 = 0x07;
/// `RDBLUE`: its blue.
pub const RDBLUE: u8 = 0x08;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The panel's section leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lcd.rgb", STATE_VERSION);

/// The panel behind its port.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "p->")]
pub struct RgbPanel {
    /// The panel (wiring: the board's).
    #[skip(wiring)]
    panel: &'static RgbPanelDesc,
    /// Changes with whatever the port or the reset line does to the glass.
    #[state]
    pub generation: u64,
    /// The current command's opcode; its operands before the first are the reset's, 0.
    #[state]
    pub cur_op: u8,
    /// The next operand's index.
    #[state]
    pub param_ix: u16,
    /// The bits of the answer that have not gone out, the next one the highest; past the answer's end 0 \[S\].
    #[state]
    pub answer: u64,
    /// Out of sleep.
    #[state]
    pub sleep_out: bool,
    /// The display is on.
    #[state]
    pub display_on: bool,
    /// The gamma curve, 0 to 3.
    #[state]
    pub curve: u8,
    /// The board's reset line, active low.
    #[state]
    pub reset_pin: bool,
    /// Command words.
    #[state]
    pub n_cmds: u64,
    /// Commands that are none of the above.
    #[state]
    pub n_unknown_cmds: u64,
}

impl RgbPanel {
    /// The port's fidelity: its known-limitations row (`ngfxe-part-display::lcd.rgb`).
    pub const FIDELITY: Fidelity = Fidelity {
        device: "lcd.rgb",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The panel at power-on, its reset line released.
    #[must_use]
    pub const fn new(panel: &'static RgbPanelDesc) -> RgbPanel {
        RgbPanel {
            panel,
            generation: 0,
            cur_op: op::NOP,
            param_ix: 0,
            answer: 0,
            sleep_out: false,
            display_on: false,
            curve: 0,
            reset_pin: true,
            n_cmds: 0,
            n_unknown_cmds: 0,
        }
    }

    /// The panel's name and id.
    #[must_use]
    pub const fn panel(&self) -> &'static RgbPanelDesc {
        self.panel
    }

    /// The board's reset line, active low: held low the panel is dark and hears nothing, and starts anew once it rises.
    pub fn reset_pin(&mut self, high: bool) {
        if self.reset_pin == high {
            return;
        }
        *self = RgbPanel {
            generation: self.generation.wrapping_add(1),
            reset_pin: high,
            n_cmds: self.n_cmds,
            n_unknown_cmds: self.n_unknown_cmds,
            ..RgbPanel::new(self.panel)
        };
    }

    /// Whether the glass shows the picture on the panel's lines.
    #[must_use]
    pub const fn lit(&self) -> bool {
        self.reset_pin && self.sleep_out && self.display_on
    }

    /// `RDDST`'s 32 bits, by the DCS-class controllers' layout ([`status`]): what the port sets, normal mode, and the
    /// booster on out of sleep \[S\]. `COLMOD`'s format and the other bits read 0 \[S\].
    #[must_use]
    pub fn status(&self) -> u32 {
        let on = |is: bool, bits: u32| if is { bits } else { 0 };
        on(self.sleep_out, status::BSTON | status::SLPOUT)
            | status::NORON
            | on(self.display_on, status::DISON)
            | u32::from(self.curve) << status::GCS_SHIFT
    }

    /// One word of nine bits: `dc_data` false is a command, true an operand. `first` is the picture's first pixel now,
    /// RGB565, which three of the reads tell. A command ends the answer of the one before.
    pub fn write(&mut self, dc_data: bool, byte: u8, first: u16) {
        if !self.reset_pin {
            return;
        }
        if dc_data {
            // an operand that names no curve changes none [R: MIPI DCS]
            if self.cur_op == op::GAMSET && self.param_ix == 0 && matches!(byte, 1 | 2 | 4 | 8) {
                self.curve = byte.trailing_zeros() as u8;
            }
            self.param_ix = self.param_ix.saturating_add(1);
            return;
        }
        self.n_cmds = self.n_cmds.wrapping_add(1);
        self.cur_op = byte;
        self.param_ix = 0;
        let [id1, id2, id3] = self.panel.id;
        self.answer = match byte {
            op::RDDST => u64::from(self.status()) << 31,
            op::RDDID => u64::from(u32::from_be_bytes([0, id1, id2, id3])) << 39,
            RDRED => u64::from(first >> 11) << 56,
            RDGREEN => u64::from(first >> 5 & 0x3F) << 56,
            RDBLUE => u64::from(first & 0x1F) << 56,
            _ => 0,
        };
        match byte {
            op::SLPIN => self.set_glass(|p| p.sleep_out = false),
            op::SLPOUT => self.set_glass(|p| p.sleep_out = true),
            op::DISPOFF => self.set_glass(|p| p.display_on = false),
            op::DISPON => self.set_glass(|p| p.display_on = true),
            op::RDDST | op::RDDID | RDRED | RDGREEN | RDBLUE | op::NORON | op::GAMSET => {}
            _ => self.n_unknown_cmds = self.n_unknown_cmds.wrapping_add(1),
        }
    }

    fn set_glass(&mut self, f: impl FnOnce(&mut RgbPanel)) {
        f(self);
        self.generation = self.generation.wrapping_add(1);
    }

    /// The next `bits` bits of the answer, up to 16, the last in bit 0.
    pub fn read(&mut self, bits: u8) -> u16 {
        let n = u32::from(bits.min(16));
        let v = (self.answer >> 48) >> (16 - n);
        self.answer <<= n;
        v as u16
    }
}
