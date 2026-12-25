// SPDX-License-Identifier: MPL-2.0

//! A board's [`Connector`]s, the sockets a person plugs something into, and the [`Accessory`]s each takes.
//! A single physical assembly can contain several independently used sockets.
//!
//! **Ids are final once given**: replay logs, scenarios and the app name them. Connectors are `pop-port`,
//! `charger-jack`, `headset-jack`, `sim` and `cover`. Accessories include `charger`, `headset`, `sim-card` and
//! `usb-cable`, literals in a family's products crate (`shared::accessories`). Both are kebab-case ([`is_id`]).
//!
//! **A connector's points** ([`ConnectorPoint`]) are the lines behind it: a companion pin ([`PointAt::Companion`], a
//! [`CompanionPin`]; [`UemPin`] on UEM boards), a host port ([`PointAt::Port`], the FBUS UART) or the node's USB device
//! controller ([`PointAt::Usb`]). The catalogue checks that a pin accessory's plug key is wired to a companion pin or
//! the USB controller among its connector's points.
//!
//! **Accessory kinds:**
//! - A **pin accessory** ([`AccessoryKind::Pin`]) reaches the machine as the board's plug key of its function (in
//!   [`Board::keys`]). Its whole state is the level of the power-chip input that key holds (the charger's VCHAR, a
//!   basic headset's pull on HEADINT, the SIM card's detect) or the USB controller's supply from the cable, kept in the
//!   machine's own state, so nothing more is saved.
//! - A **SIM card whose phone book is not the built-in card's** ([`AccessoryKind::SimCard`]) is a pin accessory too, in
//!   its holder as any card; the holder's card is made with that many names.
//! - An accessory **with its own model** ([`AccessoryKind::Model`], the 3220's functional cover) is fitted when the
//!   phone is made (`--fit CONNECTOR=ACCESSORY`), its model a part of the machine with its own section; a phone made
//!   without it is unchanged byte for byte. No plug key carries it, and it is never fitted or removed while running.
//! - An **identified accessory** ([`AccessoryKind::Identified`]) names itself on the Pop-Port's accessory line by
//!   class, type and version, which a build's table holds ([`crate::Build::accessory_ids`]). It is fitted at the
//!   Pop-Port when the phone is made; its model is the UPP's accessory-line engine plus the accessory's answers.
//!
//! **Drawn lights** ([`Accessory::drawn_lights`], [`DrawnLight`]) are an accessory's lights the machine never drives
//! (the Fun Shell's twelve LEDs, run by its own processor), each with its part; the app draws them on a look that
//! wears that part.
//!
//! A board's connectors are not in its machine digest (`crate::digest`), like its HWIDs and legality, but for the length of
//! the SIM card's phone book ([`sim_names`]), which the machine is made with.
//!
//! [`Board::keys`]: crate::board::Board::keys

use crate::companion::uem::UemPin;
use crate::fact::{Ev, FactValue};
use crate::keys::{KeyFunction, PmicInput};
use crate::light::DrawnLight;

/// A connector's kind of socket: what a frontend calls it and how it says something is in it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ConnectorKind {
    /// The Pop-Port, Nokia's 2002–2005 system connector: charging pads, the accessory line (ACI), the accessory supply
    /// (Vout), FBUS, the external microphone and earphones.
    PopPort,
    /// A DC charging socket.
    DcJack,
    /// A wired-headset socket with its own plug, analogue audio and headset detection.
    HeadsetJack,
    /// The SIM card holder.
    SimHolder,
    /// A functional cover's contacts: a bus the phone drives, an interrupt line and a switched supply (the 3220's five
    /// pads).
    FunctionalCover,
}

impl ConnectorKind {
    /// The kind's word in a frontend's data (`pop-port`).
    pub const fn word(self) -> &'static str {
        match self {
            ConnectorKind::PopPort => "pop-port",
            ConnectorKind::DcJack => "dc-jack",
            ConnectorKind::HeadsetJack => "headset-jack",
            ConnectorKind::SimHolder => "sim-holder",
            ConnectorKind::FunctionalCover => "functional-cover",
        }
    }

    /// How a frontend says an accessory is in a connector of this kind ("plugged in").
    pub const fn inside(self) -> &'static str {
        match self {
            ConnectorKind::SimHolder => "in the holder",
            ConnectorKind::PopPort | ConnectorKind::DcJack | ConnectorKind::HeadsetJack => "plugged in",
            ConnectorKind::FunctionalCover => "fitted",
        }
    }
}

