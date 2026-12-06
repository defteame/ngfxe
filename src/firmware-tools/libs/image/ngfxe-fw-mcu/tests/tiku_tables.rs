// SPDX-License-Identifier: MPL-2.0

//! The TIKU header, pin, slot, flash-part and MMU section readers and the DSP programs' open end, on synthetic images
//! built here, in code (never cut from firmware): each table found by its shape (the slot table through its accessor's
//! code), in both of its forms where it has two; a table too short, or an accessor without its bound, is not taken.

use ngfxe_fw_mcu::tiku::dsp::{self, PAGE, Slot};
use ngfxe_fw_mcu::tiku::ueme::{Access, Form};
use ngfxe_fw_mcu::tiku::{flash, header, mmu, pins, ueme};

fn put32(img: &mut [u8], at: usize, v: &[u32]) {
    for (k, x) in v.iter().enumerate() {
        img[at + 4 * k..at + 4 * k + 4].copy_from_slice(&x.to_le_bytes());
    }
}

fn put16(img: &mut [u8], at: usize, v: &[u16]) {
    for (k, x) in v.iter().enumerate() {
        img[at + 2 * k..at + 2 * k + 2].copy_from_slice(&x.to_le_bytes());
    }
}

#[test]
fn the_header_gives_its_window_entry_end_dsp_range_and_handlers() {
    let mut b = vec![0u8; 0x1000];
    for i in 1..8u32 {
        put32(&mut b, 4 * i as usize, &[0xE59F_F018]);
        put32(&mut b, 0x20 + 4 * i as usize, &[0xA000 + i]);
    }
    put32(&mut b, 0x174, &[0x200, 0x0093_FFFC]);
    put32(&mut b, 0x190, &[0x0008_A000, 0x0008_FFF8]);
    put32(&mut b, 0x1E0, &[0x200]);
    put32(&mut b, 0x1FC, &[0x0000_0F47]);
    let h = header::parse(&b);
    assert_eq!(h.window, Some([0x200, 0x0093_FFFC]));
    assert_eq!(
        (h.entry, h.end, h.cdsp),
        (Some(0x200), Some(0xF47), Some([0x0008_A000, 0x0008_FFF8]))
    );
    assert_eq!((h.reset_zero, h.handlers.len(), h.handlers[7]), (Some(true), 8, 0xA007));
    // values that are not facts: an end beyond the image, a range of zero, an entry of zero
    put32(&mut b, 0x1FC, &[u32::MAX]);
    put32(&mut b, 0x190, &[0, 0]);
    put32(&mut b, 0x1E0, &[0]);
    let h = header::parse(&b);
    assert_eq!((h.entry, h.end, h.cdsp), (None, None, None));
}

/// An image with three ports' register sets at 0x100 and a pin table of `rows` rows at 0x400 (16, 16 and the rest on
/// the three ports), a row to a port of no registers after them.
fn pin_image(rows: usize) -> Vec<u8> {
    let mut b = vec![0u8; 0x1000];
    put32(
        &mut b,
        0x100,
        &[0x0C34_8202, 0x0C34_8204, 0x0C34_820A, 0x0C34_820E, 0x0C34_8212, 0],
    );
    put32(
        &mut b,
        0x118,
        &[0x0C34_8206, 0x0C34_8208, 0x0C34_820C, 0x0C34_8210, 0x0C34_8214, 0],
    );
    put32(
        &mut b,
        0x130,
        &[0x0C3C_700C, 0x0C3C_7010, 0x0C3C_7004, 0x0C3C_7014, 0x0C3C_7018, 0],
    );
    for k in 0..rows {
        let (port, line) = match k {
            0..16 => (0x100, k),
            16..32 => (0x118, k - 16),
            _ => (0x130, k - 32),
        };
        let attrs = if k % 3 == 0 { 0x0214u32 } else { 0x0114 };
        put32(
            &mut b,
            0x400 + 8 * k,
            &[port, line as u32 | (line as u32) << 8 | attrs << 16],
        );
    }
    put32(&mut b, 0x400 + 8 * rows, &[0x200, u32::MAX]);
    b
}

#[test]
fn the_pin_table_gives_each_pins_port_line_bit_and_flags() {
    let p = pins::pins(&pin_image(40)).expect("the pin table");
    assert_eq!((p.at, p.pins.len(), p.ports.len()), (0x400, 40, 3));
    assert_eq!(p.ports[2].at, 0x130);
    assert_eq!(p.ports[2].registers[2], 0x0C3C_7004);
    assert_eq!(
        p.pins[33],
        pins::Pin {
            port: 2,
            line: 1,
            bit: 1,
            flags: 0x0214
        }
    );
    assert_eq!((p.pins[31].port, p.pins[31].line, p.pins[31].flags), (1, 15, 0x0114));
    // too short a run is no table
    assert!(pins::pins(&pin_image(31)).is_none());
}

