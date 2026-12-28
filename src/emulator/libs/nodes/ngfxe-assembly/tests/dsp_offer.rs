// SPDX-License-Identifier: MPL-2.0

//! The registered builds' DSP slots as this layer sees them. Every build recorded on the stand-in, or defaulting to it,
//! stores a DSP program id that `ngfxe-dsp-hle-mdi`'s `LAYOUTS` lists (`ngfxe_node_upp::slot::hle_knows`), so no build
//! runs on an HLE that has never seen its program. Both sides are digests; no firmware is read (the dies' check is
//! `tests/tests/hle_audio.rs`).
//!
//! Every test holds with and without LLE mode (`ngfxe_emu_core::lle::DSP_LLE`, the `dsp-lle` feature), read against the
//! build's own setup, never the workspace's unified features. The fast tier runs them without LLE mode
//! (`features-assembly-without-lle`) and with it in the workspace's run.

#![cfg(feature = "upp")] // the machines built here are the upp family's

use ngfxe_assembly::{DspSlotInfo, dsp_slots, dsp_slots_on};
use ngfxe_catalogue::{CATALOGUE, FirmwareIdentity};
use ngfxe_desc::DspImpl;

/// `rest` after the DSP's own code, which a build with LLE mode offers first.
fn with_lle(rest: &[DspImpl]) -> Vec<DspImpl> {
    let mut v = Vec::new();
    if ngfxe_emu_core::lle::DSP_LLE {
        v.push(DspImpl::Lle);
    }
    v.extend_from_slice(rest);
    v
}

#[test]
fn every_build_recorded_on_the_stand_in_stores_a_program_its_layouts_list() {
    let mut hle = 0;
    for (product, build) in CATALOGUE.builds() {
        let pairing = product.pairings.first();
        let board = build.pins.map_or(product.boards[0], |p| p.board);
        let of = ngfxe_catalogue::dsp::slots(board);
        for (slot, s) in dsp_slots_on(board, Some(build), pairing, &[]).into_iter().zip(&of) {
            let recorded = ngfxe_catalogue::dsp::recorded_of(s, Some(build), pairing);
            if slot.default != DspImpl::Hle && recorded != DspImpl::Hle {
                continue;
            }
            hle += 1;
            let program = slot.program.unwrap_or_else(|| {
                panic!(
                    "{}: {} was recorded on the stand-in and stores no DSP program",
                    build.id, slot.path
                )
            });
            assert!(
                ngfxe_node_upp::slot::hle_knows(&program),
                "{}: {} was recorded on the stand-in, whose layouts do not list its program {program}",
                build.id,
                slot.path
            );
            // the stand-in is offered, after the DSP's own code with LLE mode
            assert_eq!(slot.offered, with_lle(&[DspImpl::Hle]), "{} {}", build.id, slot.path);
        }
    }
    assert_eq!(hle, 6, "the six stand-in builds, one slot each");
}

/// Told nothing, every registered slot runs its default if offered (always with LLE mode), else the first offer, else
/// nothing. Without LLE mode the six stand-in builds run the stand-in, and the 7250i, whose program it does not admit,
/// runs nothing.
#[test]
fn told_nothing_every_slot_runs_its_default_or_what_this_build_offers() {
    let mut instead = 0;
    for (product, build) in CATALOGUE.builds() {
        let pairing = product.pairings.first();
        for board in product.boards {
            for slot in dsp_slots_on(board, Some(build), pairing, &[]) {
                let runs = slot.runs_when_told_nothing();
                if slot.offered.contains(&slot.default) {
                    assert_eq!(runs, Some(slot.default), "{} on {}: {}", build.id, board.id, slot.path);
                    continue;
                }
                assert!(
                    !ngfxe_emu_core::lle::DSP_LLE && slot.default == DspImpl::Lle,
                    "{} on {}: {} defaults to {:?}, which it cannot run ({:?})",
                    build.id,
                    board.id,
                    slot.path,
                    slot.default,
                    slot.offered
                );
                assert_eq!(runs, slot.offered.first().copied(), "{} on {}", build.id, board.id);
                instead += 1;
            }
        }
    }
    if ngfxe_emu_core::lle::DSP_LLE {
        assert_eq!(instead, 0, "with LLE mode every default runs");
    } else {
        assert!(
            instead > 0,
            "without LLE mode no build's default, the DSP's own code, runs"
        );
    }
}

/// The rule on made-up slots: the default if offered, else the first offer, else nothing.
#[test]
fn what_a_slot_runs_told_nothing_is_its_default_else_the_first_offer() {
    let slot = |default, offered: &[DspImpl]| DspSlotInfo {
        path: String::from("upp.dsp"),
        default,
        offered: offered.to_vec(),
        program: None,
        step: true,
    };
    let lle = DspImpl::Lle;
    let hle = DspImpl::Hle;
    assert_eq!(slot(lle, &[lle, hle]).runs_when_told_nothing(), Some(lle));
    assert_eq!(slot(lle, &[hle]).runs_when_told_nothing(), Some(hle));
    assert_eq!(slot(hle, &[lle, hle]).runs_when_told_nothing(), Some(hle));
    assert_eq!(slot(lle, &[]).runs_when_told_nothing(), None);
    assert_eq!(
        slot(DspImpl::Null, &[DspImpl::Null]).runs_when_told_nothing(),
        Some(DspImpl::Null)
    );
}

/// Supplied media matter only for a DSP whose program is a ROM on the die. No UPP board has one, so no medium (even one
/// named as a DSP's ROM) changes a registered build's offer.
#[test]
fn no_medium_supplied_moves_a_upp_board_s_offer() {
    let mut n = 0;
    for (product, build) in CATALOGUE.builds() {
        let pairing = product.pairings.first();
        for board in product.boards {
            let alone = dsp_slots_on(board, Some(build), pairing, &[]);
            let with = dsp_slots_on(board, Some(build), pairing, &["upp.nor", "upp.dsp.rom"]);
            assert_eq!(alone, with, "{} on {}", build.id, board.id);
            n += alone.len();
        }
    }
    assert!(n > 0);
}

#[test]
fn a_build_no_product_lists_is_offered_the_dsp_s_own_code_alone() {
    // RH-20 05.15: paired and legal on every HWID but not registered; no stand-in knows its DSP program
    let id = FirmwareIdentity {
        product: Some("RH-20"),
        version: Some("5.15"),
        product_type: None,
        key: None,
    };
    let r = ngfxe_catalogue::resolve(&id, None).expect("RH-20 05.15 resolves");
    assert!(r.build.is_none());
    let slots = dsp_slots(&r, &[]);
    assert_eq!(slots.len(), 1);
    assert_eq!(
        (slots[0].path.as_str(), slots[0].default, slots[0].program),
        ("upp.dsp", DspImpl::Lle, None)
    );
    assert_eq!(slots[0].offered, with_lle(&[]));
    // a registered build
    let id = FirmwareIdentity {
        product: Some("RH-20"),
        version: Some("6.34"),
        product_type: None,
        key: None,
    };
    let r = ngfxe_catalogue::resolve(&id, None).expect("RH-20 06.34 resolves");
    let slots = dsp_slots(&r, &[]);
    // its own DSP code by default; the stand-in it was recorded on is still offered
    assert_eq!(
        (slots[0].default, &slots[0].offered),
        (DspImpl::Lle, &with_lle(&[DspImpl::Hle]))
    );
}
