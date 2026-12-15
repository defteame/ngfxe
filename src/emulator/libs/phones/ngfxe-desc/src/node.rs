// SPDX-License-Identifier: MPL-2.0

//! Nodes: the processors of a board. A node is one SoC die with its companions, the parts attached to it and the wiring
//! inside it. Its die's SoC line ([`SocKind`](crate::silicon::SocKind)) picks the node crate that builds it, the only
//! dispatch. An auxiliary processor a board promotes to a node (a DSP with its own flash, a Bluetooth module) is a node
//! whose die has its own line, not a second kind of node. Every modelled board has one node; the two-node sketches
//! (APE + CMT) add a node and board links with the same types.

use crate::board::Board;
use crate::companion::uem::UemSetup;
use crate::digest::{DigestRecord, DigestWriter, Key, digest_fields, digest_record};
use crate::fact::Ev;
use crate::keys::KeyWire;
use crate::light::{Light, LightRoute, PmicLight};
use crate::link::Link;
use crate::part::{BuzzerPart, CompanionPart, Part, Role};
use crate::silicon::SiliconRev;

/// How a board sets up one companion part: the family's setup record (the chip-names rule).
#[derive(Clone, Copy, Debug)]
pub enum CompanionSetup {
    /// A UEM-family part's setup.
    Uem(&'static UemSetup),
    /// No setup recorded for this board; the evidence says why. The catalogue refuses the board.
    Unrecorded(Ev),
}

impl CompanionSetup {
    /// Whether the setup puts a thermometer on the companion's A/D (the 5140's NTC), so a face offers a temperature.
    /// Readers ask this, not a lineage's setup record.
    pub const fn has_thermometer(&self) -> bool {
        match self {
            CompanionSetup::Uem(s) => s.thermometer.is_some(),
            CompanionSetup::Unrecorded(_) => false,
        }
    }

    /// The buzzer on the companion's buzzer output, where the setup names one.
    pub const fn buzzer(&self) -> Option<&'static BuzzerPart> {
        match self {
            CompanionSetup::Uem(s) => s.buzzer,
            CompanionSetup::Unrecorded(_) => None,
        }
    }

    /// Which companion outputs light the display and keypad LEDs, in the lineage's vocabulary, with the evidence;
    /// `None` when the routing is unknown or the setup unrecorded. A node without its own light list lights these
    /// ([`crate::light::node_lights`]).
    pub fn light_routing(&self) -> Option<LightRoute> {
        match self {
            CompanionSetup::Uem(s) => {
                let (r, ev) = (s.lights.value()?, s.lights.ev()?);
                Some(LightRoute {
                    display: PmicLight::Uem(r.display),
                    keypad: PmicLight::Uem(r.keypad),
                    ev: *ev,
                })
            }
            CompanionSetup::Unrecorded(_) => None,
        }
    }
}

/// A companion as fitted to a node: the shared, product-free part and the board's setup of it.
#[derive(Clone, Copy, Debug)]
pub struct Companion {
    /// The part.
    pub part: &'static CompanionPart,
    /// The board's setup of it.
    pub setup: CompanionSetup,
}

impl Companion {
    /// The UEM setup, when this is a UEM-family part.
    pub const fn uem_setup(&self) -> Option<&'static UemSetup> {
        match self.setup {
            CompanionSetup::Uem(s) => Some(s),
            CompanionSetup::Unrecorded(_) => None,
        }
    }
}

/// A node of a board.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    /// Its name on the board (`"upp"`): the prefix of its media slots (`upp.nor`) and of its snapshot sections.
    pub id: &'static str,
    /// Its silicon revision; the SoC line picks the node crate.
    pub silicon: &'static SiliconRev,
    /// Its companion parts with the board's setup of each (the PMIC first).
    pub companions: &'static [Companion],
    /// The parts attached to it, each at points of this node.
    pub parts: &'static [&'static Part],
    /// The wiring inside it (SoC pin ↔ companion pin), in the order the models consume it.
    pub links: &'static [Link],
    /// Its lights (an LED, or LEDs lit together) driven by its pins and power-chip outputs, in face order
    /// ([`crate::light`]). Empty: the power chip's display and keypad routing alone ([`crate::light::node_lights`]).
    /// Not in the machine digest: the machine never reads them back.
    pub lights: &'static [Light],
}

impl Node {
    /// The first companion (the node's PMIC).
    pub const fn companion(&self) -> Option<&'static Companion> {
        let c: &'static [Companion] = self.companions;
        c.first()
    }

    /// Every part with each role of its points, in part then point order ([`Attach::role`](crate::part::Attach::role)),
    /// for readers outside the node's family.
    pub fn roles(&self) -> impl Iterator<Item = (&'static Part, Role)> + '_ {
        self.parts.iter().copied().flat_map(|p| p.roles().map(move |r| (p, r)))
    }
}

/// A node with its board, as a node crate's builder receives it (the shape in `ngfxe_emu_core::build`): the die and
/// companions through the node; from the board, its place among the nodes and its keys. Typed references, so a node
/// crate reads descriptors, never a catalogue.
#[derive(Clone, Copy, Debug)]
pub struct ResolvedNode {
    /// The board.
    pub board: &'static Board,
    /// The node.
    pub node: &'static Node,
}

impl ResolvedNode {
    /// The node `id` of `board`; `None` when the board has no such node.
    pub fn of(board: &'static Board, id: &str) -> Option<ResolvedNode> {
        board.node(id).map(|node| ResolvedNode { board, node })
    }

    /// The silicon revision the node is built around.
    pub const fn silicon(&self) -> &'static SiliconRev {
        self.node.silicon
    }

    /// The node's companions with the board's setup of each (the PMIC first).
    pub const fn companions(&self) -> &'static [Companion] {
        self.node.companions
    }

    /// The board's keys wired to this node: each wire with its key's index in the key set (the session's key id), in
    /// set then wire order. A key reaches the node as that index, and the node presses every wire the key has on it.
    pub fn key_wires(&self) -> impl Iterator<Item = (usize, KeyWire)> + '_ {
        self.board
            .keys
            .keys
            .iter()
            .enumerate()
            .flat_map(|(i, k)| k.wires_on(self.node.id).map(move |w| (i, w)))
    }
}

// The machine digest's entries (`crate::digest`).

/// A node without its lights. The die is the record `"kind"`: the value `"soc"`, then the silicon's entries, under the
/// pinned keys.
impl DigestRecord for Node {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        let Node {
            id,
            silicon,
            companions,
            parts,
            links,
            // never read back: worked out from the pins and power-chip registers (saved in their own sections) and
            // again at a restore, so snapshots and dies do not depend on the list (`crate::light`)
            lights: _,
        } = self;
        w.field("id", id);
        w.record(Key::Name("kind"), |w| {
            w.variant("soc");
            silicon.entries(w);
        });
        w.field("companions", companions);
        w.field("parts", parts);
        w.field("links", links);
    }
}

/// `"uem"` and the setup's entries; an unrecorded setup writes its key alone.
impl DigestRecord for CompanionSetup {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            CompanionSetup::Uem(setup) => {
                w.variant("uem");
                setup.entries(w);
            }
            CompanionSetup::Unrecorded(_) => w.variant("unrecorded"),
        }
    }
}

digest_fields!(Companion { part => "part", setup => "setup" });

digest_record!(Node, CompanionSetup);