/// A slot table's accessor at 0x200: the bound (`CMP R5, #count` and a branch below it), the load of the table's
/// address from a literal at 0x240, a compare of another register, the split (`CMP R5, #split`).
fn accessor(b: &mut [u8], table: u32, count: u8, split: u8) {
    put16(
        b,
        0x200,
        &[
            0x2D00 | u16::from(count),
            0xD300,
            0x46C0,
            0x4B0E, // LDR R3, [PC, #0x38]: the literal at 0x240
            0x2802,
            0x2D00 | u16::from(split),
        ],
    );
    put32(b, 0x240, &[table]);
}

#[test]
fn the_slot_table_is_read_through_its_accessor_in_either_form() {
    // the four-byte form: 66 slots, device 2 from 0x30
    let mut b = vec![0u8; 0x2000];
    accessor(&mut b, 0x1000, 0x42, 0x30);
    for k in 1..0x20u32 {
        let access = if k == 5 { 4 } else { 3 };
        put32(&mut b, 0x1000 + 4 * k as usize, &[0x07 | access << 8 | k << 24]);
    }
    for k in 0x30..0x42u32 {
        let (wm1, access, shadow) = if k == 0x31 { (15, 2, 9) } else { (7, 1, 0) };
        put32(
            &mut b,
            0x1000 + 4 * k as usize,
            &[wm1 | access << 8 | shadow << 16 | (k - 0x2F) << 24],
        );
    }
    put32(&mut b, 0x1000 + 4 * 0x42, &[0x1F]);
    let t = ueme::slots(&b).expect("the slot table");
    assert_eq!(
        (t.at, t.form, t.count, t.split, t.slots.len()),
        (0x1000, Form::Bytes, 0x42, 0x30, 31 + 18)
    );
    let s5 = t.slots.iter().find(|s| s.slot == 5).unwrap();
    assert_eq!(
        (s5.device, s5.address, s5.bits, s5.access),
        (1, 5, 8, Access::WriteOnly)
    );
    let s31 = t.slots.iter().find(|s| s.slot == 0x31).unwrap();
    assert_eq!(
        (s31.device, s31.address, s31.bits, s31.access, s31.shadow),
        (2, 2, 16, Access::Shadowed, 9)
    );

    // the packed form: 56 slots, device 2 from 0x25
    let mut b = vec![0u8; 0x2000];
    accessor(&mut b, 0x1800, 0x38, 0x25);
    for k in 1..0x38u32 {
        let (wm1, access, shadow) = if k % 4 == 0 { (15, 2, k % 32) } else { (7, 3, 0) };
        put32(
            &mut b,
            0x1800 + 4 * k as usize,
            &[wm1 | access << 5 | shadow << 8 | (k % 32) << 13],
        );
    }
    let t = ueme::slots(&b).expect("the packed slot table");
    assert_eq!(
        (t.at, t.form, t.count, t.split, t.slots.len()),
        (0x1800, Form::Packed, 0x38, 0x25, 0x37)
    );
    let s = t.slots.iter().find(|s| s.slot == 0x28).unwrap();
    assert_eq!(
        (s.device, s.address, s.bits, s.access, s.shadow),
        (2, 8, 16, Access::Shadowed, 8)
    );

    // without the bound's branch the load is no accessor
    b[0x202..0x204].copy_from_slice(&0x46C0u16.to_le_bytes());
    assert!(ueme::slots(&b).is_none());
}

#[test]
fn the_flash_part_table_is_read_in_either_row_form() {
    // 20-byte rows: three parts and the end row
    let mut b = vec![0u8; 0x1000];
    let rows20: [[u32; 5]; 3] = [
        [0x8876_0089, 0x0006_FFFF, 0x0E00, 0x1022_2023, 0x0001_0213],
        [0x22F0_00EC, 0x0006_0000, 0x0E20, 0x1022_2023, 0x0001_0213],
        [0x22F8_00EC, 0x0006_001E, 0x0E20, 0x1022_2023, 0x0001_0213],
    ];
    for (k, r) in rows20.iter().enumerate() {
        put32(&mut b, 0x400 + 20 * k, r);
    }
    put32(&mut b, 0x400 + 60, &[0, 0x0006_FFFF, 0x0E40, 0x1023_2023, 0x0001_0213]);
    let t = flash::parts(&b).expect("the 20-byte table");
    assert_eq!((t.at, t.stride, t.parts.len()), (0x400, 20, 3));
    assert_eq!(
        t.parts[0],
        flash::Part {
            maker: 0x89,
            device: 0x8876,
            ext: 0xFFFF,
            aux: 6,
            commands: 0xE00,
            flash_word: 0x1022_2023,
            mcu_pll: None,
            dsp_pll: [19, 2],
            sti: 1
        }
    );
    // 24-byte rows: the MCU PLL's pair before the DSP PLL's
    let mut b = vec![0u8; 0x1000];
    for k in 0..2usize {
        put32(
            &mut b,
            0x600 + 24 * k,
            &[0x007E_0001, 0x0006_0110 + k as u32, 0xE00, 0x1022_2023, 0x0213_0313, 1],
        );
    }
    put32(
        &mut b,
        0x600 + 48,
        &[0, 0x0006_FFFF, 0xE40, 0x1023_2023, 0x0213_0313, 1],
    );
    let t = flash::parts(&b).expect("the 24-byte table");
    assert_eq!((t.at, t.stride, t.parts.len()), (0x600, 24, 2));
    assert_eq!(
        (t.parts[1].ext, t.parts[1].mcu_pll, t.parts[1].dsp_pll, t.parts[1].sti),
        (0x0111, Some([19, 3]), [19, 2], 1)
    );
    // one row is no table
    b[0x600 + 24..0x600 + 48].fill(0);
    assert!(flash::parts(&b).is_none());
}

