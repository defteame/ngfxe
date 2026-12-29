// SPDX-License-Identifier: MPL-2.0

//! The nodes of a board beside its step node ([`beside`]), and the machine over all of them ([`machine_of`]).
//!
//! A board of one node makes a stepped machine. With the feature `joined`, a board of several makes a joined machine
//! (`docs/architecture/machine.md#several-nodes`): the step node first, then the others in the board's order, each
//! node's sections under its id. A node the request declares absent holds its place (the module `absent`, of that
//! feature). Any other is built by its line's node crate from what the request lays for it; a line with no such crate
//! in this build is refused.
//!
//! The board's links join the nodes the machine runs ([`links_of`]). Two are not built, as nothing crosses them: one
//! that ends at an absent node, and one of a kind that a node crate joins no port to
//! (`docs/reference/known-limitations.md`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{Board, Node};
use ngfxe_emu_core::build::{Accel, LaidMedia};
use ngfxe_emu_machine::{Machine, MachineConfig};

use crate::any::AnyNode;
use crate::assemble::AssemblyError;
use crate::build::NodeKnobs;

/// What a node beside the step node is built from, by its id.
pub(crate) type Laid = Vec<(String, (NodeKnobs, LaidMedia))>;

/// The nodes a machine of `board` holds beside its step node `step`, in the board's order, `absent` naming those it
/// runs without and `laid` holding what each other one is built from.
///
/// # Errors
///
/// [`AssemblyError::Nodes`]: `absent` or `laid` names the step node or no node of the board, a node this build cannot
/// run beside a step node, one with nothing laid. Otherwise a node's own refusal.
pub(crate) fn beside(
    board: &'static Board,
    step: &'static Node,
    absent: &[&str],
    mut laid: Laid,
    accel: &Accel,
) -> Result<Vec<(&'static Node, AnyNode)>, AssemblyError> {
    let refuse = |why: String| AssemblyError::Nodes { board: board.id, why };
    for id in absent {
        if board.node(id).is_none() {
            return Err(refuse(format!("it has no node '{id}' to run without")));
        }
        if *id == step.id {
            return Err(refuse(format!("no machine runs without its step node '{id}'")));
        }
    }
    let mut nodes = Vec::new();
    for n in board.nodes.iter().copied().filter(|n| n.id != step.id) {
        let its = laid
            .iter()
            .position(|(id, _)| id == n.id)
            .map(|i| laid.swap_remove(i).1);
        nodes.push((n, place(board, n, absent, its, accel)?));
    }
    if let Some((id, _)) = laid.first() {
        return Err(refuse(format!("it has no node '{id}' beside its step node to lay")));
    }
    Ok(nodes)
}

/// What holds `node`'s place beside the step node, or why this build has nothing to.
fn place(
    board: &'static Board,
    node: &'static Node,
    absent: &[&str],
    laid: Option<(NodeKnobs, LaidMedia)>,
    accel: &Accel,
) -> Result<AnyNode, AssemblyError> {
    let refuse = |why: String| AssemblyError::Nodes { board: board.id, why };
    #[cfg(feature = "joined")]
    {
        if absent.contains(&node.id) {
            if laid.is_some() {
                return Err(refuse(format!(
                    "its node '{}' is declared absent and laid too",
                    node.id
                )));
            }
            return Ok(AnyNode::Absent(alloc::boxed::Box::default()));
        }
        if crate::build::runs_beside(node.silicon.soc) {
            let laid = laid.ok_or_else(|| {
                let why = format!(
                    "the request lays nothing for its node '{}', nor declares it absent",
                    node.id
                );
                refuse(why)
            })?;
            let at = ngfxe_desc::ResolvedNode { board, node };
            return crate::build::beside_node(&at, &ngfxe_emu_core::build::NodeBuildOptions::default(), laid, accel);
        }
    }
    let _ = (absent, laid, accel);
    Err(refuse(format!(
        "its node '{}' is of the {} line, and this build runs no such node beside a step node",
        node.id,
        node.silicon.soc.name()
    )))
}

