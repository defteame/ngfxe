// SPDX-License-Identifier: MPL-2.0

//! The board's keys on the node: each key's wire resolved once from the board ([`KeyLine`]) and driven on a press
//! ([`TikuNode::press`]).
//!
//! | Wire | What the node moves |
//! |---|---|
//! | `KeyWire::Matrix { col, row }` | the UIF's keypad matrix, as on the UPP: port 0's lines the columns, port 1's the rows \[C:fw: 05.50's scan drives port 0's lines 0–3 low in turn and reads port 1's lines 0–4\] |
//! | `KeyWire::Line { port, bit }` | one line of the UIF's keypad ports, grounded while the key is held |
//! | `KeyWire::Pin { bank, line }` | a PDA GPIO line (`KeyWire::pin_index`) switched to ground: low pressed, high released \[D: an open switch reads high through its pull-up\]; no board of the family wires one, and 05.50 reads neither GPIO bank after boot \[C:run\] |
//! | `KeyWire::Pmic(Pwronx)` | the power chip's power key |
//! | `KeyWire::Pmic` of a plug | the charger's jack, the accessory connector or the SIM holder (`crate::plugs`) |
//! | `KeyWire::UsbCable` | the USB cable's voltage at the connector, a plug as well |
//!
//! A line key grounds one of the UIF's held lines (`ngfxe_ip_upp::uif::Uif::ground`, as the UPP node drives the 3220's
//! Left and Right): a press latches in the port's edge register and raises the keypad interrupt \[C:fw: 05.50's
//! keyboard task reads its three direct keys in the matrix pass, `0x7079E` reading port 0 (`+0x00`) or port 1
//! (`+0x0C`) through the line table at `0x73E1D0`, on interrupt `0x413` (`CTSIIIDR3` bit 2)\]. The handler then sets
//! the line's `IER` bit for the release (`0x707F4`, `0x707FE`: `1 << line`) and again at the release
//! (`1 << (line + 8)`) \[C:run\]. On TIKU's UIF a set `IER` bit latches the line's rise (`Uif::latch_rises_on_ier`),
//! so the release interrupts too; the keypad acknowledge clears the direct keys' latches with the matrix's
//! (`crate::ports::KBD_ACK_LINES`).
//!
//! Every key starts released ([`TikuNode::release_pins`]). The build refuses any other wire (a power chip input other
//! than the power key, a matrix column on a pin), and one past the UIF's matrix, its ports or the GPIO's banks.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{KeyWire, PmicInput, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::surface::Applied;

use crate::TikuNode;
use crate::plugs::{self, Plug};

/// A key's wire as the node drives it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum KeyLine {
    /// The power chip's power key.
    Power,
    /// A plug, or a headset's button (`crate::plugs`).
    Plug(Plug),
    /// A position of the UIF's matrix.
    Matrix {
        /// The column: a port 0 line.
        col: u8,
        /// The row: a port 1 line.
        row: u8,
    },
    /// One line of the UIF's keypad ports, grounded while pressed.
    Line {
        /// The port: 0 (columns) or 1 (rows).
        port: u8,
        /// The port's bit.
        bit: u8,
    },
    /// A PDA GPIO line, counted across the two banks: grounded while pressed.
    Gpio {
        /// The line, `bank × 32 + line`.
        line: u8,
    },
}

/// The PDA GPIO's lines: two banks of 32.
const GPIO_LINES: u32 = ngfxe_ip_wd2::gpio::LINES * ngfxe_ip_wd2::gpio::BANKS as u32;

