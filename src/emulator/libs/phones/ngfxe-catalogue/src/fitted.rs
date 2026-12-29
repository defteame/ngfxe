// SPDX-License-Identifier: MPL-2.0

//! The positions of a board where interchangeable parts may be fitted ([`Fitment::Alternatives`]), each by a stable
//! key, with its parts' ids and the default. A kept phone pins them when it is made, so a later default does not move
//! it.
//!
//! **The key** is `<node id>.<reference designator>` (`upp.I004`), or `<node id>.part<n>` (the position's index among
//! the node's parts) where no source names the designator (RM-37's display module). **A part's id** is what a session
//! takes for it (`--lcd lds172`). Only parts with an id are listed; a position whose alternatives have none (a memory
//! package) is a fact of the board, not a choice.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{Board, Fitment, PartRef};

/// A position of a board with interchangeable parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternative {
    /// Its key: `<node id>.<reference designator>` or `<node id>.part<n>`.
    pub key: String,
    /// The parts that may be fitted there, by id, in the descriptor's order.
    pub parts: Vec<&'static str>,
    /// The part a machine fits unless told otherwise.
    pub default: &'static str,
    /// A display module: a session fits another with `--lcd`.
    pub display: bool,
}

/// A part's id, as a session takes it; `None` for a kind a session cannot be told to fit.
pub const fn part_id(p: &PartRef) -> Option<&'static str> {
    match p {
        PartRef::Panel(x) => Some(x.id),
        PartRef::CameraHwa(x) => Some(x.id),
        PartRef::Mem(_)
        | PartRef::CameraModule(_)
        | PartRef::Ir(_)
        | PartRef::Fm(_)
        | PartRef::Compass(_)
        | PartRef::Nand(_)
        | PartRef::Rf(_)
        | PartRef::Eeprom(_)
        | PartRef::Codec(_)
        | PartRef::Charger(_)
        | PartRef::Bluetooth(_)
        | PartRef::Wlan(_)
        | PartRef::CurrentGauge(_)
        | PartRef::MmcInterface(_)
        | PartRef::UsbTransceiver(_)
        | PartRef::UsbController(_)
        | PartRef::UsbSupply(_)
        | PartRef::Amplifier(_)
        | PartRef::KeyController(_)
        | PartRef::TouchController(_)
        | PartRef::HallSwitch(_)
        | PartRef::Resistor(_) => None,
    }
}

/// Every position of `board` with interchangeable parts that have ids, in its nodes' and parts' order.
pub fn alternatives(board: &Board) -> Vec<Alternative> {
    let mut out = Vec::new();
    for node in board.nodes {
        for (n, part) in node.parts.iter().enumerate() {
            let Fitment::Alternatives { parts, .. } = part.fit else {
                continue;
            };
            let ids: Option<Vec<&'static str>> = parts.iter().map(part_id).collect();
            let (Some(ids), Some(default)) = (ids, part.fit.default_part().as_ref().and_then(part_id)) else {
                continue;
            };
            let key = match part.refdes.value() {
                Some(r) => format!("{}.{r}", node.id),
                None => format!("{}.part{n}", node.id),
            };
            out.push(Alternative {
                key,
                parts: ids,
                default,
                display: parts.iter().all(|p| matches!(p, PartRef::Panel(_))),
            });
        }
    }
    out
}
