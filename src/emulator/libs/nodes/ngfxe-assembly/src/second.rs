// SPDX-License-Identifier: MPL-2.0

//! A processor of a phone run ahead on a processor core the host lends, in a module of its own (`ngfxe_node_tiku::line`,
//! `ngfxe_node_wd2::serve`, `ngfxe_node_upp::serve_second`, `ngfxe_node_omap1::serve`): the service at the far end of
//! the line, over the catalogue's boards. An order's first byte names the family whose second node it makes.

#[cfg(all(feature = "node-wd2", not(target_arch = "wasm32")))]
use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::Spawner;
use ngfxe_emu_core::line::FarLine;
#[cfg(all(feature = "node-wd2", not(target_arch = "wasm32")))]
use ngfxe_emu_core::line::NearLine;
#[cfg(feature = "node-tiku")]
use ngfxe_emu_core::line::{Look, Until};

/// One service at the far end of `l`; false where the phone asked for cannot be served.
pub fn serve(l: &mut dyn FarLine) -> bool {
    serve_with(l, None)
}

/// [`serve`], a translator's blocks made on `spawn`'s threads where the node there has it so, else beside the run.
fn serve_with(l: &mut dyn FarLine, spawn: Option<&Spawner>) -> bool {
    let _ = spawn;
    #[cfg(any(feature = "node-tiku", feature = "node-wd2", feature = "node-upp"))]
    let find = |id: &str| {
        let b = ngfxe_catalogue::CATALOGUE.board(id)?;
        ResolvedNode::of(b, b.step_node.id)
    };
    let mut order = Vec::new();
    l.order(&mut order);
    #[cfg(feature = "node-wd2")]
    if order.first() == Some(&ngfxe_node_wd2::MAKE) {
        return ngfxe_node_wd2::serve(l, &order, find, |b| Some(ngfxe_vnet::Vnet::of_facts(b)?));
    }
    #[cfg(feature = "node-upp")]
    if order.first() == Some(&ngfxe_node_upp::MAKE_UPP) {
        return ngfxe_node_upp::serve_second(l, &order, find, |b| Some(ngfxe_vnet::Vnet::of_facts(b)?));
    }
    #[cfg(feature = "node-omap1")]
    if order.first() == Some(&ngfxe_node_omap1::MAKE) {
        return ngfxe_node_omap1::serve(l, &order, spawn);
    }
    #[cfg(feature = "node-tiku")]
    return ngfxe_node_tiku::line::serve(&mut Again(l, Some(order)), find);
    #[cfg(not(feature = "node-tiku"))]
    false
}

/// The near end of a line whose far end is served on a thread of `core`'s, with room for as many items as a page's.
#[cfg(all(feature = "node-wd2", not(target_arch = "wasm32")))]
#[must_use]
pub fn line(core: &Spawner) -> Box<dyn NearLine> {
    let makes = core.clone();
    ngfxe_node_wd2::pipe::line(core, 1 << 14, move |l| serve_with(l, Some(&makes)))
}

/// A line whose first order, read already, is there again.
#[cfg(feature = "node-tiku")]
struct Again<'l>(&'l mut dyn FarLine, Option<Vec<u8>>);

#[cfg(feature = "node-tiku")]
impl FarLine for Again<'_> {
    fn look(&mut self) -> Look {
        self.0.look()
    }
    fn order(&mut self, out: &mut Vec<u8>) {
        match self.1.take() {
            Some(o) => *out = o,
            None => self.0.order(out),
        }
    }
    fn put(&mut self, words: &[u32]) -> usize {
        self.0.put(words)
    }
    fn body(&mut self, body: &[u8]) {
        self.0.body(body);
    }
    fn rest(&mut self, until: Until) {
        self.0.rest(until);
    }
    fn clock(&mut self) -> u64 {
        self.0.clock()
    }
}
