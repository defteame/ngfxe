// SPDX-License-Identifier: MPL-2.0

//! What the second node is made with. How it runs is tested in `tests/two_cores.rs`.

use alloc::vec::Vec;

use ngfxe_catalogue::CATALOGUE;
use ngfxe_emu_core::StoreId;
use ngfxe_subsys_lead3::ahead::Pace;

use super::{MadeOf, Ways};
use crate::board::{BoardFacts, board_facts};
use crate::config::{DspSetup, MemoryMap, UppOptions};
use crate::lle::one_fabric::DspFabricConfig;
use crate::node::UppNode;

#[allow(dead_code, reason = "the integration tests ask it for more")]
#[path = "../../tests/support/net.rs"]
mod net;

/// The facts of every UPP board the catalogue registers.
fn boards() -> Vec<BoardFacts> {
    let facts = |b: &'static ngfxe_desc::Board| {
        let n = b.step_node;
        let _ = n.silicon.upp()?;
        board_facts(b, n, n.silicon, n.companion()?).ok()
    };
    CATALOGUE.boards().filter_map(facts).collect()
}

/// The flash its DSP runs from and the memory on the chip: neither the MCU's memory outside it nor the room the MCU's
/// translator wants, for no MCU runs there.
#[test]
fn it_holds_the_memory_its_dsp_reaches_alone() {
    let o = UppOptions {
        memory: MemoryMap::OneFabric(DspFabricConfig::default()),
        dsp: DspSetup::Lle,
        ..UppOptions::default()
    };
    let ways = Ways {
        xlat: true,
        quiet_ports: true,
        spin_skip: true,
    };
    let pace = Pace { every: 1, idle: None };
    let mut outside = 0;
    for bf in boards() {
        let own = MadeOf::of(&bf, &o, bf.flash_base, None);
        let twin = UppNode::twin(&own, net::Quiet::on(), ways, pace).expect("a second node");
        let f = &*twin.node.0.fab;
        let bytes: usize = (0..f.stores.len())
            .map(|i| f.stores.bytes(StoreId(i as u16)).len())
            .sum();
        let on_chip = bytes - bf.flash_bytes as usize;
        assert!(on_chip < 3 << 20, "{on_chip} bytes besides the flash");
        assert!(f.stores.arena_of(f.ids.nor).is_none(), "the MCU's memories lie apart");
        outside += bf.sram.bytes;
    }
    assert!(outside > 0, "no board has memory outside the chip");
}
