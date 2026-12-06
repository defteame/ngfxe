// SPDX-License-Identifier: MPL-2.0

//! The TIKU chip-table readers on a synthetic image built here, in code (never cut from firmware): each of the four
//! tables found by its shape among distractors, at its offset with its rows; a table too short, or not ended as the
//! software ends it, is not taken.

use ngfxe_fw_mcu::tiku::chip;

/// A little-endian image with the four tables at known offsets among distractors.
fn chip_image() -> (Vec<u8>, [usize; 4]) {
    let mut img = vec![0u8; 0x4000];
    let put32 = |img: &mut Vec<u8>, at: usize, v: &[u32]| {
        for (k, x) in v.iter().enumerate() {
            img[at + 4 * k..at + 4 * k + 4].copy_from_slice(&x.to_le_bytes());
        }
    };
    // a distractor: a block-like run too short to be the table
    let short: Vec<u32> = (0..5).flat_map(|k| [0x0C30_0000 + 0x100 * k, 0x10, 3]).collect();
    put32(&mut img, 0x40, &short);
    // the block table: 20 rows, then a zero row
    let blocks: Vec<u32> = (0..20u32)
        .flat_map(|k| [0x0C34_8000 + 0x100 * k, 0x10 + 2 * k, 3])
        .collect();
    put32(&mut img, 0x400, &blocks);
    // the interrupt banks: four banks, then the sources as halfwords and a halfword out of range
    let banks: Vec<u32> = (0..4u32)
        .flat_map(|k| [0x0C3A_2010 + 0x40 * k, 0x0C3A_200C + 0x40 * k, 0x0C3A_2008 + 0x40 * k])
        .collect();
    put32(&mut img, 0x1000, &banks);
    let sources: [u16; 6] = [0x0003, 0x0002, 0x0101, 0x031F, 0x0002, 0x0020];
    for (k, s) in sources.iter().enumerate() {
        img[0x1030 + 2 * k..0x1032 + 2 * k].copy_from_slice(&s.to_le_bytes());
    }
    // the timers: three rows of eight words, then a zero row
    let t =
        |n: u32, base: u32, mask: u32, clock: f32| [n, 0x26DD, 0x482, base, 0x000C_6FEF, mask, 0xFFF, clock.to_bits()];
    let mut timers = Vec::new();
    timers.extend(t(54, 0x0C3C_0000, 0x00FF_FFFF, 20.583_334));
    timers.extend(t(55, 0x0C3C_0020, 0x00FF_FFFF, 20.583_334));
    timers.extend(t(59, 0x0C3C_5000, 0xFFFF_FFFF, 32.768));
    put32(&mut img, 0x2000, &timers);
    // the pads: ten rows, then a zero row
    let pads: Vec<u32> = (0..10u32).flat_map(|k| [0x0C30_6000 + 2 * k, 0x400 + k]).collect();
    put32(&mut img, 0x3004, &pads);
    (img, [0x400, 0x1000, 0x2000, 0x3004])
}

#[test]
fn the_chip_tables_are_found_by_their_shapes() {
    let (img, at) = chip_image();
    let t = chip::tables(&img);
    let b = t.blocks.expect("the block table");
    assert_eq!((b.at as usize, b.blocks.len()), (at[0], 20));
    assert_eq!(
        b.blocks[3],
        chip::Block {
            base: 0x0C34_8300,
            extent: 0x16,
            kind: 3
        }
    );
    let i = t.interrupts.expect("the interrupt tables");
    assert_eq!(
        (i.at as usize, i.banks.len(), i.sources_at as usize),
        (at[1], 4, at[1] + 0x30)
    );
    assert_eq!(
        i.banks[1],
        chip::Bank {
            pending: 0x0C3A_2050,
            mask_a: 0x0C3A_204C,
            mask_b: 0x0C3A_2048
        }
    );
    assert_eq!(i.sources.len(), 5, "the list ends at the first halfword out of range");
    assert_eq!(i.sources[3], chip::Source { bank: 3, bit: 31 });
    assert_eq!(i.repeats(), 1);
    let x = t.timers.expect("the timer table");
    assert_eq!((x.at as usize, x.timers.len()), (at[2], 3));
    assert_eq!(
        (x.timers[0].number, x.timers[0].width(), x.timers[0].clock_milli()),
        (54, 24, 20583)
    );
    assert_eq!(
        (x.timers[2].base, x.timers[2].width(), x.timers[2].clock_milli()),
        (0x0C3C_5000, 32, 32768)
    );
    let p = t.pads.expect("the pad table");
    assert_eq!((p.at as usize, p.pads.len()), (at[3], 10));
    assert_eq!(
        p.pads[9],
        chip::Pad {
            register: 0x0C30_6012,
            value: 0x409
        }
    );
}

#[test]
fn a_table_too_short_or_unended_is_not_taken() {
    let (mut img, at) = chip_image();
    // the block table cut to 15 rows (a zero row after them)
    img[at[0] + 15 * 12..at[0] + 16 * 12].fill(0);
    // the pad table without its zero row
    img[at[3] + 80..at[3] + 88].copy_from_slice(&[0x02, 0x60, 0x30, 0x0C, 0x01, 0x00, 0x00, 0x00]);
    img[at[3] + 88..at[3] + 96].copy_from_slice(&[0xAA; 8]);
    let t = chip::tables(&img);
    assert!(t.blocks.is_none());
    assert!(t.pads.is_none());
    assert!(t.interrupts.is_some() && t.timers.is_some());
    assert!(chip::tables(&[0u8; 0x100]) == chip::ChipTables::default());
    assert!(chip::is_device(0x0C3D_2000) && chip::is_device(0x0800_0000) && !chip::is_device(0x0A00_0000));
}
