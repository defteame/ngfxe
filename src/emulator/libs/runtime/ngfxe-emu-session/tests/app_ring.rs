// SPDX-License-Identifier: MPL-2.0

//! The rewind ring an app gives a phone of one node, four captures 100 M steps apart, stays as it was given however
//! little it may hold: what a phone keeps against a failure depends on no person's flash or snapshot. The synthetic test
//! program on a board of each phone that takes it; no firmware.

use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, Rewind, SessionOptions};
use ngfxe_emu_session::{Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;

/// The driver's ring (`ngfxe_app_driver::driver`'s `REWIND`).
const RING: Rewind = Rewind {
    every: 100_000_000,
    slots: 4,
};

/// A board of each phone of the UPP line with one node.
const BOARDS: [&str; 11] = [
    "nhl4jx-1040",
    "nhm7-0801",
    "npl5-r1",
    "rh18-0881",
    "rh19-2701",
    "rh20-0901",
    "rh37-6253",
    "rh64-r1",
    "rm30-r1",
    "rm37",
    "rm4-0532",
];

#[test]
fn a_phone_of_one_node_keeps_its_ring_whatever_it_takes() {
    for board in BOARDS {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
        o.board.id = Some(String::from(board));
        o.outputs.quiet = true;
        o.run.interactive = true;
        o.snapshots.rewind = Some(RING);
        let inputs = SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            ..SessionInputs::default()
        };
        let mut s = Session::open(o, inputs).unwrap_or_else(|e| panic!("{board}: {:?}", e.lines));
        // a limit every capture is over
        s.fit_rewind(1);
        let line = s.rewind_report(0).expect("a ring");
        assert!(line.contains(" every 100000000 steps, 1/4 slot(s)"), "{board}: {line}");
    }
}