/// A companion pin, in its lineage's vocabulary (the UEM's on every registered board).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CompanionPin {
    /// A pin of a UEM-lineage power chip.
    Uem(UemPin),
}

impl FactValue for CompanionPin {}

impl CompanionPin {
    /// The power-chip input a key may be wired to at this pin (`KeyWire::Pmic`), tying a pin accessory's plug key to
    /// its connector; `None` if no key can be.
    pub const fn key_input(self) -> Option<PmicInput> {
        match self {
            CompanionPin::Uem(p) => p.key_input(),
        }
    }

    /// Whether this is the power chip's accessory line, where an identified accessory names itself (the UEM's
    /// `HEADINT`, the Pop-Port's ACI line).
    pub const fn is_accessory_line(self) -> bool {
        match self {
            CompanionPin::Uem(p) => matches!(p, UemPin::HeadInt),
        }
    }

    /// Whether this is the power chip's output that switches the accessory supply (the UEMEK's `VOUT`).
    pub const fn is_accessory_supply(self) -> bool {
        match self {
            CompanionPin::Uem(p) => matches!(p, UemPin::Vout),
        }
    }
}

/// Where a line of a connector lands on its node.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PointAt {
    /// A pin of one of the node's companions, as in `Attach::Companion { index, pin }`.
    Companion {
        /// The companion's index in [`Node::companions`](crate::node::Node::companions) (0: the power chip).
        index: u8,
        /// The pin.
        pin: CompanionPin,
    },
    /// A host port of the node, by its name there (`fbus`: the accessory interface's FBUS UART, where `--fbus-tcp`
    /// plugs in).
    Port {
        /// The port's name on the node.
        name: &'static str,
    },
    /// A SoC general-purpose pin, in the SoC's numbering (GenIO *n* on a UPP): the 3220's cover contacts.
    Pin {
        /// The pin's number.
        pin: u8,
    },
    /// The node's USB device controller: the cable's voltage and data lines.
    Usb,
}

impl FactValue for PointAt {}

/// One line of a connector and where it lands.
#[derive(Clone, Copy, Debug)]
pub struct ConnectorPoint {
    /// The line's name in the connector's pinout (`VCHAR`, `ACI`, `FBUS`).
    pub line: &'static str,
    /// The node it reaches, by its id on the board ([`Node::id`](crate::node::Node::id)).
    pub node: &'static str,
    /// Where on the node.
    pub at: PointAt,
    /// How that is known.
    pub ev: Ev,
}

/// What an accessory is to the machine.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum AccessoryKind {
    /// A pin accessory: attached, the board's plug key of this function is in.
    Pin(KeyFunction),
    /// The SIM card, a pin accessory (its plug key takes it out), with a phone book of this many names. A card described as
    /// a [`AccessoryKind::Pin`] has the built-in card's ten. The TIKU node reads it.
    SimCard {
        /// The records of its phone book.
        names: u16,
    },
    /// An accessory with its own model, fitted when the phone is made; the model is its connector kind's on the node (a
    /// functional cover's at [`ConnectorKind::FunctionalCover`]).
    Model,
    /// An accessory with its own model that answers the phone's identification on the Pop-Port's accessory line with
    /// this class, type and version ([`AccessoryIdentity`]).
    Identified {
        /// Its class.
        class: u8,
        /// Its type within the class.
        ty: u8,
        /// Its version.
        version: u8,
    },
}

impl FactValue for AccessoryKind {}

impl AccessoryKind {
    /// A pin accessory's plug-key function; `None` for one with its own model, which no key carries.
    pub const fn function(self) -> Option<KeyFunction> {
        match self {
            AccessoryKind::Pin(f) => Some(f),
            AccessoryKind::SimCard { .. } => Some(KeyFunction::SimOut),
            AccessoryKind::Model | AccessoryKind::Identified { .. } => None,
        }
    }

