// SPDX-License-Identifier: MPL-2.0

//! The board's surface ([`BoardSurface`]), built at assembly. The session reaches the surface through it and the
//! machine (`ngfxe_emu_core::surface`, `ngfxe_emu_core::inspect`), never through node 0 or a node's types.
//!
//! Each built node declares the parts it answers (`PhoneIo::answers`); there is no board table. A board on which two
//! nodes declare one part is refused ([`TwoAnswers`]). A sensor's reading goes to the node that answers the supply
//! ([`BoardSurface::sensor_node`]). On every registered board one node answers all.
//!
//! Names: a node's medium or inspector path is local (`nor`, `dsp`); on the board it is `<node id>.<local>` (`upp.nor`,
//! `upp.dsp`).
//!
//! Keys belong to the board (`Board.keys`) and are wired to nodes by id: [`BoardSurface::nodes`] routes a key to the
//! nodes that must see it (`ngfxe_desc::Key::nodes_among`), and each node resolves its own wires from the key's index.
//!
//! The typed tables, in the machine's node order, map the ids a frontend uses to a node and what it holds: a host link
//! (`LinkId`) to `(node, host port)`, a media slot to `(node, medium)`, a connector (`ConnectorId`) to each accessory
//! it takes with its plug key and that key's nodes. Parts wired to a die's pins (a camera's bus, keys on GPIO lines, an
//! amplifier's enable) are the node's own wiring, never in these tables.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{Board, KeyFunction, Node};
use ngfxe_emu_core::surface::{HostPort, PhoneIo, PortKind, SurfaceParts};

/// What one built node declares of the surface, read from its `PhoneIo` at assembly and fixed from then on. Displays
/// are mapped by `Machine::display`.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct Declared {
    /// The scalar parts it answers (`PhoneIo::answers`).
    pub(crate) answers: SurfaceParts,
    /// Its host ports, in its order (`PhoneIo::host_ports`).
    pub(crate) ports: Vec<HostPort>,
    /// Its media's local names, in its order (`PhoneIo::medium`).
    pub(crate) media: Vec<&'static str>,
}

impl Declared {
    /// What `node` declares.
    #[must_use]
    pub(crate) fn of<N: PhoneIo + ?Sized>(node: &N) -> Declared {
        let mut ports = Vec::new();
        node.host_ports(&mut ports);
        Declared {
            answers: node.answers(),
            ports,
            media: (0..node.media())
                .filter_map(|i| node.medium(i))
                .map(|m| m.name)
                .collect(),
        }
    }

    /// A node that answers `answers` and declares nothing else (for tests).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn answering(answers: SurfaceParts) -> Declared {
        Declared {
            answers,
            ..Declared::default()
        }
    }
}

/// A host link of the board.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct HostLink {
    /// The node's index in the machine.
    pub node: usize,
    /// The host port's number on the node.
    pub port: usize,
    /// The port's name on the node.
    pub name: &'static str,
    /// What the port is.
    pub kind: PortKind,
}

/// A socket of the board that takes accessories (the charger's jack, the Pop-Port, the SIM holder).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Connector {
    /// Its id on the board (`charger-jack`, `pop-port`, `sim`).
    pub id: &'static str,
    /// The accessories it takes, in its order (the catalogue refuses an accessory no key carries).
    pub plugs: Vec<Plug>,
}

/// An accessory a connector takes, with its plug key.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Plug {
    /// The accessory's id (`charger`).
    pub accessory: &'static str,
    /// The plug key's function (`KeyFunction::Charger`, `Headset`, `SimOut`).
    pub function: KeyFunction,
    /// The plug key's index in the board's key set.
    pub key: u16,
    /// The nodes the key is wired to, in the machine's order.
    pub nodes: Vec<usize>,
}

impl Connector {
    /// The plug for `accessory`, if the connector takes it.
    #[must_use]
    pub fn plug(&self, accessory: &str) -> Option<&Plug> {
        self.plugs.iter().find(|p| p.accessory == accessory)
    }
}

/// A board path, `<node id>.<local>` (`upp.nor`, `upp.dsp`).
fn board_path(node: &str, local: &str) -> String {
    format!("{node}.{local}")
}

/// The board's surface: its names for the machine's nodes, media and inspectors, and which node answers each part.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BoardSurface {
    /// Each node's board id, in the machine's order.
    nodes: Vec<&'static str>,
    /// The parts each node declared, in the machine's order.
    answers: Vec<SurfaceParts>,
    /// The nodes' host ports, in the machine's order.
    links: Vec<HostLink>,
    /// Board slot name → (node, medium).
    media: Vec<(String, usize, usize)>,
    /// `ConnectorId` → its accessories.
    connectors: Vec<Connector>,
}

