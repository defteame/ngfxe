// SPDX-License-Identifier: MPL-2.0

//! What the node's tests share: a node built from a registered board on a blank die and handed a quiet network
//! (`net`), stepped one instruction at a time, a program laid in PDRAM with the CPU reset at it, and the node's
//! sections carried into a twin. The machine that runs the node is tested in `ngfxe-assembly`, which this layer does
//! not reach.

#![allow(dead_code, reason = "each test file uses its own part of the fixture")]

pub(crate) mod net;
pub(crate) mod radio;
pub(crate) mod tone;
pub(crate) mod two;

use ngfxe_catalogue::{FirmwareIdentity, resolve};
use ngfxe_emu_core::build::{Accel, BootState, LaidMedia, NodeBuildOptions, NodeRefusal};
use ngfxe_emu_core::{AgentId, Node, SectionName, StepNode, Time};
use ngfxe_emu_state::{Visit, VisitError, Visitor};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::board::{BoardFacts, board_facts};
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::surface::NOR;

/// The facts of a registered board.
pub(crate) fn facts(board: &str) -> BoardFacts {
    let r = resolve(&FirmwareIdentity::default(), Some(board)).expect("a registered board");
    board_facts(r.board, r.node, r.silicon, r.companion).expect("the board's facts")
}

/// A node from `bf` on a blank die (all `0xFF`), the CPU reset at `entry`, with the default cell on the air.
pub(crate) fn node_from(bf: &BoardFacts, o: &UppOptions, entry: u32) -> UppNode {
    node_on(bf, o, net::Quiet::on(), entry)
}

/// Why the node refuses `bf`.
pub(crate) fn refused(bf: &BoardFacts, entry: u32) -> String {
    built(bf, &UppOptions::default(), net::Quiet::on(), entry)
        .err()
        .expect("the node refuses the board")
        .to_string()
}

/// A node from `bf` on a blank die, handed the network `net`, the CPU reset at `entry`.
pub(crate) fn node_on(bf: &BoardFacts, o: &UppOptions, net: Box<net::Quiet>, entry: u32) -> UppNode {
    built(bf, o, net, entry).expect("the node builds")
}

/// The same, or why the node refuses it.
fn built(bf: &BoardFacts, o: &UppOptions, net: Box<net::Quiet>, entry: u32) -> Result<UppNode, NodeRefusal> {
    let die = vec![0xFFu8; bf.flash_bytes as usize].into_boxed_slice();
    UppNode::build(
        bf,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        o,
        net,
        LaidMedia::one(NOR, die),
        BootState::at(entry),
        &Accel::default(),
    )
}

/// A node on `board` with the default options, the CPU reset at `entry`.
pub(crate) fn node(board: &str, entry: u32) -> UppNode {
    node_from(&facts(board), &UppOptions::default(), entry)
}

/// One instruction (items 6-16), then the boot ROM's observer at the next.
pub(crate) fn step(n: &mut UppNode) {
    let _ = n.run_agent(AgentId(0), Time(u64::MAX));
    n.tail_observe();
}

/// Lays `bytes` in PDRAM at `addr`, in guest order (the store holds bytes as the guest sees them).
pub(crate) fn lay(n: &mut UppNode, addr: u32, bytes: &[u8]) {
    let f = n.fab_mut();
    let base = f.pdram_base();
    let at = (addr - base) as usize;
    let pdram = f.ids().pdram;
    f.stores_mut().bytes_mut(pdram)[at..at + bytes.len()].copy_from_slice(bytes);
}

/// PDRAM's bytes at `addr`.
pub(crate) fn ram(n: &UppNode, addr: u32, len: usize) -> Vec<u8> {
    let f = n.fab();
    let at = (addr - f.pdram_base()) as usize;
    f.stores().bytes(f.ids().pdram)[at..at + len].to_vec()
}

/// ARM words, big-endian.
pub(crate) fn words(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|x| x.to_be_bytes()).collect()
}

/// Thumb halfwords, big-endian.
pub(crate) fn halves(h: &[u16]) -> Vec<u8> {
    h.iter().flat_map(|x| x.to_be_bytes()).collect()
}

/// Resets the CPU at `entry`, keeping its step count.
pub(crate) fn reset_cpu(n: &mut UppNode, entry: u32) {
    let (cpu, fab) = n.cpu_and_fab();
    cpu.reset(fab, entry);
    cpu.set_steps(fab.ctx().steps);
}

/// Section `i` of a node, as a [`Visit`].
struct Section<'a> {
    n: &'a mut UppNode,
    i: usize,
}

impl Visit for Section<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.n.visit_section(self.i, v);
    }
}

/// Every section of `n` saved, by its name, in the node's order.
pub(crate) fn sections_of(n: &mut UppNode) -> Vec<(String, Vec<u8>)> {
    let decls: Vec<(SectionName, usize)> = n.sections().iter().enumerate().map(|(i, d)| (d.name, i)).collect();
    decls
        .into_iter()
        .map(|(name, i)| {
            let bytes = ngfxe_emu_state::save(&name, &mut Section { n, i }).expect("the section saves");
            (name.to_string(), bytes)
        })
        .collect()
}

/// The index of section `name` among `n`'s.
fn section_index(n: &UppNode, name: &str) -> usize {
    n.sections()
        .iter()
        .position(|d| d.name == name)
        .unwrap_or_else(|| panic!("the node has a section {name}"))
}

/// Section `name` of `n`, saved.
pub(crate) fn save_section(n: &mut UppNode, name: &str) -> Vec<u8> {
    let i = section_index(n, name);
    ngfxe_emu_state::save(name, &mut Section { n, i }).expect("the section saves")
}

/// ... or why the node refuses it.
pub(crate) fn try_section(n: &mut UppNode, name: &str) -> Result<Vec<u8>, String> {
    let i = section_index(n, name);
    ngfxe_emu_state::save(name, &mut Section { n, i }).map_err(|e| e.why)
}

/// Loads `bytes` into section `name` of `n`.
pub(crate) fn load_section(n: &mut UppNode, name: &str, bytes: &[u8]) -> Result<(), VisitError> {
    let i = section_index(n, name);
    ngfxe_emu_state::load(name, &mut Section { n, i }, bytes)
}

/// Saves every section of `from` and loads it into `to` (a node built the same way), in the node's order, then runs
/// `to`'s after-load.
pub(crate) fn carry(from: &mut UppNode, to: &mut UppNode) {
    let decls: Vec<(SectionName, usize)> = from.sections().iter().enumerate().map(|(i, d)| (d.name, i)).collect();
    for (name, i) in decls {
        let bytes = ngfxe_emu_state::save(&name, &mut Section { n: from, i }).expect("the section saves");
        ngfxe_emu_state::load(&name, &mut Section { n: to, i }, &bytes)
            .unwrap_or_else(|e| panic!("the twin loads section {name}: {e:?}"));
    }
    to.loaded();
}