    /// Whether it has its own model, fitted when the phone is made.
    pub const fn is_model(self) -> bool {
        matches!(self, AccessoryKind::Model | AccessoryKind::Identified { .. })
    }

    /// An identified accessory's identity on the accessory line.
    pub const fn identity(self) -> Option<AccessoryIdentity> {
        match self {
            AccessoryKind::Identified { class, ty, version } => Some(AccessoryIdentity { class, ty, version }),
            AccessoryKind::Pin(_) | AccessoryKind::SimCard { .. } | AccessoryKind::Model => None,
        }
    }
}

/// An identity on the Pop-Port's accessory line: what an identified accessory answers the phone's identification with,
/// and a row of a build's table of known accessories \[C:fw\].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct AccessoryIdentity {
    /// The class.
    pub class: u8,
    /// The type within the class.
    pub ty: u8,
    /// The version.
    pub version: u8,
}

impl FactValue for AccessoryIdentity {}

impl AccessoryIdentity {
    /// Its identity word on the accessory line, `class << 10 | type << 5 | version` (type and version five bits each),
    /// which a session plugs and compares. The model's formula is `ngfxe-part-input`'s `aci::word`, out of a
    /// descriptor's reach; a UPP node test holds the two equal.
    #[must_use]
    pub const fn word(self) -> u16 {
        ((self.class as u16) << 10) | (((self.ty & 0x1F) as u16) << 5) | (self.version & 0x1F) as u16
    }
}

/// The accessory identities a build's firmware knows: its table's rows, read in its image.
#[derive(Clone, Copy, Debug)]
pub struct AccessoryTable {
    /// The rows' identities, in the table's order.
    pub ids: &'static [AccessoryIdentity],
    /// How that is known.
    pub ev: Ev,
}

impl AccessoryTable {
    /// Whether the table holds `id`.
    pub fn holds(&self, id: AccessoryIdentity) -> bool {
        self.ids.contains(&id)
    }
}

/// Something a person attaches at a connector. Literals sit beside a family's connectors (`ngfxe-products-upp`'s
/// `shared::accessories`).
#[derive(Clone, Copy, Debug)]
pub struct Accessory {
    /// Its id, final once given (`charger`).
    pub id: &'static str,
    /// Its name for people (`SIM card`).
    pub title: &'static str,
    /// What it is to the machine.
    pub kind: AccessoryKind,
    /// Its lights the machine never drives, top to bottom where they are a strip; none for most.
    pub drawn_lights: &'static [DrawnLight],
    /// How that is known.
    pub ev: Ev,
}

/// A board's connector, after MAME's slot device: the lines behind it, the accessories it takes and the one in it at
/// power-on.
#[derive(Clone, Copy, Debug)]
pub struct Connector {
    /// Its id, final once given (`pop-port`).
    pub id: &'static str,
    /// What kind of socket it is.
    pub kind: ConnectorKind,
    /// The lines behind it.
    pub points: &'static [ConnectorPoint],
    /// The accessories it takes, in a frontend's order.
    pub options: &'static [&'static Accessory],
    /// The accessory in it when the phone is made (one of [`Connector::options`]), or `None` for empty. The SIM card is
    /// in its holder unless a session passes `--sim none`.
    pub default: Option<&'static Accessory>,
    /// How that is known.
    pub ev: Ev,
}

impl Connector {
    /// The accessory `id` among the connector's options.
    pub fn option(&self, id: &str) -> Option<&'static Accessory> {
        self.options.iter().copied().find(|a| a.id == id)
    }

    /// Whether the connector takes the accessory `id`.
    pub fn takes(&self, id: &str) -> bool {
        self.option(id).is_some()
    }
}

/// The connector `id` among `connectors` (a board's).
pub fn find<'a>(connectors: &'a [Connector], id: &str) -> Option<&'a Connector> {
    connectors.iter().find(|c| c.id == id)
}

/// The names the phone book of the card in the SIM holder among `connectors` has; `None` where the description leaves it
/// to the built-in card.
pub fn sim_names(connectors: &[Connector]) -> Option<u16> {
    let holder = connectors.iter().find(|c| c.kind == ConnectorKind::SimHolder)?;
    match holder.default?.kind {
        AccessoryKind::SimCard { names } => Some(names),
        _ => None,
    }
}