/// A board refused because two nodes declare one scalar part of its surface.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct TwoAnswers {
    /// The board id.
    pub board: &'static str,
    /// The part's name (`SurfaceParts::EACH`).
    pub part: &'static str,
    /// The two nodes' board ids, in the machine's order.
    pub nodes: [&'static str; 2],
}

impl core::fmt::Display for TwoAnswers {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "board {}: {} is answered by two nodes, {} and {} -- a part of the user's surface is answered by the one \
             node that models it",
            self.board, self.part, self.nodes[0], self.nodes[1]
        )
    }
}

impl core::error::Error for TwoAnswers {}

impl BoardSurface {
    /// The surface of `board` from its built nodes, in the machine's order, and what each declares.
    ///
    /// # Errors
    ///
    /// [`TwoAnswers`]: two nodes declare one part (a battery, a SIM holder or a vibra belongs to one node; the tone is
    /// each node's that sounds).
    pub(crate) fn of(board: &Board, built: &[(&'static Node, Declared)]) -> Result<BoardSurface, TwoAnswers> {
        let nodes: Vec<&'static str> = built.iter().map(|(n, _)| n.id).collect();
        let answers: Vec<SurfaceParts> = built.iter().map(|(_, d)| d.answers).collect();
        if let Some((_, part, a, b)) = SurfaceParts::twice(&answers) {
            return Err(TwoAnswers {
                board: board.id,
                part,
                nodes: [nodes[a], nodes[b]],
            });
        }
        let mut links = Vec::new();
        let mut media = Vec::new();
        for (n, (node, d)) in built.iter().enumerate() {
            links.extend(d.ports.iter().enumerate().map(|(port, p)| HostLink {
                node: n,
                port,
                name: p.name,
                kind: p.kind,
            }));
            media.extend(d.media.iter().enumerate().map(|(i, m)| (board_path(node.id, m), n, i)));
        }
        let connectors = board
            .connectors
            .iter()
            .map(|c| Connector {
                id: c.id,
                plugs: c
                    .options
                    .iter()
                    .filter_map(|a| {
                        let function = a.kind.function()?;
                        let (k, key) = board.keys.with(function)?;
                        Some(Plug {
                            accessory: a.id,
                            function,
                            key: u16::try_from(k).ok()?,
                            nodes: key.nodes_among(&nodes).collect(),
                        })
                    })
                    .collect(),
            })
            .collect();
        Ok(BoardSurface {
            nodes,
            answers,
            links,
            media,
            connectors,
        })
    }

    /// The host link whose port the nodes name `port` (`LinkId::port`: `fbus`, `ir`, `bt`, `usb`); the first, where two
    /// do.
    #[must_use]
    pub fn link(&self, port: &str) -> Option<HostLink> {
        self.links.iter().find(|l| l.name == port).copied()
    }

    /// Media slot `slot` (`upp.nor`) as (node, medium).
    #[must_use]
    pub fn medium(&self, slot: &str) -> Option<(usize, usize)> {
        self.media.iter().find(|(s, _, _)| s == slot).map(|(_, n, i)| (*n, *i))
    }

    /// The board's media slots, in the machine's order.
    pub fn media_slots(&self) -> impl Iterator<Item = &str> {
        self.media.iter().map(|(s, _, _)| s.as_str())
    }

    /// The board's connectors, in its order.
    #[must_use]
    pub fn connectors(&self) -> &[Connector] {
        &self.connectors
    }

    /// Connector `id` (`ConnectorId`).
    #[must_use]
    pub fn connector(&self, id: &str) -> Option<&Connector> {
        self.connectors.iter().find(|c| c.id == id)
    }

    /// The node that answers one `part` (e.g. `SurfaceParts::SUPPLY`).
    #[must_use]
    pub fn answering(&self, part: SurfaceParts) -> Option<usize> {
        SurfaceParts::answering(&self.answers, part)
    }

    /// Node `i`'s id on the board.
    #[must_use]
    pub fn node_id(&self, i: usize) -> Option<&'static str> {
        self.nodes.get(i).copied()
    }

    /// The nodes' board ids, in the machine's order; a key's wire names its node by this id.
    #[must_use]
    pub fn nodes(&self) -> &[&'static str] {
        &self.nodes
    }

    /// The node a sensor's reading goes to: the one answering the supply, whose power chip reads the sensors (the UEM's
    /// A/D channels); node 0 if none does.
    #[must_use]
    pub fn sensor_node(&self) -> usize {
        self.answering(SurfaceParts::SUPPLY).unwrap_or(0)
    }

    /// A node's local name on the board: `<node id>.<local>` (`upp.nor`, `upp.dsp`).
    #[must_use]
    pub fn qualify(&self, node: usize, local: &str) -> String {
        board_path(self.node_id(node).unwrap_or("?"), local)
    }

    /// A board path split into node and local path (`upp.dsp` → `(0, "dsp")`).
    #[must_use]
    pub fn resolve<'p>(&self, path: &'p str) -> Option<(usize, &'p str)> {
        let (id, local) = path.split_once('.')?;
        self.nodes.iter().position(|n| *n == id).map(|i| (i, local))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::boxed::Box;

    /// On every registered board one node answers every part, under its id.
    #[test]
    fn a_registered_board_is_one_node_answering_everything() {
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            let node = b.step_node;
            let id = node.id;
            let s = BoardSurface::of(b, &[(node, Declared::answering(SurfaceParts::ALL))])
                .expect("one node, one answer a part");
            assert!(
                SurfaceParts::EACH.iter().all(|(p, _)| s.answering(*p) == Some(0)),
                "{}",
                b.id
            );
            assert_eq!((s.nodes(), s.sensor_node()), (&[id][..], 0), "{}", b.id);
            // every key of the board is routed to that node, or to another of the board's own
            let own: Vec<_> = b.nodes.iter().map(|n| n.id).collect();
            for k in b.keys.keys {
                let here = k.nodes_among(s.nodes()).eq([0]);
                assert!(here || k.nodes_among(&own).next().is_some(), "{}: {}", b.id, k.name);
            }
            assert_eq!(s.qualify(0, "nor"), alloc::format!("{id}.nor"), "{}", b.id);
            assert_eq!(s.resolve(&alloc::format!("{id}.dsp")), Some((0, "dsp")), "{}", b.id);
            assert_eq!(s.resolve("ape.dsp"), None);
            assert_eq!(s.resolve(id), None);
        }
    }

