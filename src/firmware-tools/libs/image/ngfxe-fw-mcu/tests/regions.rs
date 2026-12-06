// SPDX-License-Identifier: MPL-2.0

//! The linker's region-table reader on synthetic images built here: the run of empty regions found at any row phase
//! in either byte order, with the initialised rows before it; the hardware rows and the RAM marks told from a build's
//! own rows; a run too short, or one without hardware addresses, is no table.

use ngfxe_bytes::endian::{Order, Words};
use ngfxe_fw_mcu::regions::{RegionTable, device_rows, ram_marks};

/// The region table of `b` read in its order (big-endian when `be`).
fn find(b: &[u8], be: bool, base: u32) -> Option<RegionTable> {
    let order = if be { Order::Big } else { Order::Little };
    ngfxe_fw_mcu::regions::find(&Words::new(b, order), base)
}

/// An image with a region table at byte offset `at`: `init` rows, then one empty row per `empty` address.
fn image(be: bool, at: usize, base: u32, init: &[(u32, u32, u32)], load: u32, empty: &[u32]) -> Vec<u8> {
    let mut b = vec![0x5Au8; 0x2000];
    let mut o = at;
    let mut put = |b: &mut Vec<u8>, v: u32| {
        let bytes = if be { v.to_be_bytes() } else { v.to_le_bytes() };
        b[o..o + 4].copy_from_slice(&bytes);
        o += 4;
    };
    for (l, x, z) in init {
        put(&mut b, base + l);
        put(&mut b, *x);
        put(&mut b, *z);
    }
    for x in empty {
        put(&mut b, load);
        put(&mut b, *x);
        put(&mut b, 0);
    }
    b
}

const HW: [u32; 14] = [
    0x0001_4C70,
    0x0002_2000,
    0x0500_0000,
    0x0510_0000,
    0x0600_0000,
    0x0600_2000,
    0x0600_8000,
    0x0600_9000,
    0x0601_0000,
    0x0601_0200,
    0x0601_0300,
    0x0601_0400,
    0x0601_1000,
    0x0610_0000,
];

#[test]
fn the_run_of_empty_regions_is_found_at_any_phase_in_either_byte_order() {
    for be in [true, false] {
        for at in [0x400usize, 0x404, 0x408] {
            let b = image(
                be,
                at,
                0x0100_0000,
                &[(0x1200, 0x200, 0xCAE8), (0x1800, 0x0300_0000, 0xF1C)],
                0x0100_1F00,
                &HW,
            );
            let t = find(&b, be, 0x0100_0000).unwrap();
            assert_eq!(t.empty, HW, "be {be} at {at:#x}");
            assert_eq!(t.init, vec![[0x200, 0xCAE8], [0x0300_0000, 0xF1C]]);
            assert_eq!(t.at as usize, at + 24);
        }
    }
}

#[test]
fn the_hardware_rows_and_the_ram_marks_are_told_from_a_builds_own_rows() {
    let hw: Vec<u32> = (0..14u32).map(|k| 0x0600_0000 + k * 0x1000).collect();
    let mut empty = vec![
        0x0303_4B58,
        0x0320_0000,
        0x000B_FFFC,
        0x0180_0000,
        0x01E6_0000,
        0x0500_0000,
    ];
    empty.extend(&hw);
    let mut want = vec![0x0500_0000];
    want.extend(&hw);
    assert_eq!(device_rows(&empty, 0x0400_0000), want);
    // the data's end and the flash areas are the build's own; the aligned rows of the RAM windows are marks
    assert_eq!(ram_marks(&empty), [0x000C_0000, 0x0320_0000]);
    // a higher floor leaves too few rows: no table
    assert!(device_rows(&empty, 0x0600_8000).is_empty());
    // unused regions parked at one address are not hardware blocks
    let parked: Vec<u32> = std::iter::once(0x08D5_0000)
        .chain(std::iter::repeat_n(0x06BC_0000, 40))
        .collect();
    assert!(device_rows(&parked, 0x0400_0000).is_empty());
    assert!(ram_marks(&parked).is_empty());
}

#[test]
fn too_short_a_run_or_one_without_hardware_addresses_is_no_table() {
    let short = image(true, 0x400, 0x0100_0000, &[], 0x0100_1F00, &HW[..8]);
    assert!(find(&short, true, 0x0100_0000).is_none());
    let ram_only: Vec<u32> = (1..=14u32).map(|k| k * 0x1000).collect();
    let b = image(true, 0x400, 0x0100_0000, &[], 0x0100_1F00, &ram_only);
    assert!(find(&b, true, 0x0100_0000).is_none());
}

#[test]
fn rows_before_the_run_that_are_not_regions_end_the_initialised_part() {
    // a row whose load address lies outside the image is text, not a region
    let b = image(false, 0x400, 0, &[(0x6D70_7265, 0x7373_6F72, 0x2E68)], 0x0800_0000, &HW);
    let t = find(&b, false, 0).unwrap();
    assert!(t.init.is_empty());
    assert_eq!(t.empty.len(), HW.len());
}
