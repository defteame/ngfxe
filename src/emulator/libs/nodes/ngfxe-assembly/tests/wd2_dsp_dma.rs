// SPDX-License-Identifier: MPL-2.0

//! The DSP's own DMA on the WD2 boards in LLE mode: 447 words from the flash, by a synthetic program that writes the
//! DMA's registers as the DSP's driver does. The DSP runs nothing, so no firmware or other external input is needed.

// `assemble` and its request are built with the UPP node
#![cfg(all(feature = "wd2", feature = "node-upp", feature = "dsp-lle"))]

use ngfxe_assembly::runner::BasicRunner;
use ngfxe_assembly::{AnyNode, Assembled, LaidImage, Request, assemble};
use ngfxe_catalogue::FirmwareIdentity;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::StepNode;
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_machine::RunStop;
use ngfxe_node_wd2::levers::ALL;
use ngfxe_node_wd2::{NOR_SLOT, Wd2Node, board_facts};

/// The boards.
const BOARDS: [&str; 2] = ["rh51-r1", "nhl10-8414"];
/// The DMA's registers through the SoC table's row: port `0x1800` on.
const DMA: u32 = 0x0C14_3000;
/// The words, where they lie in the die, and the DSP's data words they come to.
const COUNT: usize = 447;
const IN_THE_DIE: usize = 0x4_1592;
const HERE: usize = 0x995E;

/// The word `k` of the table.
const fn word(k: usize) -> u16 {
    (0x1021 * (k as u32 + 1)) as u16
}

/// `board`'s machine, whose MCU lets the DMA's ends through, starts the transfer and loops.
fn machine(board: &str) -> Assembled {
    let resolved = ngfxe_catalogue::resolve(&FirmwareIdentity::default(), Some(board)).unwrap();
    let node = ResolvedNode::of(resolved.board, resolved.board.step_node.id).unwrap();
    let mut nor = vec![0xFF; board_facts(&node).unwrap().nor_bytes()];
    // the data word of the flash window's byte
    let ext = ((0x00C0_0000 + IN_THE_DIE) / 2) as u32;
    let mut code: Vec<u32> = Vec::new();
    for (port, v) in [
        (0x03, 0x0F),
        (0x10, 4),
        (0x12, COUNT as u32),
        (0x14, HERE as u32 - 0x8000),
        (0x16, ext & 0xFFFF),
        (0x15, ext >> 16),
        (0x10, 0x0201),
    ] {
        for (r, value) in [(0, DMA + 2 * port), (1, v)] {
            code.extend([0xE59F_0000 | (r << 12), 0xEA00_0000, value]); // LDR Rn, [PC]; B past the literal
        }
        code.push(0xE1C0_10B0); // STRH R1, [R0]
    }
    code.push(0xEAFF_FFFE); // B .
    for (at, w) in code.iter().enumerate() {
        nor[4 * at..][..4].copy_from_slice(&w.to_le_bytes());
    }
    for k in 0..COUNT {
        nor[IN_THE_DIE + 2 * k..][..2].copy_from_slice(&word(k).to_le_bytes());
    }
    let mut req = Request::new(
        resolved,
        LaidMedia::one(NOR_SLOT, nor.into_boxed_slice()),
        LaidImage::default(),
    );
    req.power_hold = Some(0);
    req.world.cell = None;
    assemble(req).unwrap_or_else(|e| panic!("{board}: {e}"))
}

fn node(a: &Assembled) -> &Wd2Node {
    let AnyNode::Wd2(n) = a.machine.step_node() else {
        panic!("a WD2 board")
    };
    n
}

fn run(a: &mut Assembled, until: u64) {
    let mut runner = BasicRunner {
        quiet: true,
        ..BasicRunner::default()
    };
    assert_eq!(a.machine.run(&mut runner, until), RunStop::Reached);
}

/// The transfers started and done, and whether the CTSI holds their request for the DSP.
fn stands(a: &Assembled) -> (u64, u64, bool) {
    let d = &node(a).fab().d;
    let l = d.lle.as_deref().expect("the DSP's side");
    (l.dma.n_started, l.dma.n_done, d.ctsi.pending_of(4) & (1 << 4) != 0)
}

/// The DSP's data words from [`HERE`] on.
fn words(a: &Assembled) -> Vec<u16> {
    let f = node(a).fab();
    let iram = f.dsp.as_deref().expect("the DSP's views").iram;
    f.mem.stores.bytes(iram)[2 * HERE..][..2 * COUNT]
        .chunks(2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .collect()
}

/// The transfer takes its time, then its words are at the DSP and its end is requested of it. A machine loaded from a
/// snapshot taken while it runs ends it at the same step, and so does one with the app's speed switches on.
#[test]
fn both_boards_dsps_load_their_table() {
    for board in BOARDS {
        let mut a = machine(board);
        while stands(&a).0 == 0 {
            let next = a.machine.step_node().clock().steps + 1;
            assert!(next < 10_000, "{board}: the transfer started");
            run(&mut a, next);
        }
        let begun = a.machine.step_node().clock().steps;
        run(&mut a, begun + COUNT as u64 - 2);
        assert_eq!(stands(&a), (1, 0, false), "{board}: under way");
        assert_eq!(words(&a), vec![0; COUNT], "{board}: nothing yet");
        let saved = a.machine.save().unwrap();
        let end = begun + COUNT as u64;
        run(&mut a, end);
        assert_eq!(stands(&a), (1, 1, true), "{board}: over");
        let want: Vec<u16> = (0..COUNT).map(word).collect();
        assert_eq!(words(&a), want, "{board}: the table");
        run(&mut a, end + 5_000);
        let state = a.machine.save().unwrap();

        let mut b = machine(board);
        b.machine.load(&saved).unwrap();
        run(&mut b, end);
        assert_eq!(
            (stands(&b), words(&b)),
            ((1, 1, true), want),
            "{board}: from the snapshot"
        );
        run(&mut b, end + 5_000);
        assert!(b.machine.save().unwrap() == state, "{board}: from the snapshot");

        let mut c = machine(board);
        for name in ALL {
            // the translators aren't in this build
            let _ = c.machine.step_node_mut().set_speed(name, true);
        }
        run(&mut c, end + 5_000);
        assert!(c.machine.save().unwrap() == state, "{board}: with the speed switches");
    }
}
