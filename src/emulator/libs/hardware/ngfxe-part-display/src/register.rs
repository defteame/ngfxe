// SPDX-License-Identifier: MPL-2.0

//! A panel with no picture RAM whose port takes a register and its value in one word of sixteen bits
//! ([`RegisterPanel`]). Its pixels come on the lines of a display controller, as those of [`crate::rgb`]'s kind do.
//!
//! The 7710's display is one, its lines on the application engine's LCD controller and its port on the MicroWire
//! \[C:fw\]. The register is the word's high byte. A read is a word with the register's number, then sixteen bits the
//! other way \[C:fw: the phone's loader 17.0.0, `0x13B12770`\]. Its registers, as far as the loader and the driver use
//! them \[C:fw: the loader; `Videodriver.dll`, 4.10.0\]:
//!
//! | Register | What a write or a read does |
//! |---|---|
//! | [`SLEEP`], [`WAKE`] | the last word of the driver's stop; the first of its start, 45 ms before all others |
//! | [`OFF`], [`FULL`], [`PARTIAL`] | nothing shown; the picture on the lines; a small picture of the panel's own |
//! | [`STATUS`] | reads [`IN_FULL`] or [`IN_PARTIAL`] once the panel shows that: the driver takes anything else for a fault, turns the panel off and pulses its reset line |
//! | [`ID`] | reads the panel's id, by which the driver chooses the values of `0x30` and `0x31`, others for an id it doesn't know |
//! | [`TEST`] | reads [`TEST_WORD`]: the driver's self-test |
//! | `0x0C`, `0x30`, `0x31`, `0x34` to `0x37`, `0x75` | set levels nothing here shows |
//! | `0x49` to `0x4B`, `0x90` to `0x9F` | the small picture: its row, its last and its first word, and four pixels a word |
//!
//! After a reset the panel is awake and shows nothing \[D: the loader lights it with no word to [`WAKE`]\]. It shows what
//! it is told at once \[S: the driver waits 66 ms to 100 ms before it looks\]. The small picture is not kept: while it
//! would show, the glass is black. Any other register is counted as unknown, and reads 0.

use ngfxe_emu_core::{Fidelity, Rung};

/// One panel of this kind.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RegisterPanelDesc {
    /// Its catalogue name.
    pub name: &'static str,
    /// What [`ID`] reads.
    pub id: u8,
}

/// The panels of this kind.
pub static REGISTER_PANELS: [RegisterPanelDesc; 1] = [
    // The 7710's display module 4850371, 640 x 320. Its controller is named nowhere and its id is not known: zero, which
    // the phone's software takes as one it has no values of its own for [S].
    RegisterPanelDesc { name: "4850371", id: 0 },
];

/// The panel of this kind called `name`.
#[must_use]
pub fn register_panel_by_name(name: &str) -> Option<&'static RegisterPanelDesc> {
    REGISTER_PANELS.iter().find(|p| p.name == name)
}

/// Puts the panel to sleep.
pub const SLEEP: u8 = 0x08;
/// Wakes it.
pub const WAKE: u8 = 0x09;
/// The status, read.
pub const STATUS: u8 = 0x0A;
/// The self-test's word, read.
pub const TEST: u8 = 0x0D;
/// Shows nothing.
pub const OFF: u8 = 0x0E;
/// The panel's id, read.
pub const ID: u8 = 0x12;
/// Shows the picture on the panel's lines.
pub const FULL: u8 = 0x61;
/// Shows the panel's own small picture.
pub const PARTIAL: u8 = 0x62;

/// [`STATUS`] while the picture on the lines shows.
pub const IN_FULL: u16 = 1 << 6;
/// While the small picture does.
pub const IN_PARTIAL: u16 = 1 << 5;
/// What [`TEST`] reads.
pub const TEST_WORD: u16 = 0xAAA5;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The panel's section leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lcd.register", STATE_VERSION);

/// The panel behind its port.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "p->")]
pub struct RegisterPanel {
    /// The panel (wiring: the board's).
    #[skip(wiring)]
    panel: &'static RegisterPanelDesc,
    /// Changes with whatever the port or the reset line does to the glass.
    #[state]
    pub generation: u64,
    /// The last word's register, which a read tells.
    #[state]
    pub register: u8,
    /// Asleep.
    #[state]
    pub asleep: bool,
    /// The last of [`OFF`], [`FULL`] and [`PARTIAL`].
    #[state]
    pub shows: u8,
    /// The board's reset line, active low.
    #[state]
    pub reset_pin: bool,
    /// Words written.
    #[state]
    pub n_words: u64,
    /// Those to a register that is none of the above.
    #[state]
    pub n_unknown: u64,
}

impl RegisterPanel {
    /// The port's fidelity: its known-limitations row (`ngfxe-part-display::lcd.register`).
    pub const FIDELITY: Fidelity = Fidelity {
        device: "lcd.register",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The panel at power-on, its reset line released.
    #[must_use]
    pub const fn new(panel: &'static RegisterPanelDesc) -> RegisterPanel {
        RegisterPanel {
            panel,
            generation: 0,
            register: 0,
            asleep: false,
            shows: OFF,
            reset_pin: true,
            n_words: 0,
            n_unknown: 0,
        }
    }

    /// The board's reset line, active low: held low the panel is dark and hears nothing, and starts anew once it rises.
    pub fn reset_pin(&mut self, high: bool) {
        if self.reset_pin == high {
            return;
        }
        *self = RegisterPanel {
            generation: self.generation.wrapping_add(1),
            reset_pin: high,
            n_words: self.n_words,
            n_unknown: self.n_unknown,
            ..RegisterPanel::new(self.panel)
        };
    }

    /// Whether the glass shows the picture on the panel's lines.
    #[must_use]
    pub const fn lit(&self) -> bool {
        self.reset_pin && !self.asleep && self.shows == FULL
    }

    /// A word: a register and its value.
    pub fn write(&mut self, word: u16) {
        if !self.reset_pin {
            return;
        }
        self.n_words = self.n_words.wrapping_add(1);
        let [register, _] = word.to_be_bytes();
        self.register = register;
        let was = (self.asleep, self.shows);
        match register {
            SLEEP | WAKE => self.asleep = register == SLEEP,
            OFF | FULL | PARTIAL => self.shows = register,
            STATUS | TEST | ID | 0x0C | 0x30 | 0x31 | 0x34..=0x37 | 0x49..=0x4B | 0x75 | 0x90..=0x9F => {}
            _ => self.n_unknown = self.n_unknown.wrapping_add(1),
        }
        if was != (self.asleep, self.shows) {
            self.generation = self.generation.wrapping_add(1);
        }
    }

    /// What [`STATUS`] reads.
    const fn status(&self) -> u16 {
        match self.shows {
            FULL if !self.asleep => IN_FULL,
            PARTIAL if !self.asleep => IN_PARTIAL,
            _ => 0,
        }
    }

    /// The highest `bits` bits, up to 16, of the last word's register; 0 in its reset.
    #[must_use]
    pub fn read(&self, bits: u8) -> u16 {
        let v = match self.register {
            _ if !self.reset_pin => 0,
            STATUS => self.status(),
            TEST => TEST_WORD,
            ID => u16::from(self.panel.id),
            _ => 0,
        };
        (u32::from(v) >> (16 - u32::from(bits.min(16)))) as u16
    }
}
