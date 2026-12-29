// SPDX-License-Identifier: MPL-2.0

//! A DiskOnChip's file: the chip as a phone was made with it, what the phone changed behind it, and what is read of a
//! file that was cut short, changed or made by another.

use ngfxe_bytes::ReadAt;
use ngfxe_card::disk::{ADDED_MAX, BLOCK, BLOCKS_MAX, Disk, DiskError, ERASED, End, FILE_MAX, FLOOR, MAGIC, Written};

/// A block of `b`s.
fn block(b: u8) -> Vec<u8> {
    vec![b; BLOCK]
}

/// The raw contents of a chip of one floor with something in blocks 3 and 9, and in the spare bytes alone of block 11.
fn raw() -> Vec<u8> {
    let mut raw = vec![ERASED; FLOOR as usize * BLOCK];
    raw[3 * BLOCK..][..BLOCK].fill(3);
    raw[9 * BLOCK + 7] = 9;
    raw[11 * BLOCK + 512] = 0x5A;
    raw
}

/// Three states of a chip after the first, and its file after each addition.
fn history() -> (Vec<Disk>, Vec<Vec<u8>>) {
    let mut now = Disk::open(&raw()).unwrap();
    let (mut w, mut file) = Written::whole(&now);
    let (mut disks, mut files) = (vec![now.clone()], vec![file.clone()]);
    let changes: [fn(&mut Disk); 3] = [
        |d| {
            d.block_mut(3).unwrap()[0] = 0;
            assert!(d.lay(2047, Some(&block(7))));
        },
        // a block the phone was made with, erased; and one of its own
        |d| {
            assert!(d.lay(9, None) && d.lay(2047, None));
        },
        |d| {
            assert!(d.lay(9, Some(&block(1))));
        },
    ];
    for change in changes {
        change(&mut now);
        let a = w.add(&now).expect("a little");
        assert_eq!(a.at, file.len() as u64);
        assert_eq!(a.after.to_le_bytes(), file[file.len() - 8..]);
        file.extend_from_slice(&a.bytes);
        disks.push(now.clone());
        files.push(file.clone());
        assert!(w.add(&now).unwrap().bytes.is_empty(), "nothing changed since");
    }
    (disks, files)
}

/// The file asks for its room once, and for no more than it takes: what the phone changed is a part of it.
#[test]
fn a_file_s_room_is_what_it_takes() {
    let mut disk = Disk::open(&raw()).unwrap();
    for n in 0..40 {
        let file = disk.to_file();
        assert_eq!(file.capacity(), file.len(), "{n} blocks changed");
        assert!(disk.lay(100 + n, Some(&block(1))));
    }
}

#[test]
fn a_file_holds_the_blocks_that_hold_something() {
    let raw = raw();
    let disk = Disk::open(&raw).unwrap();
    let file = disk.to_file();
    assert!(file.starts_with(&MAGIC));
    // blocks 3, 9 and the one with spare bytes alone
    assert_eq!(file.len(), 20 + 3 * (4 + BLOCK) + 8);
    let read = Disk::open(&file).unwrap();
    assert!(read == disk && read.raw() == raw);
    // the file and the raw contents are one chip
    assert_eq!(read.made().to_le_bytes(), file[file.len() - 8..]);
    assert_eq!(read.written().count(), 0);
    assert_eq!(read.block(11).map(|b| b[512]), Some(0x5A));
    assert_eq!((read.block(4), read.block(FLOOR)), (None, None));
    // two floors, both empty
    let empty = Disk::erased(BLOCKS_MAX).unwrap();
    assert_eq!(empty.to_file().len(), 28);
    assert!(Disk::open(&empty.to_file()).unwrap() == empty);
    assert!((empty.to_file().len() as u64) < FILE_MAX);
}

#[test]
fn a_chip_is_read_as_it_is_now() {
    let mut disk = Disk::open(&raw()).unwrap();
    disk.block_mut(4).unwrap()[BLOCK - 1] = 4;
    let raw = disk.raw();
    assert_eq!(disk.len(), raw.len() as u64);
    // over a block's end, and at the chip's
    for (at, n) in [(0, 9), (4 * BLOCK - 3, 6), (5 * BLOCK - 1, 4), (raw.len() - 2, 2)] {
        let mut b = vec![0; n];
        disk.read_exact_at(at as u64, &mut b).unwrap();
        assert_eq!(b, raw[at..][..n], "{at}");
    }
    assert_eq!(disk.read_at(raw.len() as u64, &mut [0; 4]).unwrap(), 0);
    let mut over = disk.clone();
    over.undo();
    assert!(over.written().next().is_none() && disk.written().eq([4]));
}

