// SPDX-License-Identifier: MPL-2.0

//! The volumes of a DiskOnChip read from its cells: one that goes on on the second floor, a unit written anew, and
//! tables and units that say what no chip holds.

use ngfxe_card::disk::{BLOCKS_MAX, Disk, DiskError, ERASED, FLOOR, is_chip};
use ngfxe_card::images;
use ngfxe_card::volumes::{IN_USE, ROWS, SECTOR, SECTORS, TABLE, UNIT, UNITS, drive, files_in, volumes};

/// A page with its spare bytes.
const CELL: usize = SECTOR + 16;
/// No unit before this one.
const FIRST: u16 = 0xFFFF;
/// The first and the last unit of the volume over both floors, as in the 9500's tables, and of the one behind it.
const LONG: (u32, u32) = (12, 1362);
const SHORT: (u32, u32) = (1366, 2047);

/// Programs `data` and `beside` after it into cell `n` of unit `u`.
fn put(disk: &mut Disk, u: u32, n: usize, data: &[u8], beside: &[u8]) {
    let block = disk.block_mut(2 * u + (n as u32 & 1)).unwrap();
    let cell = &mut block[n / 2 * CELL..][..CELL];
    cell[..data.len()].copy_from_slice(data);
    cell[SECTOR..][..beside.len()].copy_from_slice(beside);
}

/// Writes the sectors `sectors` of `b`s into unit `u`, which holds the volume's unit `number` and goes on from
/// `before`.
fn write(disk: &mut Disk, u: u32, (number, before): (u16, u16), sectors: &[usize], b: u8) {
    let [n0, n1] = number.to_le_bytes();
    let [b0, b1] = before.to_le_bytes();
    // the first cell says what the unit is, whatever sector is in it
    for (cell, s) in sectors.iter().enumerate() {
        let beside = [*s as u8, IN_USE, n0, n1, b0, b1];
        put(disk, u, cell, &[b; SECTOR], &beside[..if cell == 0 { 6 } else { 2 }]);
    }
}

/// A table with `rows`, each a volume's units, first and last.
fn table(rows: &[(u32, u32, u32)]) -> [u8; SECTOR] {
    let mut t = [0; SECTOR];
    t[..TABLE.len()].copy_from_slice(TABLE);
    for (at, (units, first, last)) in ROWS.iter().zip(rows) {
        for (o, w) in [(0, units), (0x14, first), (0x18, last)] {
            t[at + o..][..4].copy_from_slice(&w.to_le_bytes());
        }
    }
    t
}

/// A chip of two floors with the tables of a 9500's.
fn formatted() -> Disk {
    let mut disk = Disk::erased(BLOCKS_MAX).unwrap();
    put(&mut disk, 5, 0, &table(&[(1012, LONG.0, 0)]), &[]);
    let second = table(&[(339, 0, LONG.1), (682, SHORT.0, SHORT.1)]);
    put(&mut disk, UNITS + 5, 0, &second, &[]);
    disk
}

/// All sectors of a unit in their order.
fn all() -> Vec<usize> {
    (0..SECTORS).collect()
}

#[test]
fn a_volume_goes_on_on_the_second_floor() {
    let mut disk = formatted();
    write(&mut disk, LONG.0 + 3, (0, FIRST), &all(), 1);
    // the second floor's, and its sectors not in their order
    write(&mut disk, UNITS + 40, (1, FIRST), &[7, 3], 2);
    write(&mut disk, LONG.1, (3, FIRST), &[0], 3);
    write(&mut disk, SHORT.0, (0, FIRST), &all(), 9);
    let found = volumes(&disk);
    let [long, short] = &found[..] else {
        panic!("{} volumes", found.len())
    };
    assert_eq!((long.units(), short.units()), (4, 1));
    let bytes = long.bytes();
    assert_eq!(bytes.len(), 4 * UNIT);
    assert!(bytes[..UNIT].iter().all(|b| *b == 1));
    let sector = |at: usize| (bytes[at], bytes[at + SECTOR - 1]);
    for s in 0..SECTORS {
        let written = if s == 7 || s == 3 { 2 } else { 0 };
        assert_eq!(sector(UNIT + s * SECTOR), (written, written), "{s}");
    }
    assert!(
        bytes[2 * UNIT..3 * UNIT].iter().all(|b| *b == 0),
        "a unit there is none of"
    );
    assert_eq!((sector(3 * UNIT).0, sector(3 * UNIT + SECTOR).0), (3, 0));
    assert_eq!(short.bytes(), vec![9; UNIT]);
    // any part of it, also past what is in use and past its end
    assert_eq!(long.read(UNIT - 3, 7 * SECTOR), bytes[UNIT - 3..][..7 * SECTOR]);
    assert_eq!(long.read(9 * UNIT + 1, 5), [0; 5]);
    assert_eq!(short.read(usize::MAX, 5), [0; 5]);
}

#[test]
fn a_sector_is_the_newest_units_that_has_it() {
    let mut disk = formatted();
    // unit 0 written three times over: the third goes on from the second, on the other floor
    write(&mut disk, LONG.0 + 9, (0, FIRST), &all(), 1);
    write(&mut disk, UNITS, (0, 9), &[4, 5, 6], 2);
    write(&mut disk, LONG.0, (0, (UNITS - LONG.0) as u16), &[5], 3);
    // and one sector twice in it, the second time the newer
    put(&mut disk, LONG.0, 1, &[4; SECTOR], &[8, IN_USE]);
    put(&mut disk, LONG.0, 2, &[5; SECTOR], &[8, IN_USE]);
    let found = volumes(&disk);
    let bytes = found[0].bytes();
    assert_eq!(bytes.len(), UNIT);
    let of = |s: usize| match s {
        4 | 6 => 2,
        5 => 3,
        8 => 5,
        _ => 1,
    };
    for (s, sector) in bytes.chunks(SECTOR).enumerate() {
        assert!(sector.iter().all(|b| *b == of(s)), "sector {s}");
    }
}

