// SPDX-License-Identifier: MPL-2.0

//! A little-endian phone of two memories, synthesised: the 6230's shape. Its NOR is [`super::phone`]'s image with every number
//! of its header, its tables and its permanent memory turned, and its addresses from 0; its NAND, after it, has a FAT volume in
//! it ([`super::nand`]).
//!
//! Validated by: the same reader lists the 6230's own files as the phone does.

use super::phone::{LEN, PAGE, PAGES_BASE, PhoneSpec, phone, tables};
use super::pmm::{BASE, Tables, lay_tables};

/// A record's header.
const RECORD: usize = 16;
/// The FileManager's object record.
const OBJECT: u16 = 157;

fn turn(b: &mut [u8], at: usize, width: usize) {
    b[at..at + width].reverse();
}

/// Turns the `n` numbers of `width` bytes from `at` on.
fn turn_all(b: &mut [u8], at: usize, width: usize, n: usize) {
    for k in 0..n {
        turn(b, at + k * width, width);
    }
}

/// The address at `at`, big-endian, as a little-endian one from 0.
fn rebase(b: &mut [u8], at: usize) {
    let a = u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    b[at..at + 4].copy_from_slice(&a.wrapping_sub(BASE).to_le_bytes());
}

/// The marks and the window of a little-endian image's header: its first 512 bytes.
fn header(nor: &mut [u8], mcu: u32) {
    nor[..0x200].fill(0);
    nor[0x100..0x104].copy_from_slice(&[0x7E, 0xAD, 0x1B, 0xB6]);
    nor[0x128..0x12C].copy_from_slice(b"KaeP");
    nor[0x174..0x178].copy_from_slice(&0x200u32.to_le_bytes());
    nor[0x178..0x17C].copy_from_slice(&mcu.to_le_bytes());
    nor[0x1E0..0x1E4].copy_from_slice(&0x200u32.to_le_bytes());
}

fn turn_tables(nor: &mut [u8], t: &Tables, types: usize) {
    for at in (t.devices_at..t.table_at - 2).step_by(10) {
        turn(nor, at, 2);
    }
    for k in 0..t.pages.len() {
        rebase(nor, t.table_at + 4 * k);
    }
    turn_all(nor, t.ids_at, 2, types);
    for k in 0..types {
        let d = t.desc_at + 12 * k;
        turn(nor, d, 4);
        turn_all(nor, d + 4, 2, 2);
    }
    turn_all(nor, t.sizes_at, 4, 5);
}

fn turn_object(o: &mut [u8]) {
    turn_all(o, 0, 2, 0xC8 / 2 + 1);
    turn(o, 0xD0, 4);
    turn_all(o, 0xD4, 2, 2);
    turn_all(o, 0xD8, 4, 2);
}

/// Turns the records of `page`, and what they hold where that is the phone's own.
fn turn_page(page: &mut [u8]) {
    turn_all(page, 0, 2, 4);
    turn(page, 8, 4);
    let mut at = 12;
    while at + RECORD < page.len() && page[at..at + 4] != [0xFF; 4] {
        let total = u32::from_be_bytes([page[at + 12], page[at + 13], page[at + 14], page[at + 15]]) as usize;
        let id = u16::from_be_bytes([page[at + 2], page[at + 3]]);
        turn_all(page, at, 2, 3);
        turn_all(page, at + 8, 4, 2);
        let payload = at + RECORD;
        if id == OBJECT {
            turn_object(&mut page[payload..at + total]);
        } else if page[at + 6] == 0 {
            // a file in pieces: their count and their addresses
            turn(page, payload, 2);
            for a in (payload + 4..at + total).step_by(4) {
                rebase(page, a);
            }
        }
        at += total;
    }
}

/// The image of a phone with `spec`'s files in its NOR, `nand` after it.
#[must_use]
pub fn image(spec: &PhoneSpec, nand: &[u8]) -> Vec<u8> {
    let mut nor = phone(spec).die;
    let tables = tables();
    let t = lay_tables(&mut vec![0; 0x2_0000], super::phone::TABLES, &tables);
    turn_tables(&mut nor, &t, tables.types.len() + 1);
    header(&mut nor, 0x2_0000);
    for page in nor[(PAGES_BASE - BASE) as usize..].chunks_exact_mut(PAGE as usize) {
        if page.starts_with(&[0xF0, 0xF0]) {
            turn_page(page);
        }
    }
    assert_eq!(nor.len(), LEN, "a NOR of 16 MiB");
    nor.extend(nand);
    nor
}
