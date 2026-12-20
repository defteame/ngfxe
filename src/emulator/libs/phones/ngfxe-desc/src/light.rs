// SPDX-License-Identifier: MPL-2.0

//! A node's lights: each LED, or group of LEDs lit together, driven by the node's pins and its power chip's outputs.
//! Lights are wiring, not a chip: an LED on its own transistor, sunk by a power-chip output, is a row here; no LED
//! driver chip is modelled.
//!
//! **Scoped to a node**: a [`Light`]'s pin is the node's SoC's and its output the node's power chip's (its first
//! companion), so a two-node board's lights are each node's own. The machine concatenates its nodes' lists
//! (`ngfxe_emu_core::surface::PhoneIo::lights`); a face takes the board's ([`board_lights`]).
//!
//! **Sources** ([`LightSource`]), with the 3220's cases:
//!
//! | Source | Level | The 3220's |
//! |---|---|---|
//! | [`LightSource::Output`] | the output's | the display's three white LEDs on DLIGHT |
//! | [`LightSource::OutputLow`] | the share of time the output is low | none (the 7610's display, its LED supply switched on by a low DLIGHT) |
//! | [`LightSource::Pin`] | full while the pin is high | none |
//! | [`LightSource::Gated`] | the output's while the pin is high, else dark | the keypad's pair; the grips' ten LEDs |
//!
//! The 3220's keypad pair is on GenIO 19 behind the display's converter; its grips' ten LEDs are on eight pins under
//! KLIGHT and CALLED2.
//!
//! **An empty list** ([`Node::lights`](crate::node::Node::lights)) means the display and keypad lights on the outputs
//! the power chip's setup routes (`UemSetup::lights`), as on every registered board but the 3220's, the 5140's and the
//! 7610's. [`node_lights`] gives either.
//!
//! **Not in the machine digest** (`crate::digest`): the machine never reads a light back but works it out from the pins
//! and the power chip's registers (saved in their own sections), again at a restore, so snapshots and laid dies do not
//! depend on the list. The saved routing (`UemSetup::lights`) stays in the digest.
//!
//! **An accessory's lights** (the Fun Shell's twelve LEDs) are [`DrawnLight`]s on its literal, drawn by the app alone,
//! never a node's [`Light`]; [`LightKind::Cover`] marks them.

pub use ngfxe_emu_core::surface::LightKind;

use core::fmt;

use crate::board::Board;
use crate::companion::uem::LightOutput;
use crate::fact::{Ev, FactValue};
use crate::node::Node;

/// A power-chip output that lights LEDs, in its lineage's vocabulary (the UEM's on every registered board).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PmicLight {
    /// A UEM-lineage light output.
    Uem(LightOutput),
}

impl FactValue for PmicLight {}

/// The output's name in its lineage's vocabulary (`Dlight`), as findings print it.
impl fmt::Display for PmicLight {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PmicLight::Uem(o) => write!(f, "{o:?}"),
        }
    }
}

/// Which power-chip outputs light a node's display and keypad LEDs: a companion setup's routing
/// ([`CompanionSetup::light_routing`](crate::node::CompanionSetup::light_routing)).
#[derive(Clone, Copy, Debug)]
pub struct LightRoute {
    /// The display LEDs' output.
    pub display: PmicLight,
    /// The keypad LEDs' output.
    pub keypad: PmicLight,
    /// How the routing is known.
    pub ev: Ev,
}

/// A SoC general-purpose pin as `{ bank, line }`, like [`KeyWire::Pin`](crate::keys::KeyWire::Pin): the UPP's GenIO,
/// 16 a bank (GenIO 19 is bank 1, line 3).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LightPin {
    /// The pin's bank.
    pub bank: u8,
    /// The pin in its bank.
    pub line: u8,
}

impl FactValue for LightPin {}

impl LightPin {
    /// The UPP's GenIO pin `n` (16 a bank).
    pub const fn genio(n: u8) -> LightPin {
        LightPin {
            bank: n / 16,
            line: n % 16,
        }
    }
}