    /// A two-node phone (the catalog's `dct4/7710-rm12`): a modem node `cmt` and an application node `ape`, copies of a
    /// registered node. Each part belongs to the node that declares it, wherever it stands; a part both declare refuses
    /// the board.
    #[test]
    fn a_two_node_boards_parts_are_the_nodes_that_answer_them() {
        let b = ngfxe_catalogue::CATALOGUE.boards().next().expect("a board");
        let one = *b.step_node;
        let cmt: &'static Node = Box::leak(Box::new(Node { id: "cmt", ..one }));
        let ape: &'static Node = Box::leak(Box::new(Node { id: "ape", ..one }));
        let two = Board {
            nodes: Box::leak(Box::new([cmt, ape])),
            step_node: cmt,
            ui_node: ape,
            ..*b
        };
        let modem = SurfaceParts::POWERED
            .with(SurfaceParts::VIBRA)
            .with(SurfaceParts::HEADSET)
            .with(SurfaceParts::SUPPLY)
            .with(SurfaceParts::SIM)
            .with(SurfaceParts::NETWORK);
        let face = SurfaceParts::TONE;
        let s = BoardSurface::of(
            &two,
            &[(cmt, Declared::answering(modem)), (ape, Declared::answering(face))],
        )
        .expect("each part once");
        assert_eq!(
            (s.answering(SurfaceParts::SUPPLY), s.answering(SurfaceParts::VIBRA)),
            (Some(0), Some(0))
        );
        assert_eq!(s.answering(SurfaceParts::TONE), Some(1));
        assert_eq!((s.nodes(), s.sensor_node()), (&["cmt", "ape"][..], 0));
        assert_eq!(s.qualify(1, "mdoc"), "ape.mdoc");
        assert_eq!(s.resolve("cmt.dsp"), Some((0, "dsp")));
        assert_eq!(s.resolve("ape.dsp"), Some((1, "dsp")));
        // swapped: the parts and the sensor's reading follow the nodes
        let t = BoardSurface::of(
            &two,
            &[(ape, Declared::answering(face)), (cmt, Declared::answering(modem))],
        )
        .expect("each part once");
        assert_eq!((t.answering(SurfaceParts::SUPPLY), t.sensor_node()), (Some(1), 1));
        // both sound, as a phone whose telephone and applications each have a codec: no refusal
        let sounds = [(cmt, modem.with(SurfaceParts::TONE)), (ape, face)].map(|(n, a)| (n, Declared::answering(a)));
        assert!(BoardSurface::of(&two, &sounds).is_ok());
        // no node answers the supply: the sensor's reading goes to node 0
        let bare = BoardSurface::of(
            &two,
            &[
                (cmt, Declared::answering(SurfaceParts::NETWORK)),
                (ape, Declared::answering(face)),
            ],
        )
        .expect("each part once");
        assert_eq!((bare.answering(SurfaceParts::SUPPLY), bare.sensor_node()), (None, 0));
        // both declare the supply: refused
        let twice = BoardSurface::of(
            &two,
            &[
                (cmt, Declared::answering(modem)),
                (ape, Declared::answering(face.with(SurfaceParts::SUPPLY))),
            ],
        )
        .expect_err("two answers");
        assert_eq!((twice.part, twice.nodes), ("the supply", ["cmt", "ape"]));
        assert_eq!(
            alloc::format!("{twice}"),
            alloc::format!(
                "board {}: the supply is answered by two nodes, cmt and ape -- a part of the user's surface is \
                 answered by the one node that models it",
                b.id
            )
        );
        // several parts twice: the first in order is named
        let all = BoardSurface::of(
            &two,
            &[
                (ape, Declared::answering(SurfaceParts::ALL)),
                (cmt, Declared::answering(SurfaceParts::ALL)),
            ],
        )
        .expect_err("two answers");
        assert_eq!((all.part, all.nodes), ("the outputs' power", ["ape", "cmt"]));
        // the assembly refuses it the same way
        let refused = crate::AssemblyError::Surface(twice);
        assert_eq!(alloc::format!("{refused}"), alloc::format!("{twice}"));
    }