/// The board's keys on `n`'s node: each key's index in the board's set, with its wire.
///
/// # Errors
///
/// [`NodeRefusal`]: a wire the node does not drive.
pub(crate) fn keys(n: &ResolvedNode) -> Result<Vec<(u16, KeyLine)>, NodeRefusal> {
    let name = |key: usize| n.board.keys.keys.get(key).map_or("?", |k| k.name);
    let refuse = |key: usize, why: String| NodeRefusal(format!("board {}: key '{}' {why}", n.board.id, name(key)));
    n.key_wires()
        .map(|(key, wire)| {
            let line = match wire {
                KeyWire::Matrix { col, row }
                    if usize::from(col) < ngfxe_ip_upp::uif::KBD_COLS
                        && usize::from(row) < ngfxe_ip_upp::uif::KBD_ROWS =>
                {
                    KeyLine::Matrix { col, row }
                }
                KeyWire::Matrix { col, row } => {
                    return Err(refuse(key, format!("is at ({col}, {row}), past the UIF's matrix")));
                }
                KeyWire::Pmic(PmicInput::Pwronx) => KeyLine::Power,
                KeyWire::Pmic(PmicInput::Charger) => KeyLine::Plug(Plug::Charger),
                KeyWire::Pmic(PmicInput::Headset) => KeyLine::Plug(Plug::Headset),
                KeyWire::Pmic(PmicInput::Hook) => KeyLine::Plug(Plug::Hook),
                KeyWire::Pmic(PmicInput::SimOut) => KeyLine::Plug(Plug::SimOut),
                KeyWire::Pin { .. } => match wire.pin_index(ngfxe_ip_wd2::gpio::LINES) {
                    Some(l) if l < GPIO_LINES => KeyLine::Gpio { line: l as u8 },
                    _ => return Err(refuse(key, String::from("is on a pin past the PDA GPIO's two banks"))),
                },
                KeyWire::PinMatrix { bank, line, row } => {
                    return Err(refuse(
                        key,
                        format!(
                            "joins a pin (bank {bank}, line {line}) to keypad row {row}: a matrix column on a pin, \
                             which the TIKU node's keypad does not scan"
                        ),
                    ));
                }
                KeyWire::UsbCable => KeyLine::Plug(Plug::Usb),
                KeyWire::Controller { number } => {
                    return Err(refuse(
                        key,
                        format!("is number {number} of a keyboard with a controller of its own, which the TIKU node does not have"),
                    ));
                }
                KeyWire::Line { port, bit } if port <= 1 && bit <= 7 => KeyLine::Line { port, bit },
                KeyWire::Line { port, bit } => {
                    return Err(refuse(
                        key,
                        format!("grounds line {bit} of port {port}, past the UIF's two ports"),
                    ));
                }
            };
            let key = u16::try_from(key).map_err(|_| refuse(key, String::from("is past the 65,536th of its set")))?;
            Ok((key, line))
        })
        .collect()
}

impl TikuNode {
    /// Drives key `line`, pressed when `down`.
    pub(crate) fn press(&mut self, line: KeyLine, down: bool) {
        if let KeyLine::Plug(p) = line {
            self.move_plug(p, down);
        }
        let f = &mut *self.fab;
        match line {
            KeyLine::Plug(_) => {}
            KeyLine::Power => f.d.uem.power_key(&mut f.cx, down),
            KeyLine::Matrix { col, row } => f.d.uif.key(&mut f.cx.fx, u32::from(col), u32::from(row), down),
            KeyLine::Line { port, bit } => f.d.uif.ground(&mut f.cx.fx, u32::from(port), u32::from(bit), down),
            KeyLine::Gpio { line } => {
                let l = u32::from(line);
                if let Some(g) = f.d.gpio.get_mut((l / ngfxe_ip_wd2::gpio::LINES) as usize) {
                    g.drive(l, Some(!down));
                }
            }
        }
        f.drain();
    }

    /// Releases the pin and line keys: each pin key's line driven high, and the UIF's held lines attached
    /// (`Uif::attach_lines`, section `uif.lines`).
    pub(crate) fn release_pins(&mut self) {
        for i in 0..self.keys.len() {
            match self.keys.get(i) {
                Some(&(_, l @ KeyLine::Gpio { .. })) => self.press(l, false),
                Some(&(_, KeyLine::Line { .. })) => self.fab.d.uif.attach_lines(),
                _ => {}
            }
        }
    }

    /// Moves key `id` of the board's set on each of its wires here; unsupported where it has none.
    pub(crate) fn key_input(&mut self, id: u16, down: bool) -> Applied {
        let mut line = None;
        let steps = self.fab.cx.steps;
        for i in 0..self.keys.len() {
            let Some(&(k, l)) = self.keys.get(i) else { break };
            if k != id {
                continue;
            }
            self.press(l, down);
            line.get_or_insert_with(|| edge_line(l, down, steps));
        }
        match line {
            Some(l) => Applied::Done { line: Some(l) },
            None => Applied::Unsupported,
        }
    }
}

/// The runner's line for a key's edge.
fn edge_line(line: KeyLine, down: bool, steps: u64) -> String {
    let how = if down { "down" } else { "up" };
    match line {
        KeyLine::Plug(p) => plugs::edge_line(p, down, steps),
        KeyLine::Power => format!("KEY       step {steps} power {how}"),
        KeyLine::Matrix { col, row } => format!("KEY       step {steps} ({col},{row}) {how}"),
        KeyLine::Line { port, bit } => format!("KEY       step {steps} UIF port {port} line {bit} {how}"),
        KeyLine::Gpio { line } => format!("KEY       step {steps} GPIO{line} {how}"),
    }
}