/// What drives a light.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LightSource {
    /// A power-chip output; the light's level is the output's.
    Output(PmicLight),
    /// A power-chip output whose low side lights it, as an LED supply a PNP transistor switches on: its level is the
    /// share of time the output is low.
    OutputLow(PmicLight),
    /// A SoC pin: full while high, dark while low.
    Pin(LightPin),
    /// A pin gated by a power-chip output: the output's level while the pin is high, dark while low. An LED on its own
    /// transistor, sunk by the output (a dimmer) or supplied by the output's converter.
    Gated {
        /// The pin switching the LED's transistor.
        pin: LightPin,
        /// The output that dims it.
        output: PmicLight,
    },
}

impl FactValue for LightSource {}

impl LightSource {
    /// The power-chip output the level follows, if any.
    pub const fn output(self) -> Option<PmicLight> {
        match self {
            LightSource::Output(o) | LightSource::OutputLow(o) | LightSource::Gated { output: o, .. } => Some(o),
            LightSource::Pin(_) => None,
        }
    }

    /// The pin that switches the light, if any.
    pub const fn pin(self) -> Option<LightPin> {
        match self {
            LightSource::Pin(p) | LightSource::Gated { pin: p, .. } => Some(p),
            LightSource::Output(_) | LightSource::OutputLow(_) => None,
        }
    }
}

/// The face or edge a light shines from, seen from the front with the phone upright.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Edge {
    /// The front, behind the display or the keys.
    Front,
    /// The left edge.
    Left,
    /// The right edge.
    Right,
    /// The top edge.
    Top,
    /// The bottom edge.
    Bottom,
    /// The back (a camera's flash).
    Back,
}

impl Edge {
    /// The edge's word in a frontend's data (`front`).
    pub const fn word(self) -> &'static str {
        match self {
            Edge::Front => "front",
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
            Edge::Back => "back",
        }
    }
}

impl FactValue for Edge {}

/// Where a light shines: a face or edge and a span along it in percent of its length, from the top (left and right
/// edges, front, back) or from the left (top and bottom edges).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LightPlace {
    /// The face or edge.
    pub edge: Edge,
    /// The span's start, percent.
    pub from: u8,
    /// The span's end, percent (`from <= to <= 100`).
    pub to: u8,
}

impl FactValue for LightPlace {}

impl LightPlace {
    /// The whole front (the display's and the keypad's lights).
    pub const FRONT: LightPlace = LightPlace {
        edge: Edge::Front,
        from: 0,
        to: 100,
    };
}

/// One light of a node: an LED, or the LEDs one source lights together.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Light {
    /// Its name on the board, kebab-case words joined by dots (`grip.upper-left.red`), as the surface, a face and a
    /// report give it. Final once given: a skin's `lights` entry names a light or its group by id.
    pub id: &'static str,
    /// What it is for.
    pub kind: LightKind,
    /// The group it glows with on the picture (`grip.upper-left`): one place's lights (a grip's red and green), which a
    /// skin's `lights` entry can name (`docs/architecture/apps.md#phone-skins`). A light alone is its own group.
    pub group: &'static str,
    /// How many LEDs the source lights together (the 3220's upper greens: two on one pin); 0 if the board does not say.
    pub leds: u8,
    /// Colour at full level, sRGB; `None` for white.
    pub rgb: Option<[u8; 3]>,
    /// Where it shines.
    pub place: LightPlace,
    /// Whether it signals (flashes for a call, a message, a ringing tone's beat), and so lights the stage's Phone
    /// lights (stored `lights`). A board fact, not the kind's: a keypad light breathing for a missed event signals on
    /// some phones only.
    pub signals: bool,
    /// What drives it.
    pub source: LightSource,
    /// How all of it is known.
    pub ev: Ev,
}

impl Light {
    /// The display's light on output `output`, for a node without its own list.
    pub const fn display(output: PmicLight, ev: Ev) -> Light {
        Light {
            id: DISPLAY,
            kind: LightKind::Display,
            group: DISPLAY,
            leds: 0,
            rgb: None,
            place: LightPlace::FRONT,
            signals: false,
            source: LightSource::Output(output),
            ev,
        }
    }

    /// The keypad's light on output `output`, for a node without its own list.
    pub const fn keypad(output: PmicLight, ev: Ev) -> Light {
        Light {
            id: KEYPAD,
            kind: LightKind::Keypad,
            group: KEYPAD,
            leds: 0,
            rgb: None,
            place: LightPlace::FRONT,
            signals: false,
            source: LightSource::Output(output),
            ev,
        }
    }
}

