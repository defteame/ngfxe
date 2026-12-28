// SPDX-License-Identifier: MPL-2.0

//! TI's TSC2046, the controller of a resistive touch screen of four wires: a 12-bit converter whose drivers put its
//! reference across one plate of the screen while it measures the other \[C:doc: SBAS265G\].
//!
//! **A transfer** is a control byte out and the result back ([`TouchController::transfer`]). The byte is a start bit,
//! three bits of channel, [`EIGHT_BITS`], one that measures against ground, which gives the same here \[S\], and two of
//! power-down \[C:doc: tables 1 to 5\]. The result comes highest bit first, from the first clock after the byte, and
//! what is clocked past it is 0 \[C:fw: the 7710's `exyin.dll`, 4.10.0: eight bits out and twelve in, an untouched
//! screen's 8-bit result read as `0xFF0` and the positions scaled as twelve bits; the clock the data sheet's figure 9
//! has between the two isn't seen\].
//!
//! **What it measures**, each against the reference across the driven plate:
//!
//! | Channel | Result |
//! |---|---|
//! | [`X`], [`Y`] | how far across the film and how far down the contact is, as the board's [`Film`] places it |
//! | [`Z1`], [`Z2`] | the voltages on the two sides of the contact; with none, nothing and the full scale |
//!
//! For the voltages the reference stands across a chain: a part of the Y plate, the contact, a part of the X plate. The
//! data sheet takes the contact's resistance from them, over the X plate's: `X / 4096 * (Z2 / Z1 - 1)`. Here it is
//! [`CONTACT`], a firm touch \[S\], and the Y plate's is [`Y_PLATE`] \[S\]. A position with no contact, whose line
//! hangs in the air, is 0 \[S\]. The battery, the auxiliary input and the temperature are counted and 0.
//!
//! **The pen line** ([`TouchController::pen_line`]) is low while the screen is touched and the last byte left the
//! converter powered down ([`POWER`] clear). A byte that leaves it on after a position or a voltage leaves the plates'
//! drivers on too, and they hold the line low, touched or not \[C:doc: figure 9's second note, figure 10, page 16\]: a
//! driver that measures all of them in a row sees one edge at the most, the rise at the end, if the pen has gone. After
//! another channel the line is high. The drivers' going off with the chip select is not here \[S\], nor is the pulse of
//! a measurement that powers down at its end.

use ngfxe_emu_core::{Fidelity, Leaf, Rung, leaf};
use ngfxe_emu_state::Visit;

/// The key a part's model names it by.
pub const MODEL_KEY: &str = "tsc2046";
/// The `tsc2046` section's version.
pub const STATE_VERSION: u32 = 1;
/// The controller's section.
pub const SECTION: Leaf = leaf!("tsc2046", STATE_VERSION);

/// The control byte's start bit.
pub const START: u8 = 1 << 7;
/// Its channels: the position down the screen, ...
pub const Y: u8 = 1 << 4;
/// ... the first of the contact's two voltages, ...
pub const Z1: u8 = 3 << 4;
/// ... the second, ...
pub const Z2: u8 = 4 << 4;
/// ... and the position across.
pub const X: u8 = 5 << 4;
/// The bits of the channel.
const CHANNEL: u8 = 7 << 4;
/// The byte's bit for a result of 8 bits instead of 12.
pub const EIGHT_BITS: u8 = 1 << 3;
/// Its low power-down bit: the converter stays on and the pen line off.
pub const POWER: u8 = 1 << 0;

/// The bits of a control byte.
const BYTE: u8 = 8;
/// A result's bits.
const BITS: u8 = 12;
/// The full scale.
const SCALE: u32 = 1 << BITS;
/// The highest result.
const TOP: u16 = (SCALE - 1) as u16;

/// The contact's resistance, in 4,096ths of the X plate's \[S\].
pub const CONTACT: u32 = SCALE / 4;
/// The Y plate's resistance, in 4,096ths of the X plate's \[S: a sheet twice as wide as high has a quarter of it\].
pub const Y_PLATE: u32 = SCALE / 4;

