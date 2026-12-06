// SPDX-License-Identifier: MPL-2.0

//! `boards_assemble` (the idea of MAME's `-validate`): every registered board builds its machine on blank media,
//! nothing stepped (`ngfxe_assembly::blank_machine`). It reads no firmware, so it runs in every tier.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_emu_core::surface::PhoneIo;

#[test]
fn every_registered_board_assembles_on_blank_media() {
    let mut boards = 0;
    for b in CATALOGUE.boards() {
        let (m, s) = ngfxe_assembly::blank_machine(b.id).unwrap_or_else(|e| panic!("board {}: {e}", b.id));
        let ids: Vec<&str> = b.nodes.iter().map(|n| n.id).collect();
        assert_eq!(
            s.nodes(),
            &ids[..],
            "board {}: the machine holds the board's nodes",
            b.id
        );
        assert_eq!(m.nodes().len(), ids.len(), "board {}", b.id);
        assert_eq!(m.steps(), 0, "board {}: nothing stepped", b.id);
        // the NOR is a board slot, and each node's first medium is blank
        assert!(s.medium(&format!("{}.nor", b.step_node.id)).is_some(), "board {}", b.id);
        for n in m.nodes() {
            let d = n.medium(0).unwrap_or_else(|| panic!("board {}: a medium", b.id));
            let mut erased = !d.is_empty();
            d.pages(0x1_0000, |_, p| erased &= p.iter().all(|&x| x == 0xFF))
                .unwrap_or_else(|e| panic!("board {}: {e}", b.id));
            assert!(erased, "board {}: {} is blank", b.id, d.name);
        }
        boards += 1;
    }
    assert!(boards >= 4, "the catalogue's reference boards: {boards}");
}