/// An accessory's light the machine never drives (a clip-on cover's), drawn by the app alone: no source, output row,
/// surface level or `Lights` event, and never a node's [`Light`]. It belongs to a part by id; a skin shows it only on a
/// look that wears that part (`ngfxe-skin`'s rule for a part's lights). The catalogue's face carries the fitted
/// accessories' (`BoardFace::drawn_lights`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DrawnLight {
    /// Its name, kebab-case words joined by dots (`fun-shell.led-1`), distinct from every board light and group name.
    pub id: &'static str,
    /// What it is for ([`LightKind::Cover`] for a cover's).
    pub kind: LightKind,
    /// The group it glows with on the picture (`fun-shell`); a light alone is its own group.
    pub group: &'static str,
    /// Colour at full level, sRGB; `None` for white.
    pub rgb: Option<[u8; 3]>,
    /// The part it belongs to (`fun-shell`), by the id a look's `wears` names.
    pub part: &'static str,
    /// How it is known.
    pub ev: Ev,
}

/// The display light's name.
pub const DISPLAY: &str = "display";
/// The keypad light's name.
pub const KEYPAD: &str = "keypad";

/// Whether `id` is a light or group name: kebab-case words joined by single dots (`grip.upper-left.red`). Unlike a
/// connector id ([`crate::connector::is_id`]), a word may begin with a digit (`grip.2`).
pub fn is_id(id: &str) -> bool {
    id.split('.').all(crate::is_kebab)
}

/// The lights of `node`: its own list or, when empty, the display and keypad lights on the outputs its power chip's
/// setup routes to them ([`CompanionSetup::light_routing`](crate::node::CompanionSetup::light_routing); none where the
/// routing is unknown).
pub fn node_lights(node: &Node) -> impl Iterator<Item = Light> + '_ {
    let routed = if node.lights.is_empty() {
        node.companion().and_then(|c| c.setup.light_routing())
    } else {
        None
    };
    let rows = routed.map_or([None, None], |r| {
        [
            Some(Light::display(r.display, r.ev)),
            Some(Light::keypad(r.keypad, r.ev)),
        ]
    });
    node.lights.iter().copied().chain(rows.into_iter().flatten())
}

/// The lights of `board`'s nodes ([`node_lights`]), in the machine's node order.
pub fn board_lights(board: &Board) -> impl Iterator<Item = Light> + '_ {
    board.nodes.iter().copied().flat_map(node_lights)
}

#[cfg(test)]
mod tests {
    use super::{LightPin, LightSource, PmicLight, is_id};
    use crate::companion::uem::LightOutput;

    #[test]
    fn names_and_pins() {
        for ok in [
            "display",
            "keypad",
            "grip.upper-left",
            "grip.upper-left.red",
            "led2",
            "grip.2",
        ] {
            assert!(is_id(ok), "{ok}");
        }
        for bad in [
            "",
            "Grip",
            "grip..left",
            ".grip",
            "grip.",
            "-grip",
            "grip-",
            "grip--left",
            "grip left",
            "grip_l",
        ] {
            assert!(!is_id(bad), "{bad}");
        }
        assert_eq!(LightPin::genio(19), LightPin { bank: 1, line: 3 });
        assert_eq!(LightPin::genio(8), LightPin { bank: 0, line: 8 });
    }

    /// A finding names an output by its lineage's word alone (`Dlight`, not `Uem(Dlight)`).
    #[test]
    fn an_output_is_named_in_its_lineage_s_words() {
        extern crate alloc;
        use alloc::string::ToString;

        for (o, words) in [
            (LightOutput::Dlight, "Dlight"),
            (LightOutput::DlightLevel, "DlightLevel"),
            (LightOutput::Klight, "Klight"),
            (LightOutput::KlightLevel, "KlightLevel"),
            (LightOutput::Called1, "Called1"),
            (LightOutput::Called2, "Called2"),
        ] {
            assert_eq!(PmicLight::Uem(o).to_string(), words);
        }
    }

    /// A light the output's low side lights is on that output, as the routing's checks read it, and on no pin.
    #[test]
    fn a_low_side_is_its_output_s() {
        let dlight = PmicLight::Uem(LightOutput::Dlight);
        let low = LightSource::OutputLow(dlight);
        assert_eq!((low.output(), low.pin()), (Some(dlight), None));
        assert_ne!(low, LightSource::Output(dlight));
    }
}
