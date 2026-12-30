// SPDX-License-Identifier: MPL-2.0

//! The rewind ring an app gives every phone, four captures 100 M steps apart, on every registered board: what a capture
//! of its machine takes, blank media and nothing stepped, against what the ring may hold. The session asks it of a machine
//! of more than one node alone (its `tests/app_ring.rs`). It reads no firmware.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_emu_core::{ResultCode, Visitor};
use ngfxe_emu_state::d4sn::SnapId;
use ngfxe_emu_state::rewind::{APP_BYTES, Rewind};
use ngfxe_emu_state::{Packed, SectionSource};

/// The driver's ring (`ngfxe_app_driver::driver`'s `REWIND`).
const EVERY: u64 = 100_000_000;
const SLOTS: u32 = 4;

const ID: SnapId = SnapId {
    machine_config: 0,
    firmware: 0,
    options: 0,
    die: 0,
};

struct NoExtras;

impl SectionSource for NoExtras {
    fn visit_section(&mut self, _index: usize, v: &mut dyn Visitor) {
        v.fail(ResultCode::ErrInval, "no such section".into());
    }
}

/// In 128 MB a phone of two nodes, with an application engine's memory, has two captures, twice as far apart. A phone of
/// one node, never asked, would keep its four by their size too.
#[test]
fn a_phone_of_two_nodes_keeps_two_captures() {
    assert_eq!(APP_BYTES, 128 << 20);
    let mut boards = 0;
    for b in CATALOGUE.boards() {
        let (mut m, _) = ngfxe_assembly::blank_machine(b.id).unwrap_or_else(|e| panic!("board {}: {e}", b.id));
        let capture = m
            .save_packed(&mut NoExtras, Packed::default())
            .unwrap_or_else(|e| panic!("board {}: {}", b.id, e.why));
        let len = capture.len();
        let mut ring = Rewind::new(ID, SLOTS).expect("a ring");
        ring.set_interval(EVERY, 0);
        ring.push(capture, 0, 0);
        ring.fit(APP_BYTES);
        let want = if b.nodes.len() == 1 {
            (SLOTS, EVERY)
        } else {
            (2, 2 * EVERY)
        };
        assert_eq!(
            (ring.nslots(), ring.next_due()),
            want,
            "board {}: a capture of {len} bytes",
            b.id
        );
        boards += 1;
    }
    assert!(boards >= 4, "the catalogue's reference boards: {boards}");
}