#[test]
fn what_no_chip_holds_is_left_out() {
    assert!(volumes(&Disk::default()).is_empty() && volumes(&Disk::erased(FLOOR).unwrap()).is_empty());
    // rows that end before they start or past the chip, and one that goes on where there is no floor
    let mut disk = Disk::erased(FLOOR).unwrap();
    put(&mut disk, 0, 0, &table(&[(1, 9, 8), (1, 9, UNITS)]), &[]);
    assert!(volumes(&disk).is_empty());
    put(&mut disk, 0, 0, &table(&[(1, 9, 0), (0, 9, 20)]), &[]);
    assert!(volumes(&disk).is_empty());

    let mut disk = formatted();
    // two that go on from each other, one from itself, one from no unit, one past the volume's end
    write(&mut disk, LONG.0, (0, 1), &all(), 1);
    write(&mut disk, LONG.0 + 1, (0, 0), &all(), 2);
    write(&mut disk, LONG.0 + 2, (1, 2), &all(), 3);
    write(&mut disk, LONG.0 + 3, (2, 5000), &all(), 4);
    write(&mut disk, LONG.0 + 4, (0xFFFE, FIRST), &all(), 5);
    let found = volumes(&disk);
    let bytes = found[0].bytes();
    assert_eq!(bytes.len(), 3 * UNIT);
    assert!(bytes[..2 * UNIT].iter().all(|b| *b == 0));
    assert!(bytes[2 * UNIT..].iter().all(|b| *b == 4));
}

/// The drive is the volume that begins with a boot sector, wherever the tables name it, by the chip's file and by its raw
/// contents; the memory of a phone with a NAND is its NOR and the NAND.
#[test]
fn the_memory_a_phone_keeps_its_files_in() {
    let mut disk = formatted();
    write(&mut disk, LONG.0, (0, FIRST), &all(), 1);
    assert_eq!(drive(&disk), vec![ERASED; UNIT], "a drive the phone has not made yet");
    let mut boot = [2; SECTOR];
    boot[0] = 0xE9;
    boot[SECTOR - 2..].copy_from_slice(&[0x55, 0xAA]);
    put(&mut disk, SHORT.0, 0, &boot, &[0, IN_USE, 0, 0, 0xFF, 0xFF]);
    let there = drive(&disk);
    assert_eq!((there.len(), &there[..SECTOR]), (UNIT, &boot[..]));

    let nor = vec![7; 64];
    for chip in [disk.to_file(), disk.raw()] {
        assert!(is_chip(&chip, chip.len() as u64));
        assert_eq!(files_in(nor.clone(), chip, |_| panic!("no images")), Ok(there.clone()));
    }
    assert_eq!(
        files_in(nor.clone(), vec![8; 32], |_| ()),
        Ok([&[7; 64][..], &[8; 32]].concat())
    );
    assert_eq!(files_in(nor.clone(), Vec::new(), |_| ()), Ok(nor.clone()));
    // cut in what the chip was made with; what is cut of the additions is left out
    let mut damaged = disk.to_file();
    damaged.truncate(20);
    assert_eq!(files_in(nor, damaged, |_| ()), Err(DiskError::Damaged));
}

/// The images' volume is the one that begins with a directory whose sum is right, or with a copy of it 16 KiB on; it goes
/// beside the drive.
#[test]
fn the_volume_a_phone_starts_from() {
    let mut directory = [0; SECTOR];
    for (at, w) in [
        (0x00, images::DIRECTORY),
        (0x0C, SECTOR as u32),
        (0x28, 2),
        (images::ROWS.0, 5),
        (images::ROWS.0 + 4, 0x8000),
        (images::ROWS.0 + 12, 700),
        (images::ROWS.0 + 16, 0xABCD),
        (images::ROWS.0 + images::ROWS.1, 6),
    ] {
        directory[at..][..4].copy_from_slice(&w.to_le_bytes());
    }
    let sum = images::sum(&directory[8..]).to_le_bytes();
    directory[4..8].copy_from_slice(&sum);
    let rows = |disk: &Disk| {
        let v = images::volume(disk)?;
        images::directory(|at, len| v.read(at, len))
    };
    // the first cell of the unit, and the one 16 KiB on
    for cell in [0, 32] {
        let mut disk = formatted();
        assert_eq!(rows(&disk), None);
        write(&mut disk, LONG.0, (0, FIRST), &all(), 1);
        put(
            &mut disk,
            LONG.0,
            cell,
            &directory,
            &[cell as u8, IN_USE, 0, 0, 0xFF, 0xFF],
        );
        let found = rows(&disk).expect("a directory");
        let row = images::Row {
            id: 5,
            at: 0x8000,
            len: 700,
            sum: 0xABCD,
        };
        assert_eq!((found.len(), found[0], found[1].id), (2, row, 6));
        assert_eq!(row.range(), 0x8000..0x8000 + 700);
        let mut given = 0;
        let drive = files_in(Vec::new(), disk.to_file(), |v| given = v.units());
        assert_eq!((drive, given), (Ok(vec![ERASED; UNIT]), 1));
        // another word in it
        put(&mut disk, LONG.0, cell, &[directory[0], 0xFF], &[]);
        assert_eq!(rows(&disk), None);
    }
}