/// Blank media and default knobs for each node a machine of `board` runs beside `step`.
///
/// # Errors
///
/// As [`crate::build::blank`]; none for a line [`beside`] refuses.
pub(crate) fn blank(board: &'static Board, step: &'static Node, absent: &[&str]) -> Result<Laid, AssemblyError> {
    let mut laid = Laid::new();
    #[cfg(feature = "joined")]
    for node in board.nodes.iter().copied() {
        if node.id != step.id && !absent.contains(&node.id) && crate::build::runs_beside(node.silicon.soc) {
            let (knobs, media, _) = crate::build::blank(&ngfxe_desc::ResolvedNode { board, node })?;
            laid.push((String::from(node.id), (knobs, media)));
        }
    }
    let _ = (board, step, absent, &mut laid);
    Ok(laid)
}

/// `board`'s machine over `node`, its step node, and those `beside` it, configured by `cfg`; `ids` are the nodes' board
/// ids, the step node's first.
#[cfg(feature = "joined")]
pub(crate) fn machine_of(
    board: &'static Board,
    (node, beside): (AnyNode, Vec<AnyNode>),
    ids: &[&str],
    cfg: MachineConfig,
) -> Result<Machine<AnyNode>, AssemblyError> {
    use ngfxe_emu_machine::Layout;

    if beside.is_empty() {
        return Machine::stepped(node, cfg).map_err(AssemblyError::Machine);
    }
    let refuse = |why: String| AssemblyError::Nodes { board: board.id, why };
    let mut nodes = alloc::vec![node];
    nodes.extend(beside);
    let runs: Vec<Option<&'static Node>> = ids
        .iter()
        .zip(&nodes)
        .map(|(id, n)| board.node(id).filter(|_| !matches!(n, AnyNode::Absent(_))))
        .collect();
    let specs = links::links_of(board, &runs, ngfxe_node_upp::TIME_BASE.master_hz()).map_err(refuse)?;
    let links = ngfxe_links::BoardLinks::new(nodes.len(), &specs).map_err(|e| refuse(format!("{e}")))?;
    let cfg = MachineConfig {
        layout: Layout::Tree {
            node_prefixes: ids.iter().copied().map(String::from).collect(),
        },
        ..cfg
    };
    Machine::joined(nodes, alloc::boxed::Box::new(links), cfg).map_err(AssemblyError::Machine)
}

/// `board`'s machine over `node`, configured by `cfg`: this build puts no node beside it.
#[cfg(not(feature = "joined"))]
pub(crate) fn machine_of(
    _board: &'static Board,
    (node, beside): (AnyNode, Vec<AnyNode>),
    _ids: &[&str],
    cfg: MachineConfig,
) -> Result<Machine<AnyNode>, AssemblyError> {
    debug_assert!(beside.is_empty(), "refused before");
    Machine::stepped(node, cfg).map_err(AssemblyError::Machine)
}

/// The links between the nodes of a machine.
#[cfg(feature = "joined")]
mod links {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use ngfxe_desc::{Board, Endpoint, Link, LinkKind, Node};
    use ngfxe_emu_core::NodeId;
    use ngfxe_links::{End, Latency, LinkSpec, UartEnd};

    use crate::build::port_of;

    /// A character's bits on the inter-processor UART: a start bit, eight of data, a stop bit \[C:fw: both ends'
    /// drivers\].
    const BITS: u64 = 10;

    /// The two wake lines' ids and names: to the step node, to a node beside it.
    const WAKES: [(&str, &str); 2] = [
        ("wake-step", "the wake line to the step node"),
        ("wake-beside", "the wake line to the node beside the step node"),
    ];

    /// The analogue lines' ids and names, in the board's order.
    const LINES: [(&str, &str); 2] = [
        ("line-1", "the first analogue line"),
        ("line-2", "the second analogue line"),
    ];

