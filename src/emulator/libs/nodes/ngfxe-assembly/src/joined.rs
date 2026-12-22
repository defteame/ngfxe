// SPDX-License-Identifier: MPL-2.0

//! The nodes of a board beside its step node ([`beside`]), and the machine over all of them ([`machine_of`]).
//!
//! A board of one node makes a stepped machine. With the feature `joined`, a board of several makes a joined machine
//! (`docs/architecture/machine.md#several-nodes`): the step node first, then the others in the board's order, each
//! node's sections under its id. A node the request declares absent holds its place (the module `absent`, of that
//! feature). Any other node beside the step node is refused, as no node crate of this build runs one there, and so is a
//! board with a link between two nodes it runs, as no node crate lists the ports it joins. A link that ends at an
//! absent node is not built: nothing ever crosses it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{Board, Endpoint, Link, Node};
use ngfxe_emu_machine::{Machine, MachineConfig};

use crate::any::AnyNode;
use crate::assemble::AssemblyError;

/// The nodes a machine of `board` holds beside its step node `step`, in the board's order, `absent` naming those it
/// runs without.
///
/// # Errors
///
/// [`AssemblyError::Nodes`]: `absent` names the step node or no node of the board, a node this build cannot run beside
/// a step node, or a link between two nodes the machine runs.
pub(crate) fn beside(
    board: &'static Board,
    step: &'static Node,
    absent: &[&str],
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
    let others = board.nodes.iter().copied().filter(|n| n.id != step.id);
    let nodes = others.map(|n| place(n, absent).map(|a| (n, a)).map_err(refuse));
    let nodes = nodes.collect::<Result<Vec<_>, _>>()?;
    if board.links.iter().any(|l| !ends_absent(l, absent)) && !nodes.is_empty() {
        return Err(refuse(String::from(
            "no node crate of this build lists the ports the links between its nodes join",
        )));
    }
    Ok(nodes)
}

/// Whether an end of `link` is a node of `absent`.
fn ends_absent(link: &Link, absent: &[&str]) -> bool {
    [&link.a, &link.b]
        .into_iter()
        .any(|e| matches!(e, Endpoint::Node(n, _) if absent.contains(&n.id)))
}

/// What holds `node`'s place beside the step node, or why this build has nothing to.
fn place(node: &Node, absent: &[&str]) -> Result<AnyNode, String> {
    #[cfg(feature = "joined")]
    if absent.contains(&node.id) {
        return Ok(AnyNode::Absent(alloc::boxed::Box::default()));
    }
    let _ = absent;
    Err(format!(
        "its node '{}' is of the {} line, and this build runs no such node beside a step node",
        node.id,
        node.silicon.soc.name()
    ))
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
    let mut nodes = alloc::vec![node];
    nodes.extend(beside);
    let links = ngfxe_links::BoardLinks::new(nodes.len(), &[]).map_err(|e| AssemblyError::Nodes {
        board: board.id,
        why: format!("{e}"),
    })?;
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
