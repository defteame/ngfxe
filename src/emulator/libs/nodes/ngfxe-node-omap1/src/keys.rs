// SPDX-License-Identifier: MPL-2.0

//! The board's keys, its lid, its battery's door and its touch screen on the node: each key's wire resolved once from
//! the board (`KeyLine`) and moved on a press, what the keys do to the chip's pins ([`Matrix`]), and the lines of the
//! keyboard's controller.
//!
//! | Wire | What the node moves |
//! |---|---|
//! | `KeyWire::Matrix { col, row }` | the keyboard's own lines on MPUIO: `KBC` drives the columns, `KBR` reads the rows |
//! | `KeyWire::Controller { number }` | the key of the keyboard's controller (`ngfxe_part_input::cop8`), on I²C |
//! | `KeyWire::UsbCable` | the USB cable's voltage at the connector ([`mod@crate::usb`]): a key's edge, or a plug |
//!
//! **The matrix.** A held key joins its column and its row, so the row is low while the chip drives that column low. A
//! key that joins two rows through a third is not drawn \[S\].
//!
//! **The controller's lines.** Its interrupt output is an MPUIO pin. Its reset input is GPIO 14, which the board pulls
//! up and the chip pulls down while its own pull is on: at the chip's reset, and until the software turns that pull off
//! in the configuration module, the controller is held in reset \[C:doc: SPRU671 table 96; D: the chip's pull is the
//! stronger, as the driver turns it off before it lets the line go\].
//!
//! **The lid** ([`LID`]) is the controller's to tell. A board starts with it open \[S\].
//!
//! **The battery's door** ([`DOOR`]) has a switch on an MPUIO pin, high while the door is closed \[C:doc: the 7710's
//! service manual, whose switch reads 2.78 V with the door's magnet; C:fw: its software takes a high pin for a closed
//! door\]. A board starts with it closed.
//!
//! **The touch screen** (`ngfxe_part_input::tsc2046`) is the node's one pointer surface, [`GLASS`], in the pixels of
//! the display on the LCD controller; it follows one contact.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{KeyWire, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::surface::{Applied, Input, PlugHow};
use ngfxe_emu_state::Visit;
use ngfxe_ip_omap::omap1::latches::{COMP_MODE_CTRL_0, Latches, NATIVE, PULL_DWN_CTRL_1, gpio_pull};

use crate::Omap1Node;
use crate::board::BoardFacts;

/// The lid's number among the node's switches ([`Input::Switch`]): its rest is closed.
pub const LID: u16 = 0;
/// The number of the battery's door among them: its rest is closed.
pub const DOOR: u16 = 1;

/// The touch screen's number among the node's pointer surfaces ([`Input::Pointer`]).
pub const GLASS: u8 = 0;

/// The GPIO line on the reset input of a keyboard's controller.
pub(crate) const RESET_PIN: u8 = 14;

/// The columns and the rows the chip has.
const LINES: usize = 8;

/// The section's version.
pub(crate) const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("keys", STATE_VERSION);

/// A key's wire as the node moves it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum KeyLine {
    /// A position of the keyboard's matrix.
    Matrix {
        /// The column.
        col: u8,
        /// The row.
        row: u8,
    },
    /// A key of the keyboard's controller.
    Controller {
        /// Its number.
        number: u8,
    },
    /// The USB cable: held = in.
    UsbCable,
}

/// The matrix: the keys held.
#[derive(Clone, Debug, Default, PartialEq, Eq, Visit)]
#[schema(prefix = "k->")]
pub struct Matrix {
    /// The rows whose keys are held, a bit each, by their column.
    #[state]
    held: [u8; LINES],
}

impl Matrix {
    /// The rows' levels while the chip drives `columns`, a 0 a line that is low.
    #[must_use]
    pub fn rows(&self, columns: u8) -> u8 {
        let joined = |(col, held): (usize, &u8)| if columns >> col & 1 == 0 { *held } else { 0 };
        !self.held.iter().enumerate().map(joined).fold(0, |low, rows| low | rows)
    }