#[test]
fn the_chip_is_read_with_what_was_added() {
    let (disks, files) = history();
    for (d, f) in disks.iter().zip(&files) {
        let read = Disk::open(f).unwrap();
        assert!(read == *d);
        assert_eq!(read.made(), disks[0].made(), "the chip as made stays");
        // a later start adds to it on
        let mut w = Written::opened(&read, End::of(f).expect("a whole file")).unwrap();
        let mut next = d.clone();
        next.block_mut(100).unwrap()[5] = 5;
        let a = w.add(&next).unwrap();
        assert!(Disk::open(&[f.as_slice(), &a.bytes].concat()).unwrap() == next);
        // written whole, it has the chip as made and one addition
        assert!(Disk::open(&d.to_file()).unwrap() == *d);
    }
    // what is erased takes no room: blocks 9 and 2047
    assert_eq!(files[2].len() - files[1].len(), 4 + 2 * 4 + 8);
    let last = disks.last().unwrap();
    assert!(last.written().eq([3, 9]));
    let made = last.as_made();
    assert!(made.written().next().is_none() && made.made() != last.made() && made.raw() == last.raw());
}

#[test]
fn an_addition_cut_short_or_changed_is_left_out() {
    let (disks, files) = history();
    let whole = files.last().unwrap();
    for (n, f) in files.iter().enumerate().skip(1) {
        let before = files[n - 1].len();
        for end in [before + 1, before + 9, f.len() - 9, f.len() - 1] {
            assert!(Disk::open(&whole[..end]).unwrap() == disks[n - 1], "{n}: {end}");
            assert_eq!(End::of(&whole[..end]), None);
        }
        // a changed byte costs that addition and those behind it
        let mut bad = whole.clone();
        bad[before + 6] ^= 1;
        assert!(Disk::open(&bad).unwrap() == disks[n - 1]);
    }
}

#[test]
fn a_file_in_pieces_is_the_whole_one() {
    let (disks, _) = history();
    // as made, and with what a phone changed
    for disk in disks {
        let mut file = Vec::new();
        let mut w = Written::in_pieces(&disk, &mut |b| file.extend_from_slice(b));
        let (mut whole, all) = Written::whole(&disk);
        assert!(file == all && disk.to_file() == all);
        // and it is added to as that one is
        let mut next = disk.clone();
        next.block_mut(100).unwrap()[5] = 5;
        assert_eq!(w.add(&next), whole.add(&next));
    }
}

#[test]
fn a_file_is_written_whole_again_after_much() {
    let mut now = Disk::open(&raw()).unwrap();
    let (mut w, _) = Written::whole(&now);
    let most = ADDED_MAX as usize / (BLOCK + 4);
    for n in 0..most as u32 - 1 {
        now.block_mut(n).unwrap()[0] = n as u8 & 0x3F | 0x40;
        assert!(w.add(&now).is_some(), "{n}");
    }
    now.block_mut(2000).unwrap()[0] = 1;
    now.block_mut(2001).unwrap()[0] = 1;
    assert!(w.add(&now).is_none());
    // what it was written whole with does not count
    let (_, file) = Written::whole(&now);
    let end = End::of(&file).unwrap();
    let mut w = Written::opened(&now, end).unwrap();
    now.block_mut(2002).unwrap()[0] = 1;
    assert!(w.add(&now).is_some());
    // another chip's file is not added to
    assert!(w.add(&now.as_made()).is_none() && Written::opened(&now.as_made(), end).is_none());
}

#[test]
fn what_is_no_chip_is_said() {
    let file = Disk::open(&raw()).unwrap().to_file();
    for end in [8, 19, 40, file.len() - 1] {
        assert_eq!(Disk::open(&file[..end]).err(), Some(DiskError::Damaged), "{end}");
    }
    let with = |at: usize, b: &[u8]| {
        let mut f = file.clone();
        f[at..][..b.len()].copy_from_slice(b);
        Disk::open(&f).err()
    };
    assert_eq!(with(8, &2u32.to_le_bytes()), Some(DiskError::Later(2)));
    // another count of blocks in the chip or in the file, a block out of its place, one that is erased, a changed byte
    assert_eq!(with(12, &7u32.to_le_bytes()), Some(DiskError::Damaged));
    assert_eq!(with(16, &u32::MAX.to_le_bytes()), Some(DiskError::Damaged));
    assert_eq!(with(20, &2048u32.to_le_bytes()), Some(DiskError::Damaged));
    assert_eq!(with(20, &10u32.to_le_bytes()), Some(DiskError::Damaged));
    assert_eq!(with(24, &block(ERASED)), Some(DiskError::Damaged));
    assert_eq!(with(30, &[0]), Some(DiskError::Damaged));
    // raw contents of another size
    assert_eq!(Disk::open(&[]).err(), Some(DiskError::Size(0)));
    assert_eq!(Disk::open(&block(0)).err(), Some(DiskError::Size(BLOCK as u64)));
    assert_eq!(End::of(&raw()), None);
    assert!(Disk::erased(1).is_none());
    let mut d = Disk::erased(FLOOR).unwrap();
    assert!(!d.lay(FLOOR, None) && !d.lay(0, Some(&[1])) && d.block_mut(FLOOR).is_none());
}
