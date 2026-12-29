// SPDX-License-Identifier: MPL-2.0

//! Level L7: a board, one PCB revision with one HWID range: what an engineer can change without changing an IC (which
//! parts sit on which attachment points, the wiring, the bus clocks and crystals, the legality). A board's id and title
//! may name its product.

use core::fmt;

use crate::clock::ClockGraph;
use crate::connector::Connector;
use crate::digest::{DigestRecord, DigestWriter, Key};
use crate::fact::{Ev, Fact, FactValue};
use crate::keys::Keypad;
use crate::link::Link;
use crate::node::Node;
use crate::part::{BatteryPack, BluetoothPart, BuzzerPart, PartRef, PenPace, Role};
use crate::pose::Pose;
use crate::product::Legality;
use crate::radio::Band;

/// A range of HWIDs as the service documents write them (four digits, `"0901"`).
///
/// An HWID is structured (a RoHS digit, a factory digit, a PWB equivalence), not monotonic: a range is what a bulletin
/// states, compared as digit strings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HwidRange {
    /// The first HWID.
    pub first: &'static str,
    /// The last HWID (equal to `first` for one HWID).
    pub last: &'static str,
}

impl FactValue for HwidRange {}

impl HwidRange {
    /// One HWID.
    pub const fn one(hwid: &'static str) -> Self {
        HwidRange {
            first: hwid,
            last: hwid,
        }
    }

    /// Whether `hwid` lies in the range (four-digit strings compare as numbers).
    pub fn contains(&self, hwid: &str) -> bool {
        self.first <= hwid && hwid <= self.last
    }

    /// Whether both ends are four ASCII digits and `first <= last`.
    pub fn is_well_formed(&self) -> bool {
        let four = |s: &str| s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit());
        four(self.first) && four(self.last) && self.first <= self.last
    }
}

/// One HWID (`0901`), or a range's ends (`0901..0903`).
impl fmt::Display for HwidRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.first == self.last {
            f.write_str(self.first)
        } else {
            write!(f, "{}..{}", self.first, self.last)
        }
    }
}

/// A board.
#[derive(Clone, Copy, Debug)]
pub struct Board {
    /// The id `--board` takes and the machine configuration hash covers (`"rh20-0901"`); never change it.
    pub id: &'static str,
    /// One line, as `--board list` prints it.
    pub title: &'static str,
    /// The HWIDs the service documents give this revision.
    pub hwid: Fact<HwidRange>,
    /// The nodes, in the order the machine builds them.
    pub nodes: &'static [&'static Node],
    /// The links between nodes (none on a one-node board).
    pub links: &'static [Link],
    /// The clocks the board supplies.
    pub clocks: &'static ClockGraph,
    /// The bands it transmits in, from its PA/FEM part (30 surveyed boards have no GSM 900).
    pub bands: Fact<&'static [Band]>,
    /// The machine's step node, which owns the reference clock and the power (one of [`Board::nodes`]).
    pub step_node: &'static Node,
    /// The node whose displays the person sees (one of [`Board::nodes`]).
    pub ui_node: &'static Node,
    /// Every key a script or frontend can press, in script order, with its functions and wires per node
    /// ([`crate::keys`]; [`Keypad::NONE`] where not described). A key's index is its session id, frozen in replay logs.
    pub keys: &'static Keypad,
    /// The battery pack the board is sold with, `None` if none is named (a board fact, not the PMIC setup's).
    pub battery: Option<&'static BatteryPack>,
    /// The phone's current draw while on, in mA, for the battery scenario.
    pub draw_ma: Fact<u32>,
    /// What a build must satisfy to run here (a bulletin's minimum software version for a part) and the composition
    /// rules its parts must keep.
    pub legality: &'static [Legality],
    /// The service bulletins that define this revision, and what each changed.
    pub bulletins: &'static [Ev],
    /// The connectors a person plugs accessories into, in frontend order ([`crate::connector`]); empty where not
    /// described.
    pub connectors: &'static [Connector],
    /// The positions a person brings the phone in ([`crate::pose`]), the one a person starts it in first; empty for a
    /// phone of one shape that is held upright.
    pub poses: &'static [Pose],
}

impl Board {
    /// A node by its id.
    pub fn node(&self, id: &str) -> Option<&'static Node> {
        self.nodes.iter().copied().find(|n| n.id == id)
    }

    /// The phone's buzzer: the first a node's power companion drives; `None` where the board has none described. A
    /// phone with one has two sounds of it to choose from ([`BuzzerPart::soft`], [`BuzzerPart::bright`]).
    pub fn buzzer(&self) -> Option<&'static BuzzerPart> {
        self.nodes
            .iter()
            .flat_map(|n| n.companions)
            .find_map(|c| c.setup.buzzer())
    }

    /// The display a person touches, by its place among the UI node's ([`Role::Display`] in part order): the main one,
    /// where the node has a touch screen's controller ([`Role::Touch`]); `None` on a phone without a touch screen.
    pub fn touch_display(&self) -> Option<u8> {
        self.ui_node
            .roles()
            .any(|(_, role)| matches!(role, Role::Touch { .. }))
            .then_some(0)
    }

    /// How the phone's software reads that display's touch screen; `None` where there is none.
    pub fn pen_pace(&self) -> Option<PenPace> {
        self.ui_node.roles().find_map(|(_, role)| match role {
            Role::Touch { pace } => pace.value(),
            _ => None,
        })
    }

    /// The phone's Bluetooth chip: the first a node fits; `None` where the board has none described.
    pub fn bluetooth(&self) -> Option<&'static BluetoothPart> {
        let fitted = self.nodes.iter().flat_map(|n| n.parts);
        fitted.into_iter().find_map(|p| match p.fit.default_part() {
            Some(PartRef::Bluetooth(b)) => Some(b),
            _ => None,
        })
    }
}

/// The board's machine, with the step and UI nodes by id. Left out: the id (already in the configuration id), the HWIDs
/// and legality (they choose builds and units, never the machine), the connectors (a plug reaches the machine as the
/// board's plug key; only the length of the SIM card's phone book is in, since the card is made with it), the poses (each
/// reaches it as a switch of a node) and the title and bulletins (they document the board).
impl DigestRecord for Board {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        let Board {
            id: _,
            title: _,
            hwid: _,
            nodes,
            links,
            clocks,
            bands,
            step_node,
            ui_node,
            keys,
            battery,
            draw_ma,
            legality: _,
            bulletins: _,
            // the session offers them; a plug reaches the machine as a plug key in `keys` (`crate::connector`)
            connectors,
            // what a frontend shows in each position of a switch the node has whatever the board says of it
            poses: _,
        } = self;
        w.field("nodes", nodes);
        w.field("links", links);
        w.field("clocks", clocks);
        w.field("bands", bands);
        w.text(Key::Name("step-node"), step_node.id);
        w.text(Key::Name("ui-node"), ui_node.id);
        w.field("keys", keys);
        w.field("battery", battery);
        w.field("draw-ma", draw_ma);
        if let Some(names) = crate::connector::sim_names(connectors) {
            w.uint(Key::Name("sim-names"), names.into());
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::string::ToString;

    use super::HwidRange;

    /// One HWID reads as itself, a range as its two ends.
    #[test]
    fn a_range_reads_as_people_write_it() {
        assert_eq!(HwidRange::one("0101").to_string(), "0101");
        let range = HwidRange {
            first: "0101",
            last: "0103",
        };
        assert_eq!(range.to_string(), "0101..0103");
    }
}