    /// The key at (`col`, `row`) goes down or up. Whether it moved.
    fn key(&mut self, col: u8, row: u8, down: bool) -> bool {
        let Some(held) = self.held.get_mut(usize::from(col)) else {
            return false;
        };
        let was = *held;
        *held = if down { was | 1 << row } else { was & !(1 << row) };
        *held != was
    }
}

/// Whether the chip's own pull holds GPIO line `line` low while nothing drives it. A resistor of the board's gives way
/// to it \[D: 20 µA through 100 kOhm drop 2 V of the line's 2.8 V\].
pub(crate) fn pulled_down(config: &Latches, line: u8) -> bool {
    let off = |bit| config.get(PULL_DWN_CTRL_1) >> bit & 1 != 0;
    config.get(COMP_MODE_CTRL_0) != NATIVE || !gpio_pull(line).is_some_and(off)
}

/// The board's keys on node `n`, whose facts are `facts`: each key's index in the board's set with its wire.
///
/// # Errors
///
/// [`NodeRefusal`]: a wire the node does not move.
pub(crate) fn keys(n: &ResolvedNode, facts: &BoardFacts) -> Result<Vec<(u16, KeyLine)>, NodeRefusal> {
    let refuse = |key: usize, why: String| {
        let name = n.board.keys.keys.get(key).map_or("?", |k| k.name);
        NodeRefusal(format!("board {}: key '{name}' {why}", n.board.id))
    };
    n.key_wires()
        .map(|(key, wire)| {
            let line = match wire {
                KeyWire::Matrix { col, row } if usize::from(col) < LINES && usize::from(row) < LINES => {
                    KeyLine::Matrix { col, row }
                }
                KeyWire::Matrix { col, row } => {
                    return Err(refuse(key, format!("is at ({col}, {row}), past the keyboard's matrix")));
                }
                KeyWire::Controller { number } if facts.keyboard.is_some() && number < ngfxe_part_input::cop8::KEYS => {
                    KeyLine::Controller { number }
                }
                KeyWire::Controller { number } => {
                    return Err(refuse(
                        key,
                        format!("is number {number} of a keyboard controller the board does not have"),
                    ));
                }
                KeyWire::UsbCable if facts.usb_supply.is_some() => KeyLine::UsbCable,
                KeyWire::UsbCable => {
                    return Err(refuse(
                        key,
                        String::from("is the cable of a USB connector the board does not have"),
                    ));
                }
                _ => return Err(refuse(key, String::from("is on a wire the OMAP1 node does not have"))),
            };
            let key = u16::try_from(key).map_err(|_| refuse(key, String::from("is past the 65,536th of its set")))?;
            Ok((key, line))
        })
        .collect()
}

/// How a lid or a door moved, in words.
const fn moved_to(open: bool) -> &'static str {
    if open { "opened" } else { "closed" }
}

/// The runner's line for the USB cable's move at step count `steps`.
fn cable_moved(steps: u64, plugged: bool) -> String {
    format!("USB       step {steps} {}", if plugged { "in" } else { "out" })
}