    /// Where a link ends on the machine: its node's index and line.
    fn at(runs: &[Option<&'static Node>], e: &Endpoint) -> Option<(NodeId, &'static Node)> {
        let Endpoint::Node(n, _) = e else { return None };
        let i = runs.iter().position(|r| r.is_some_and(|r| r.id == n.id))?;
        Some((NodeId(u8::try_from(i).ok()?), runs[i]?))
    }

    /// The port at the end of `l` that drives it (`out`) or that it drives.
    fn end(runs: &[Option<&'static Node>], l: &Link, out: bool) -> Option<End> {
        let e = if out { &l.a } else { &l.b };
        let (id, n) = at(runs, e)?;
        Some(End {
            node: id,
            port: port_of(n.silicon.soc, l.kind, out, e.pin())?,
        })
    }

    /// The links of `board` between the nodes `runs`, in the machine's order, `None` an absent one; the master clock at
    /// `master_hz`. One that ends at an absent node or where a node crate joins no port is left out.
    ///
    /// # Errors
    ///
    /// A rate or a delay the board does not know.
    pub(super) fn links_of(
        board: &'static Board,
        runs: &[Option<&'static Node>],
        master_hz: u64,
    ) -> Result<Vec<LinkSpec>, String> {
        let mut specs = Vec::new();
        // the shortest time anything takes on the lines beside the UART: a character of it
        let mut character = None;
        for l in board.links {
            if let LinkKind::Xbus { baud, .. } = l.kind {
                let baud = baud.value().filter(|b| *b != 0);
                let baud = baud.ok_or_else(|| String::from("the rate of its inter-processor UART is not known"))?;
                character = Some(master_hz * BITS / u64::from(baud));
            }
        }
        for l in board.links {
            let (Some(from), Some(to)) = (end(runs, l, true), end(runs, l, false)) else {
                continue;
            };
            let latency = |basis| -> Result<Latency, String> {
                let ticks = character.ok_or_else(|| String::from("it wires a line of a UART it does not have"))?;
                Ok(Latency { ticks, basis })
            };
            match l.kind {
                LinkKind::Xbus { .. } => specs.push(LinkSpec::Uart {
                    id: "xbus",
                    name: "XBUS",
                    a: uart(board, runs, from),
                    b: uart(board, runs, to),
                    least_char: latency("ten bits at the board's rate")?,
                    flow: latency("a character: a transmitter looks at its clear to send before each [S]")?,
                }),
                LinkKind::Wake => {
                    let (id, name) = WAKES[usize::from(to.node.0 != 0)];
                    specs.push(LinkSpec::Net {
                        id,
                        name,
                        from,
                        to,
                        latency: latency("a character [S]")?,
                    });
                }
                LinkKind::NetDelay { ns } => {
                    let ns = ns
                        .value()
                        .ok_or_else(|| String::from("the delay of its reset line is not known"))?;
                    specs.push(LinkSpec::Net {
                        id: "purx",
                        name: "PURX",
                        from,
                        to,
                        latency: Latency {
                            ticks: u64::try_from(u128::from(ns) * u128::from(master_hz) / 1_000_000_000)
                                .map_err(|e| format!("the delay of its reset line: {e}"))?,
                            basis: "the board's delay",
                        },
                    });
                }
                LinkKind::Xabus => specs.push(LinkSpec::Pcm {
                    id: "xabus",
                    name: "XABUS",
                    a: from,
                    b: to,
                    latency: latency("a character of the UART [S]")?,
                }),
                // one receiver a pin, so a board has as many as it wires
                LinkKind::Net(_) => {
                    let (id, name) = LINES
                        .get(specs.iter().filter(|s| matches!(s, LinkSpec::Line { .. })).count())
                        .copied()
                        .ok_or_else(|| String::from("it wires more analogue lines than this build joins"))?;
                    specs.push(LinkSpec::Line {
                        id,
                        name,
                        from,
                        to,
                        latency: latency("a character of the UART [S]")?,
                    });
                }
                // the UART's own, above
                _ => {}
            }
        }
        Ok(specs)
    }

    /// The UART's end at `data`: its flow lines where the board wires them, each driven at its own node.
    fn uart(board: &'static Board, runs: &[Option<&'static Node>], data: End) -> UartEnd {
        let line = |out: bool| {
            let mut lines = board.links.iter().filter(|l| matches!(l.kind, LinkKind::Rts));
            lines.find_map(|l| end(runs, l, out).filter(|e| e.node == data.node))
        };
        UartEnd {
            node: data.node,
            data: data.port,
            rts: line(true).map(|e| e.port),
            cts: line(false).map(|e| e.port),
        }
    }
}
