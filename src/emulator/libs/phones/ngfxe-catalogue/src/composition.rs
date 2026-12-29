// SPDX-License-Identifier: MPL-2.0

//! The composition rules a board literal keeps: a component fitted only with another (UPP8M v6.11 only with UEMEK
//! 3.0), a strap fitted only with the die it selects an option of. They are facts about which parts may share a PCB,
//! never judged against a build. The tests run [`composition`] over every registered board (none carries one).

use alloc::format;
use alloc::string::String;

use ngfxe_desc::{Board, Component, Legality, PartRef};

/// Whether two part references name the same literal. Exhaustive in `a`, so a new part kind needs an arm here.
fn same_part(a: &PartRef, b: &PartRef) -> bool {
    use core::ptr::eq;
    match a {
        PartRef::Mem(x) => matches!(b, PartRef::Mem(y) if eq(*x, *y)),
        PartRef::Panel(x) => matches!(b, PartRef::Panel(y) if eq(*x, *y)),
        PartRef::CameraHwa(x) => matches!(b, PartRef::CameraHwa(y) if eq(*x, *y)),
        PartRef::CameraModule(x) => matches!(b, PartRef::CameraModule(y) if eq(*x, *y)),
        PartRef::Ir(x) => matches!(b, PartRef::Ir(y) if eq(*x, *y)),
        PartRef::Fm(x) => matches!(b, PartRef::Fm(y) if eq(*x, *y)),
        PartRef::Compass(x) => matches!(b, PartRef::Compass(y) if eq(*x, *y)),
        PartRef::Nand(x) => matches!(b, PartRef::Nand(y) if eq(*x, *y)),
        PartRef::Rf(x) => matches!(b, PartRef::Rf(y) if eq(*x, *y)),
        PartRef::Eeprom(x) => matches!(b, PartRef::Eeprom(y) if eq(*x, *y)),
        PartRef::Codec(x) => matches!(b, PartRef::Codec(y) if eq(*x, *y)),
        PartRef::Charger(x) => matches!(b, PartRef::Charger(y) if eq(*x, *y)),
        PartRef::Bluetooth(x) => matches!(b, PartRef::Bluetooth(y) if eq(*x, *y)),
        PartRef::Wlan(x) => matches!(b, PartRef::Wlan(y) if eq(*x, *y)),
        PartRef::CurrentGauge(x) => matches!(b, PartRef::CurrentGauge(y) if eq(*x, *y)),
        PartRef::MmcInterface(x) => matches!(b, PartRef::MmcInterface(y) if eq(*x, *y)),
        PartRef::UsbTransceiver(x) => matches!(b, PartRef::UsbTransceiver(y) if eq(*x, *y)),
        PartRef::UsbController(x) => matches!(b, PartRef::UsbController(y) if eq(*x, *y)),
        PartRef::UsbSupply(x) => matches!(b, PartRef::UsbSupply(y) if eq(*x, *y)),
        PartRef::Amplifier(x) => matches!(b, PartRef::Amplifier(y) if eq(*x, *y)),
        PartRef::KeyController(x) => matches!(b, PartRef::KeyController(y) if eq(*x, *y)),
        PartRef::TouchController(x) => matches!(b, PartRef::TouchController(y) if eq(*x, *y)),
        PartRef::HallSwitch(x) => matches!(b, PartRef::HallSwitch(y) if eq(*x, *y)),
        PartRef::Resistor(x) => matches!(b, PartRef::Resistor(y) if eq(*x, *y)),
    }
}

/// Whether the board fits the component: a node's die, a node's companion part, or a part at some position (as the
/// only part or as one of its alternatives).
fn fits(board: &Board, c: &Component) -> bool {
    board.nodes.iter().any(|n| match c {
        Component::Silicon(s) => core::ptr::eq(n.silicon, *s),
        Component::Companion(p) => n.companions.iter().any(|x| core::ptr::eq(x.part, *p)),
        Component::Part(p) => n
            .parts
            .iter()
            .any(|part| part.fit.parts().iter().any(|q| same_part(q, p))),
    })
}

fn component_name(c: &Component) -> String {
    match c {
        Component::Silicon(s) => format!("silicon {}", s.id),
        Component::Companion(p) => format!("companion {}", p.id),
        Component::Part(_) => String::from("a part"),
    }
}

/// Whether the board keeps its composition rules; `Err` names the first it breaks.
pub fn composition(board: &Board) -> Result<(), String> {
    for rule in board.legality {
        match rule {
            Legality::Pairing { a, b, ev } => {
                if fits(board, a) && !fits(board, b) {
                    return Err(format!(
                        "board {} fits {} without {} ({})",
                        board.id,
                        component_name(a),
                        component_name(b),
                        ev.src()
                    ));
                }
            }
            Legality::Strap { strap, die, ev } => {
                if fits(board, &Component::Part(*strap)) && !fits(board, &Component::Silicon(die)) {
                    return Err(format!(
                        "board {} fits a strap for silicon {} without that die ({})",
                        board.id,
                        die.id,
                        ev.src()
                    ));
                }
            }
            Legality::MinSw { .. } | Legality::HwidRange { .. } | Legality::SoftwareUnsupportedDie { .. } => {}
        }
    }
    Ok(())
}