impl Omap1Node {
    /// What a person moves on this node: its keys, the USB cable, the lid, the battery's door, a finger on the touch
    /// screen.
    pub(crate) fn moved(&mut self, input: &Input) -> Applied {
        let steps = self.fab().cx.steps;
        let mut line = None;
        let mut any = false;
        match *input {
            Input::Key { id, down } => {
                let how = if down { "down" } else { "up" };
                for i in 0..self.keys.len() {
                    let (k, wire) = self.keys[i];
                    if k != id {
                        continue;
                    }
                    any = true;
                    if self.press(wire, down) {
                        line.get_or_insert_with(|| match wire {
                            KeyLine::Matrix { col, row } => format!("KEY       step {steps} ({col},{row}) {how}"),
                            KeyLine::Controller { number } => format!("KEY       step {steps} keyboard {number} {how}"),
                            KeyLine::UsbCable => cable_moved(steps, down),
                        });
                    }
                }
            }
            Input::Plug { id, how } => {
                let is = |&(k, wire): &(u16, KeyLine)| k == id && wire == KeyLine::UsbCable;
                if !self.keys.iter().any(is) {
                    return Applied::Unsupported;
                }
                any = true;
                let plugged = match how {
                    PlugHow::Edge(level) => level,
                    PlugHow::Toggle => !self.fab().d.usb.cable,
                    PlugHow::In => true,
                    PlugHow::Out => false,
                };
                if self.press(KeyLine::UsbCable, plugged) {
                    line = Some(cable_moved(steps, plugged));
                }
            }
            Input::Switch { id: LID, position } => {
                let Some(k) = &mut self.fab_mut().d.keyboard else {
                    return Applied::Unsupported;
                };
                any = true;
                let open = position != 0;
                if k.lid(open) {
                    line = Some(format!("KEY       step {steps} lid {}", moved_to(open)));
                }
            }
            Input::Switch { id: DOOR, position } => {
                let f = self.fab_mut();
                let now = f.now();
                let d = &mut *f.d;
                let Some(pin) = d.door else {
                    return Applied::Unsupported;
                };
                any = true;
                let open = position != 0;
                if (d.mpuio.input >> pin & 1 == 0) != open {
                    d.mpuio.drive(pin, !open, now, &mut f.cx.fx);
                    line = Some(format!("KEY       step {steps} battery door {}", moved_to(open)));
                }
            }
            Input::Pointer {
                surface: GLASS,
                contact: 0,
                x,
                y,
                down,
            } => {
                let Some(t) = &mut self.fab_mut().d.touch else {
                    return Applied::Unsupported;
                };
                let was = t.chip.touched();
                if !t.chip.touch(down.then_some((x, y))) {
                    return Applied::Nothing;
                }
                self.settle();
                // a finger that moves on has no line of its own
                let how = if down {
                    format!("at ({x},{y})")
                } else {
                    String::from("ends")
                };
                let line = (was != down).then(|| format!("KEY       step {steps} touch {how}"));
                return Applied::Done { line };
            }
            _ => {}
        }
        if line.is_some() {
            self.settle();
            return Applied::Done { line };
        }
        if any { Applied::Nothing } else { Applied::Unsupported }
    }

    /// Where switch `id` stands: the lid's, as the keyboard's controller has it; the battery door's, as its pin does.
    pub(crate) fn switch_at(&self, id: u16) -> Option<u8> {
        let d = &self.fab().d;
        match id {
            LID => d.keyboard.as_ref().map(|k| u8::from(k.lid_open())),
            DOOR => d.door.map(|pin| u8::from(d.mpuio.input >> pin & 1 == 0)),
            _ => None,
        }
    }

    /// Moves key `wire`. Whether it moved.
    fn press(&mut self, wire: KeyLine, down: bool) -> bool {
        let f = self.fab_mut();
        match wire {
            KeyLine::Matrix { col, row } => {
                let now = f.now();
                let d = &mut *f.d;
                let Some(m) = &mut d.matrix else { return false };
                if !m.key(col, row, down) {
                    return false;
                }
                d.mpuio.drive_rows(m.rows(d.mpuio.columns), now, &mut f.cx.fx);
                true
            }
            KeyLine::Controller { number } => {
                let k = f.d.keyboard.as_mut();
                k.and_then(|k| k.key(number, down)).unwrap_or(false)
            }
            KeyLine::UsbCable => core::mem::replace(&mut f.d.usb.cable, down) != down,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row is low while a key held on it has its column driven low, whichever of its keys that is.
    #[test]
    fn a_held_key_joins_its_column_and_its_row() {
        let mut m = Matrix::default();
        assert_eq!(m.rows(0), 0xFF);
        assert!(m.key(2, 1, true) && !m.key(2, 1, true));
        assert!(m.key(4, 1, true) && m.key(4, 0, true));
        assert_eq!(m.rows(0), 0b1111_1100);
        assert_eq!(m.rows(!(1 << 2)), 0b1111_1101);
        assert_eq!(m.rows(!(1 << 4)), 0b1111_1100);
        assert_eq!(m.rows(!(1 << 3)), 0xFF);
        assert!(m.key(2, 1, false) && !m.key(8, 0, true));
        assert_eq!(m.rows(!(1 << 2)), 0xFF);
    }
}
