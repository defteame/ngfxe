// SPDX-License-Identifier: MPL-2.0

//! `boards_assemble` (the idea of MAME's `-validate`): every registered board builds its machine on blank media,
//! nothing stepped (`ngfxe_assembly::blank_machine`). It reads no firmware, so it runs in every tier.

use ngfxe_assembly::AnyNode;
use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::face::board_face;
use ngfxe_emu_core::Node;
use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_part_mem::docg3::array::{BLOCKS, CELL, PAGES};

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
        // the NOR is a board slot, and each node's first medium is as its maker sells it: erased, a DiskOnChip but for the
        // pages 0 and 4 of each floor, each with its neighbour
        assert!(s.medium(&format!("{}.nor", b.step_node.id)).is_some(), "board {}", b.id);
        for n in m.nodes().iter().filter(|n| n.kind() != "absent") {
            let d = n.medium(0).unwrap_or_else(|| panic!("board {}: a medium", b.id));
            let mut blank = !d.is_empty();
            d.pages(CELL, |at, p| {
                let page = usize::try_from(at).unwrap() / CELL % (BLOCKS * PAGES);
                let makers = d.name == "nand" && matches!(page, 0 | 1 | 4 | 5);
                blank &= makers != p.iter().all(|&x| x == 0xFF);
            })
            .unwrap_or_else(|e| panic!("board {}: {e}", b.id));
            assert!(blank, "board {}: {} is blank", b.id, d.name);
        }
        boards += 1;
    }
    assert!(boards >= 4, "the catalogue's reference boards: {boards}");
}

/// A face says a phone has infrared exactly where its machine has the port, so a phone that is off is offered the link
/// it has while it runs.
#[test]
fn a_face_has_infrared_where_the_machine_has_the_port() {
    let (mut with, mut without) = (0, 0);
    for b in CATALOGUE.boards() {
        // a board whose face is not drawn yet is offered to nobody
        let Ok(face) = board_face(&CATALOGUE, b) else { continue };
        let (_, s) = ngfxe_assembly::blank_machine(b.id).unwrap_or_else(|e| panic!("board {}: {e}", b.id));
        let port = s.link("ir").is_some();
        assert_eq!(face.abilities.infrared, port, "board {}", b.id);
        if port {
            with += 1;
        } else {
            without += 1;
        }
    }
    assert!(
        with >= 4 && without >= 4,
        "phones of either kind: {with} with it, {without} without"
    );
}

/// The power key's time at a start told nothing else: one second on every board but the 8310's, whose software looks at
/// the key later where a start first finishes tidying its memory, and the WD2 boards', two seconds, whose boot looks at
/// it once after its first second.
#[test]
fn the_power_key_is_held_as_long_as_the_board_says() {
    for b in CATALOGUE.boards() {
        let seconds = match b.id {
            "nhm7-0801" => 8,
            "rh51-r1" | "nhl10-8414" => 2,
            _ => 1,
        };
        assert_eq!(
            ngfxe_assembly::start_hold(b, 26_000_000),
            seconds * 26_000_000,
            "board {}",
            b.id
        );
    }
}

/// Seven speed switches of the TIKU node that are on as it is built: the runs' five, then the DSP translator's two, which
/// a build without one does not take.
const TIKU_SWITCHES: [&str; 7] = [
    "mcu-lead.pair-writes",
    "mcu-lead.lone-writes",
    "dsps-apart.reads",
    "dsps-apart.radio",
    "dsps-apart.recent",
    "dsp-xlat.plain-fetch",
    "dsp-xlat.close-trial",
];

/// What [`TIKU_SWITCHES`] are on `node`, `None` where it is another node than the TIKU one.
#[cfg(feature = "node-tiku")]
fn tiku_switches(node: &AnyNode) -> Option<[bool; 7]> {
    match node {
        AnyNode::Tiku(n) => {
            let l = &n.fab().levers;
            Some([
                l.pair_writes,
                l.lone_writes,
                l.apart_reads,
                l.apart_radio,
                l.apart_recent,
                l.dsp_plain_fetch,
                l.dsp_close_trial,
            ])
        }
        #[allow(unreachable_patterns, reason = "the one node of a build with no other family")]
        _ => None,
    }
}
#[cfg(not(feature = "node-tiku"))]
fn tiku_switches(_: &AnyNode) -> Option<[bool; 7]> {
    None
}

/// In no phone do the apps let translated blocks go straight on into other functions.
#[test]
fn the_straight_jumps_are_off_in_the_apps() {
    for b in CATALOGUE.boards() {
        let (m, _) = ngfxe_assembly::blank_machine(b.id).unwrap_or_else(|e| panic!("board {}: {e}", b.id));
        let on = |n: &AnyNode| n.app_speed_switches().contains(&"xlat-jumps");
        assert!(!m.nodes().iter().any(on), "board {}", b.id);
    }
}

/// The TIKU node's switches are the 6230's alone: on as built on each of its boards, each to be turned off by its name,
/// and unknown to every other board's node, so what they are as built is no other phone's.
#[test]
fn the_tiku_node_s_switches_are_the_6230_s_alone() {
    for b in CATALOGUE.boards() {
        let (mut m, _) = ngfxe_assembly::blank_machine(b.id).unwrap_or_else(|e| panic!("board {}: {e}", b.id));
        let node = m.step_node_mut();
        let as_built = tiku_switches(node);
        let want = b.id.starts_with("rh12-").then_some([true; 7]);
        assert_eq!(as_built, want, "board {}", b.id);
        for (i, name) in TIKU_SWITCHES.iter().enumerate() {
            let took = node.set_speed(name, false);
            if want.is_none() {
                assert!(!took, "board {} takes {name}", b.id);
                assert!(!node.app_speed_switches().contains(name), "board {}: {name}", b.id);
            } else if i < 5 {
                assert!(took, "board {} does not take {name}", b.id);
            }
        }
        if let Some(now) = tiku_switches(node) {
            assert_eq!(now[..5], [false; 5], "board {}: turned off by name", b.id);
        }
    }
}