#[test]
fn a_dsp_program_nothing_bounds_ends_where_thumb_code_resumes() {
    let page = PAGE as usize;
    let mut b: Vec<u8> = (0..8 * page)
        .map(|i| if i % 2 == 1 { 0x13 } else { (i * 7) as u8 })
        .collect();
    // the A-DSP's head at page 4, the C-DSP's at page 5 (in the DSP's byte order), Thumb code at page 7
    b[4 * page..4 * page + 0x100].fill(0xFF);
    for (k, x) in [0x00u8, 0x08, 0x6A].iter().enumerate() {
        b[(4 * page + 0x104 + k) ^ 1] = *x;
    }
    for k in 0..48usize {
        b[(5 * page + k) ^ 1] = if k % 3 == 0 { 0x00 } else { 0xFF };
    }
    assert!(!dsp::thumb_resumes(&b, 6 * page));
    let p = dsp::programs(&b);
    assert_eq!((p[1].slot, p[1].start, p[1].end), (Slot::Cdsp, 0xA_0000, 0x10_0000));
    for k in 0..0x200usize {
        b[7 * page + 4 * k..7 * page + 4 * k + 4].copy_from_slice(&[0x00, 0xF0, 0x02, 0xF8]);
    }
    assert!(dsp::thumb_resumes(&b, 7 * page));
    let p = dsp::programs(&b);
    assert_eq!(
        p.iter().map(|x| (x.slot, x.start, x.end)).collect::<Vec<_>>(),
        [(Slot::Adsp, 0x8_0000, 0xA_0000), (Slot::Cdsp, 0xA_0000, 0xE_0000)]
    );
    // a range the header names wins
    put32(&mut b, 0x190, &[0xA_0000, 0xB_FFF8]);
    assert_eq!(dsp::programs(&b)[1].end, 0xC_0000);
}

/// MMU section rows, each `(first megabyte, one past the last, descriptor)`.
const SECTIONS: [(u16, u16, u16); 7] = [
    (0x000, 0x00B, 0x000E),
    (0x00B, 0x010, 0x0C02),
    (0x020, 0x028, 0x0C02),
    (0x080, 0x081, 0x0C02),
    (0x0A0, 0x0A8, 0x0C0E),
    (0x0C0, 0x0C1, 0x0C02),
    (0x0C2, 0x100, 0x0C02),
];

fn put_sections(b: &mut [u8], at: usize, rows: &[(u16, u16, u16)]) {
    let v: Vec<u16> = rows.iter().flat_map(|&(s, e, d)| [s, e, d]).collect();
    put16(b, at, &v);
}

#[test]
fn the_mmu_section_table_is_found_with_its_rows() {
    let mut b = vec![0x77u8; 0x400];
    put_sections(&mut b, 0x102, &SECTIONS);
    put_sections(&mut b, 0x102 + 6 * SECTIONS.len(), &[(0, 0, 0)]);
    let t = mmu::find(&b);
    assert_eq!(t.len(), SECTIONS.len());
    assert_eq!((t[4].start_mb, t[4].end_mb, t[4].desc), (0x0A0, 0x0A8, 0x0C0E));
}

#[test]
fn mmu_rows_that_overlap_are_not_sections_or_do_not_end_are_no_table() {
    for bad in [
        (0x00Au16, 0x010u16, 0x0C02u16),
        (0x00B, 0x010, 0x0C01),
        (0x00B, 0x00B, 0x0C02),
    ] {
        let mut rows = SECTIONS;
        rows[1] = bad;
        let mut b = vec![0x77u8; 0x400];
        put_sections(&mut b, 0x100, &rows);
        put_sections(&mut b, 0x100 + 6 * rows.len(), &[(0, 0, 0)]);
        assert!(mmu::find(&b).is_empty(), "{bad:?}");
    }
    // four rows are too few
    let mut b = vec![0x77u8; 0x400];
    put_sections(&mut b, 0x100, &SECTIONS[..4]);
    put_sections(&mut b, 0x100 + 24, &[(0, 0, 0)]);
    assert!(mmu::find(&b).is_empty());
}