/// Where the display's edges lie on the film, in counts of 4,096 across each plate.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Film {
    /// The left edge.
    pub left: u16,
    /// The right edge.
    pub right: u16,
    /// The top edge.
    pub top: u16,
    /// The bottom edge.
    pub bottom: u16,
}

/// What the board gives the controller.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Config {
    /// The display's pixels across.
    pub cols: u16,
    /// Its pixels down.
    pub rows: u16,
    /// Where it lies on the film.
    pub film: Film,
}

/// The controller and the screen on it.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Visit)]
pub struct TouchController {
    /// The board's.
    #[skip(wiring)]
    config: Config,
    /// The screen is touched ...
    #[state]
    touched: bool,
    /// ... at this count across ...
    #[state]
    x: u16,
    /// ... and this one down.
    #[state]
    y: u16,
    /// The last control byte left the converter on, and the pen line off ...
    #[state]
    on: bool,
    /// ... with the plates' drivers on, which hold it low.
    #[state]
    driven: bool,
    /// The measurements so far.
    #[state]
    pub n_results: u64,
    /// The transfers that are none it has here.
    #[state]
    pub n_unmodelled: u64,
}

impl TouchController {
    /// The model's fidelity: its results at once, its analogue side a chain of three resistors.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "tsc2046",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The controller powered down, its screen not touched.
    #[must_use]
    pub const fn new(config: Config) -> TouchController {
        TouchController {
            config,
            touched: false,
            x: 0,
            y: 0,
            on: false,
            driven: false,
            n_results: 0,
            n_unmodelled: 0,
        }
    }

    /// Whether the screen is touched.
    #[must_use]
    pub const fn touched(&self) -> bool {
        self.touched
    }

    /// Its pen output: low while the screen is touched, or while the converter is on with the plates' drivers.
    #[must_use]
    pub const fn pen_line(&self) -> bool {
        if self.on { !self.driven } else { !self.touched }
    }

    /// The screen is touched at the display's pixel (`x`, `y`), one past its edge taken as the edge's, or no longer.
    /// Whether anything moved.
    pub fn touch(&mut self, at: Option<(u16, u16)>) -> bool {
        let was = (self.touched, self.x, self.y);
        self.touched = at.is_some();
        if let Some((x, y)) = at {
            let Config { cols, rows, film } = self.config;
            self.x = count(x, cols, film.left, film.right);
            self.y = count(y, rows, film.top, film.bottom);
        }
        was != (self.touched, self.x, self.y)
    }

    /// A transfer of `sent` bits, the last of them in bit 0 of `data`, then of `wanted` more: these, the last in bit 0.
    pub fn transfer(&mut self, data: u16, sent: u8, wanted: u8) -> u16 {
        let byte = data as u8;
        if sent != BYTE || byte & START == 0 {
            self.n_unmodelled += 1;
            return 0;
        }
        self.on = byte & POWER != 0;
        self.driven = self.on && matches!(byte & CHANNEL, X | Y | Z1 | Z2);
        let result = match byte & CHANNEL {
            X => self.position(self.x),
            Y => self.position(self.y),
            Z1 => self.sides().0,
            Z2 => self.sides().1,
            _ => {
                self.n_unmodelled += 1;
                return 0;
            }
        };
        self.n_results += 1;
        // the four bits an 8-bit measurement has no result for are clocked as 0
        let result = if byte & EIGHT_BITS != 0 { result & 0xFF0 } else { result };
        match wanted {
            0..=BITS => result >> (BITS - wanted),
            _ => result << (wanted.min(16) - BITS),
        }
    }

    const fn position(&self, count: u16) -> u16 {
        if self.touched { count } else { 0 }
    }

    /// The voltages on the contact's two sides, the X plate's first: the reference stands over the Y plate from its far
    /// end to the contact, the contact, and the X plate from there to its near end.
    fn sides(&self) -> (u16, u16) {
        if !self.touched {
            return (0, TOP);
        }
        let near = u32::from(self.x);
        let far = Y_PLATE * (SCALE - u32::from(self.y)) / SCALE;
        let whole = near + CONTACT + far;
        let of = |part: u32| (part * SCALE / whole).min(u32::from(TOP)) as u16;
        (of(near), of(near + CONTACT))
    }
}