    /// The typed tables map each id to its node and what it holds, in the machine's order, and each accessory to its
    /// plug key and nodes.
    #[test]
    fn the_tables_name_each_node_and_its_own() {
        let b = ngfxe_catalogue::CATALOGUE.boards().next().expect("a board");
        let one = *b.step_node;
        let cmt: &'static Node = Box::leak(Box::new(Node { id: "cmt", ..one }));
        let ape: &'static Node = Box::leak(Box::new(Node { id: "ape", ..one }));
        let two = Board {
            nodes: Box::leak(Box::new([cmt, ape])),
            step_node: cmt,
            ui_node: ape,
            ..*b
        };
        let uart = |name| HostPort {
            name,
            kind: PortKind::Uart,
        };
        let modem = Declared {
            answers: SurfaceParts::SUPPLY,
            ports: alloc::vec![uart("fbus")],
            media: alloc::vec!["nor"],
        };
        let face = Declared {
            answers: SurfaceParts::TONE,
            ports: alloc::vec![uart("usb")],
            media: alloc::vec!["nor", "mdoc"],
        };
        let s = BoardSurface::of(&two, &[(cmt, modem), (ape, face)]).expect("each part once");
        let link = |name| s.link(name).map(|l| (l.node, l.port, l.name));
        assert_eq!(
            (link("fbus"), link("usb"), link("ir")),
            (Some((0, 0, "fbus")), Some((1, 0, "usb")), None)
        );
        assert_eq!(s.media_slots().collect::<Vec<_>>(), ["cmt.nor", "ape.nor", "ape.mdoc"]);
        assert_eq!(
            (s.medium("ape.mdoc"), s.medium("cmt.nor"), s.medium("upp.nor")),
            (Some((1, 1)), Some((0, 0)), None)
        );
        // the copies' ids are on no wire, so the plug key reaches no node
        let charger = s
            .connector("charger-jack")
            .and_then(|c| c.plug("charger"))
            .expect("the charger at its jack");
        assert_eq!(
            (charger.function, b.keys.keys[usize::from(charger.key)].name),
            (KeyFunction::Charger, "charger")
        );
        assert!(charger.nodes.is_empty());
        assert!(s.connector("cover").is_none() && s.connector("pop-port").is_some_and(|c| c.plug("charger").is_none()));
        // a registered board: its one node has the plugs
        let node = b.step_node;
        let one = BoardSurface::of(b, &[(node, Declared::answering(SurfaceParts::ALL))]).expect("one node");
        assert_eq!(
            one.connectors().iter().map(|c| c.id).collect::<Vec<_>>(),
            ["charger-jack", "pop-port", "sim"]
        );
        assert!(
            one.connector("sim")
                .and_then(|c| c.plug("sim-card"))
                .is_some_and(|p| p.function == KeyFunction::SimOut && p.nodes == [0])
        );
    }
}
