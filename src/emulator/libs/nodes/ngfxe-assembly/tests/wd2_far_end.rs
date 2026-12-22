// SPDX-License-Identifier: MPL-2.0

//! A call's far end on the WD2 boards in LLE mode: the node asks the host for the sound the other number stands for, as
//! frames for the call's codec, and hands it to the network, which sends it down the traffic channel. The network is put
//! in the call and the phone runs nothing, so no firmware or other external input is needed. The network's trial
//! (`tests/tests/wd2_network.rs`) hears the sound from the phone's earpiece.

// `assemble` and its request are built with the UPP node
#![cfg(all(feature = "wd2", feature = "node-upp", feature = "dsp-lle"))]

use std::any::Any;
use std::sync::Arc;

use ngfxe_assembly::{AnyNode, Assembled, LaidImage, Request, assemble};
use ngfxe_catalogue::FirmwareIdentity;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_core::surface::{PhoneIo, SoundContent};
use ngfxe_node_wd2::{NOR_SLOT, board_facts};
use ngfxe_vnet::{Call, CallState, Vnet};

/// The boards.
const BOARDS: [&str; 2] = ["rh51-r1", "nhl10-8414"];
/// The number at the other end, whose last digit names its sound.
const PEER: &[u8] = b"+15551234";

/// `board`'s machine on a blank NOR, the default cell on the air or none, the power key up.
fn machine(board: &str, on_air: bool) -> Assembled {
    let resolved = ngfxe_catalogue::resolve(&FirmwareIdentity::default(), Some(board)).unwrap();
    let node = ResolvedNode::of(resolved.board, resolved.board.step_node.id).unwrap();
    let nor = vec![0xFF; board_facts(&node).unwrap().nor_bytes()];
    let mut req = Request::new(
        resolved,
        LaidMedia::one(NOR_SLOT, nor.into_boxed_slice()),
        LaidImage::default(),
    );
    req.power_hold = Some(0);
    if !on_air {
        req.world.cell = None;
    }
    assemble(req).unwrap_or_else(|e| panic!("{board}: {e}"))
}

/// Puts the network in a call with [`PEER`], in `state`.
fn call(a: &mut Assembled, state: CallState) {
    let AnyNode::Wd2(n) = a.machine.step_node_mut() else {
        panic!("a WD2 board")
    };
    let net: &mut dyn Any = n.network_lent().0;
    let mut call = Call {
        state,
        mt: state == CallState::MtReceived,
        ded: -1,
        ..Call::default()
    };
    call.peer[..PEER.len()].copy_from_slice(PEER);
    net.downcast_mut::<Vnet>().expect("the assembly's network").call = call;
}

/// The sounds the node asks the host for when its outputs' cadence comes.
fn asked(a: &mut Assembled) -> Vec<[u8; 32]> {
    let mut out = Vec::new();
    let n = a.machine.step_node_mut();
    n.tick_outputs();
    n.sound_wants(&mut out);
    out
}

/// A sound as the host gives it; its content does not matter here.
fn frames() -> SoundContent {
    SoundContent::Frames(Arc::from(&[0x5A; 66][..]))
}

/// The host's answer: taken by the node, held by the network at once, and not asked for again.
fn answered(a: &mut Assembled, sha256: [u8; 32], what: &str) {
    assert!(a.machine.step_node_mut().sound_supply(sha256, &frames()), "{what}");
    let AnyNode::Wd2(n) = a.machine.step_node() else {
        panic!("a WD2 board")
    };
    assert_eq!(
        n.network().far_content(&sha256),
        Some(&frames()),
        "{what}: the network's"
    );
    assert!(asked(a).is_empty(), "{what}: asked for once");
}

/// The sound is asked for once the call has a number, before anyone has answered, whoever calls, so that the far end is
/// heard from the call's start. Without a call or a cell nothing is.
#[test]
fn the_far_end_s_sound_is_asked_for_and_reaches_the_network() {
    for board in BOARDS {
        for (what, state) in [
            ("a call in", CallState::MtReceived),
            ("a call out", CallState::MoProceeding),
        ] {
            let mut a = machine(board, true);
            assert!(asked(&mut a).is_empty(), "{board}: no call");
            call(&mut a, state);
            let what = format!("{board}, {what}");
            let wants = asked(&mut a);
            assert_eq!(wants.len(), 1, "{what}: the far end's sound asked for");
            answered(&mut a, wants[0], &what);
            let mut none = machine(board, false);
            call(&mut none, state);
            assert!(asked(&mut none).is_empty(), "{what}: with no cell on the air");
        }
    }
}

/// A sound is not state: a machine loaded from a snapshot taken in a call asks for it before its first step.
#[test]
fn a_snapshot_taken_in_a_call_asks_for_the_far_end_s_sound_again() {
    for board in BOARDS {
        let mut a = machine(board, true);
        call(&mut a, CallState::Active);
        let wants = asked(&mut a);
        assert_eq!(wants.len(), 1, "{board}: the far end's sound asked for");
        answered(&mut a, wants[0], board);
        let saved = a.machine.save().unwrap();
        let mut b = machine(board, true);
        b.machine.load(&saved).unwrap();
        let mut waiting = Vec::new();
        b.machine.step_node_mut().sounds_waiting(&mut waiting);
        assert_eq!(waiting, wants, "{board}: asked for after the load");
        answered(&mut b, wants[0], board);
    }
}