/// The count at the middle of pixel `at` of `pixels` between a display's two edges.
fn count(at: u16, pixels: u16, first: u16, last: u16) -> u16 {
    let halves = i32::from(at.min(pixels.saturating_sub(1))) * 2 + 1;
    let across = i32::from(last) - i32::from(first);
    let count = i32::from(first) + across * halves / (2 * i32::from(pixels.max(1)));
    count.clamp(0, i32::from(TOP)) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A display of 640 by 320 pixels, its edges where the 7710's software has them without a calibration.
    const CONFIG: Config = Config {
        cols: 640,
        rows: 320,
        film: Film {
            left: 206,
            right: 3865,
            top: 354,
            bottom: 3759,
        },
    };

    /// The bytes the 7710's driver sends \[C:fw: `exyin.dll`, 4.10.0\]: the two positions, the two voltages in eight
    /// bits, and the one that lets the pen line work again.
    const ACROSS: u16 = 0xD1;
    const DOWN: u16 = 0x91;
    const FIRST: u16 = 0xB9;
    const SECOND: u16 = 0xC9;
    const PEN: u16 = 0x94;

    fn read(c: &mut TouchController, byte: u16) -> u16 {
        c.transfer(byte, 8, 12)
    }

    /// The pixel that driver takes two results for while nobody has calibrated it \[C:fw: the same\].
    fn pixel(x: u16, y: u16) -> (i32, i32) {
        let (x, y) = (i32::from(x), i32::from(y));
        (
            (0x2CC7 * x - 25 * y - 0x0023_4391) >> 16,
            (0x180F * y - 2 * x - 0x0021_3312) >> 16,
        )
    }

    /// The driver finds each touch within two pixels of where it is, and a firm one: a hundred times the contact's
    /// resistance over the X plate's, which it refuses past 200.
    #[test]
    fn a_driver_finds_the_touch() {
        let mut c = TouchController::new(CONFIG);
        for at in [(0, 0), (639, 0), (0, 319), (639, 319), (320, 160), (17, 300)] {
            assert!(c.touch(Some(at)));
            let (x, y) = (read(&mut c, ACROSS), read(&mut c, DOWN));
            let found = pixel(x, y);
            let off = [found.0 - i32::from(at.0), found.1 - i32::from(at.1)];
            assert!(off.iter().all(|d| d.abs() <= 2), "{at:?} found at {found:?}");
            let (z1, z2) = (read(&mut c, FIRST), read(&mut c, SECOND));
            assert_eq!((z1 & 0xF, z2 & 0xF), (0, 0), "eight bits, the highest first");
            let (x, z1, z2) = (u32::from(x), u32::from(z1), u32::from(z2));
            assert!(z1 != 0 && z2 > z1, "{at:?}: {z1} {z2}");
            let firm = 100 * x * (z2 - z1) / z1 / 4096;
            assert!((15..=35).contains(&firm), "{at:?}: {firm}");
        }
        assert_eq!((c.n_results, c.n_unmodelled), (24, 0));
    }

    /// The 7710's calibration takes four taps on its targets, a tenth of the display from its edges \[C:fw:
    /// `Calibration.ctl`, 4.10.0; `ekern.exe`, which names the places\]: the second at least 2,400 counts right of the
    /// first and 1,600 below it, the other two within 60 of the lines through those.
    #[test]
    fn a_calibration_takes_its_four_taps() {
        let mut c = TouchController::new(CONFIG);
        let taps = [(64, 32), (576, 288), (64, 288), (576, 32)].map(|at| {
            assert!(c.touch(Some(at)));
            let counts = [ACROSS, DOWN].map(|byte| i32::from(read(&mut c, byte)));
            assert!(c.touch(None));
            counts
        });
        let [first, second, third, fourth] = taps;
        assert!(
            second[0] - first[0] >= 2_400 && second[1] - first[1] >= 1_600,
            "{taps:?}"
        );
        for (tap, corner) in [(third, [first[0], second[1]]), (fourth, [second[0], first[1]])] {
            assert!((0..2).all(|i| (tap[i] - corner[i]).abs() <= 60), "{taps:?}");
        }
    }

    /// Untouched, the first voltage is nothing and the second the full scale, which is how the driver knows.
    #[test]
    fn no_touch_has_no_voltage() {
        let mut c = TouchController::new(CONFIG);
        assert_eq!((read(&mut c, FIRST), read(&mut c, SECOND)), (0, 0xFF0));
        assert_eq!((read(&mut c, ACROSS), read(&mut c, DOWN)), (0, 0));
        assert!(c.touch(Some((5, 5))) && c.touch(None) && !c.touch(None));
        assert_eq!((read(&mut c, FIRST), read(&mut c, SECOND)), (0, 0xFF0));
    }

    /// The pen line falls at a touch and stays low through the driver's measurements, whose bytes leave the plates'
    /// drivers on; a pen that lifts among them shows when the last byte powers the converter down.
    #[test]
    fn the_pen_line_stays_low_while_the_screen_is_measured() {
        let mut c = TouchController::new(CONFIG);
        let measure = |c: &mut TouchController| {
            for byte in [ACROSS, DOWN, FIRST, SECOND] {
                read(c, byte);
                assert!(!c.pen_line(), "after {byte:#X}");
            }
        };
        assert!(c.pen_line() && c.touch(Some((1, 2))) && !c.pen_line());
        measure(&mut c);
        assert_ne!(read(&mut c, PEN), 0);
        assert!(!c.pen_line());
        measure(&mut c);
        assert!(c.touch(None) && !c.pen_line());
        read(&mut c, PEN);
        assert!(c.pen_line());
        // the driver looks once more, at a screen nobody touches
        measure(&mut c);
        read(&mut c, PEN);
        assert!(c.pen_line() && c.touch(Some((1, 2))) && !c.pen_line());
    }

    /// The battery's channel, with the converter left on, lets the pen line go high.
    #[test]
    fn another_channel_leaves_the_pen_line_high() {
        const BATTERY: u16 = 0xA7;
        let mut c = TouchController::new(CONFIG);
        c.touch(Some((1, 2)));
        read(&mut c, BATTERY);
        assert!(c.pen_line());
        read(&mut c, PEN);
        assert!(!c.pen_line());
    }

    /// A touch that moves is another one; the same again is none. Past the display's edge it is on the edge.
    #[test]
    fn a_touch_moves() {
        let mut c = TouchController::new(CONFIG);
        assert!(c.touch(Some((639, 319))));
        assert!(!c.touch(Some((639, 319))) && !c.touch(Some((700, 4000))));
        let across = read(&mut c, ACROSS);
        assert!(c.touch(Some((638, 319))));
        assert!(read(&mut c, ACROSS) < across && c.touched());
    }

    /// The bits asked for are the result's highest. A transfer of another length, one with no start bit and a channel
    /// without a model are counted and give nothing.
    #[test]
    fn other_transfers_are_counted() {
        let mut c = TouchController::new(CONFIG);
        c.touch(Some((320, 160)));
        let twelve = read(&mut c, ACROSS);
        assert_eq!(c.transfer(ACROSS, 8, 8), twelve >> 4);
        assert_eq!(c.transfer(ACROSS, 8, 16), twelve << 4);
        assert_eq!(c.transfer(ACROSS, 8, 0), 0);
        assert_eq!(c.n_unmodelled, 0);
        // no start; a word of 16 bits; the temperature, the battery and the auxiliary input
        for (data, sent) in [(0x51, 8), (0xD100, 16), (0x87, 8), (0xA7, 8), (0xE7, 8)] {
            assert_eq!(c.transfer(data, sent, 12), 0, "{data:#X}");
        }
        assert_eq!((c.n_results, c.n_unmodelled), (4, 5));
    }
}
