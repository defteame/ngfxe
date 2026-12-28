// SPDX-License-Identifier: MPL-2.0

//! The board's keys wired to the node (`keys`), each wire as the node drives it.

use super::*;

/// The board's keys wired to `node`, each wire as the node drives it.
///
/// # Errors
///
/// A key on a wire past what the node has: a GenIO pin past the PUP's 48, a line past the UIF's two ports of eight.
pub(super) fn keys(board: &'static Board, node: &'static Node) -> Result<Vec<(u16, KeyLine)>, Missing> {
    let name = |key: usize| board.keys.keys.get(key).map_or("?", |k| k.name);
    ResolvedNode { board, node }
        .key_wires()
        .map(|(key, wire)| {
            let line = match wire {
                KeyWire::Matrix { col, row } => KeyLine::Matrix { col, row },
                KeyWire::Pmic(PmicInput::Pwronx) => KeyLine::Power,
                KeyWire::Pmic(PmicInput::Charger) => KeyLine::Charger,
                KeyWire::Pmic(PmicInput::Headset) => KeyLine::Headset,
                KeyWire::Pmic(PmicInput::Hook) => KeyLine::Hook,
                KeyWire::Pmic(PmicInput::SimOut) => KeyLine::SimOut,
                KeyWire::Pin { bank, line } => match wire
                    .pin_index(ngfxe_ip_upp::pup::BANK_PINS)
                    .and_then(|p| u8::try_from(p).ok())
                {
                    Some(pin) if usize::from(pin) < ngfxe_ip_upp::pup::PINS => KeyLine::Pin { pin },
                    _ => {
                        return Err(missing(
                            "the keys",
                            format!(
                                "key '{}' is on a pin of the die (bank {bank}, line {line}) past the PUP's {} GenIO \
                                 pins",
                                name(key),
                                ngfxe_ip_upp::pup::PINS
                            ),
                        ));
                    }
                },
                KeyWire::PinMatrix { bank, line, row } => {
                    return Err(missing(
                        "the keys",
                        format!(
                            "key '{}' joins a pin of the die (bank {bank}, line {line}) to keypad row {row}: a matrix \
                             column on a pin, which the UPP node's keypad does not scan",
                            name(key)
                        ),
                    ));
                }
                KeyWire::UsbCable => {
                    return Err(missing(
                        "the keys",
                        format!(
                            "key '{}' is a USB cable, and the UPP node has no USB controller",
                            name(key)
                        ),
                    ));
                }
                KeyWire::Controller { number } => {
                    return Err(missing(
                        "the keys",
                        format!(
                            "key '{}' is number {number} of a keyboard with a controller of its own, which the UPP node \
                             does not have",
                            name(key)
                        ),
                    ));
                }
                KeyWire::Line { port, bit } if port < 2 && bit < 8 => KeyLine::Line { port, bit },
                KeyWire::Line { port, bit } => {
                    return Err(missing(
                        "the keys",
                        format!(
                            "key '{}' grounds a line of a keypad port (port {port}, bit {bit}) past the UIF's two \
                             ports of eight lines",
                            name(key)
                        ),
                    ));
                }
            };
            let key = u16::try_from(key).map_err(|_| {
                missing(
                    "the keys",
                    format!("key '{}' is past the 65,536th of its set", name(key)),
                )
            })?;
            Ok((key, line))
        })
        .collect()
}