/// The connectors among `connectors` that take the accessory `id`, in order.
pub fn taking<'a>(connectors: &'a [Connector], id: &'a str) -> impl Iterator<Item = &'a Connector> + 'a {
    connectors.iter().filter(move |c| c.takes(id))
}

/// Whether `s` has the form of a connector or accessory id: kebab-case, a letter first.
pub const fn is_id(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b[0].is_ascii_lowercase() && crate::is_kebab(s)
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec::Vec;

    use super::*;

    static CHARGER: Accessory = Accessory {
        id: "charger",
        title: "Charger",
        kind: AccessoryKind::Pin(KeyFunction::Charger),
        drawn_lights: &[],
        ev: Ev::c("a test"),
    };
    static CARD: Accessory = Accessory {
        id: "sim-card",
        title: "SIM card",
        kind: AccessoryKind::Pin(KeyFunction::SimOut),
        drawn_lights: &[],
        ev: Ev::c("a test"),
    };
    static CONNECTORS: [Connector; 2] = [
        Connector {
            id: "charger-jack",
            kind: ConnectorKind::DcJack,
            points: &[ConnectorPoint {
                line: "VCHAR",
                node: "upp",
                at: PointAt::Companion {
                    index: 0,
                    pin: CompanionPin::Uem(UemPin::Vchar),
                },
                ev: Ev::c("a test"),
            }],
            options: &[&CHARGER],
            default: None,
            ev: Ev::c("a test"),
        },
        Connector {
            id: "sim",
            kind: ConnectorKind::SimHolder,
            points: &[],
            options: &[&CARD],
            default: Some(&CARD),
            ev: Ev::c("a test"),
        },
    ];

    /// Connectors and their options are found by id; the connectors taking an accessory come in order.
    #[test]
    fn connectors_and_their_options_are_found_by_id() {
        let jack = find(&CONNECTORS, "charger-jack").expect("the jack");
        assert!(jack.takes("charger") && !jack.takes("sim-card"));
        // a card with a longer phone book is a pin accessory all the same
        static LONG: Accessory = Accessory {
            kind: AccessoryKind::SimCard { names: 100 },
            ..CARD
        };
        static HOLDER: [Connector; 1] = [Connector {
            options: &[&LONG],
            default: Some(&LONG),
            ..CONNECTORS[1]
        }];
        assert_eq!((sim_names(&CONNECTORS), sim_names(&HOLDER)), (None, Some(100)));
        assert_eq!(LONG.kind.function(), CARD.kind.function());
        assert_eq!(jack.option("charger").map(|a| a.title), Some("Charger"));
        assert!(find(&CONNECTORS, "pop-port").is_none());
        assert_eq!(
            taking(&CONNECTORS, "sim-card").map(|c| c.id).collect::<Vec<_>>(),
            ["sim"]
        );
        assert_eq!(taking(&CONNECTORS, "headset").count(), 0);
        assert_eq!(CARD.kind.function(), Some(KeyFunction::SimOut));
        // a pin's key input: the charger's VCHAR is the charger key's input
        assert_eq!(CompanionPin::Uem(UemPin::Vchar).key_input(), Some(PmicInput::Charger));
        assert_eq!(
            (ConnectorKind::SimHolder.inside(), ConnectorKind::DcJack.word()),
            ("in the holder", "dc-jack")
        );
        // a model accessory: no key carries it
        let cover = AccessoryKind::Model;
        assert!(cover.is_model() && cover.function().is_none() && !CARD.kind.is_model());
        assert_eq!(
            (
                ConnectorKind::FunctionalCover.word(),
                ConnectorKind::FunctionalCover.inside()
            ),
            ("functional-cover", "fitted")
        );
    }

    /// Ids are kebab-case, a letter first.
    #[test]
    fn an_id_is_kebab_case() {
        for ok in ["pop-port", "charger-jack", "sim", "sim-card", "hs-1c", "a1"] {
            assert!(is_id(ok), "{ok}");
        }
        for bad in [
            "",
            "Pop-Port",
            "pop_port",
            "-sim",
            "sim-",
            "pop--port",
            "1sim",
            "pop port",
        ] {
            assert!(!is_id(bad), "{bad}");
        }
    }
}
