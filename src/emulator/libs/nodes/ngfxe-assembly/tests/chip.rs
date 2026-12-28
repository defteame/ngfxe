// SPDX-License-Identifier: MPL-2.0

//! A DiskOnChip's lay (`ngfxe_assembly::chip`) as far as it goes without a package: what it says of a board without the
//! chip and of a file that is no loader. A lay with the maker's loader is a firmware trial's.

use ngfxe_assembly::chip::{ChipFiles, lay_chip};
use ngfxe_catalogue::CATALOGUE;

const NOTHING: ChipFiles<'static> = ChipFiles {
    loader: &[],
    area: (0, 0),
    files: &[],
};

#[test]
fn a_board_without_the_chip_is_refused_in_words() {
    let board = CATALOGUE.board("rm37").expect("a board of one node");
    let e = lay_chip(board, &NOTHING, &mut |_, _| true).expect_err("no chip");
    assert_eq!(e, "board rm37 has no DiskOnChip a loader lays");
}

#[test]
fn a_file_that_is_no_loader_is_refused_in_words() {
    let board = CATALOGUE.board("ra2-r1").expect("the 9500's board");
    let e = lay_chip(board, &NOTHING, &mut |_, _| true).expect_err("no loader");
    assert_eq!(e, "the DiskOnChip's flash loader: NoLoader");
}
