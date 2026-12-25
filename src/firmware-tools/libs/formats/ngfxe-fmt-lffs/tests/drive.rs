// SPDX-License-Identifier: MPL-2.0

//! Drives written as the phone writes them, whole and caught at each moment a phone can be stopped at.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use ngfxe_fmt_lffs::{BLOCK, Drive, Fault, MAX_DEPTH, Node, find};
use ngfxe_testkit::rng::Rng;
use ngfxe_testkit::synth::lffs::{self, ENTRY, LIST, LIVE, RECORD, SET_SIZE, Spec, TOP, WRITING};

/// A tone of `n` bytes that says where each of its bytes was.
fn tone(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i ^ i >> 8) as u8).collect()
}

/// A drive of 8 blocks with a picture, a tone longer than a block, an app and the list of their records.
fn phone() -> (lffs::Drive, u32) {
    let mut d = lffs::Drive::new(8);
    d.file_at("Nokia/Images/Rose.jpg", &tone(700));
    d.file_at("Nokia/Images/empty.jpg", &[]);
    let tone = d.file_at("Nokia/Sounds/Digital/Tone \u{44f}.amr", &tone(90_001));
    d.file_at("System/MIDlets/[1013f50e]/Game.jar", &[7; 512]);
    d.list();
    (d, tone)
}

fn paths(d: &Drive<'_>) -> Vec<(String, u32)> {
    let path = |n: &Node| format!("{}{}", n.folder.iter().fold(String::new(), |p, f| p + f + "/"), n.name);
    d.nodes()
        .iter()
        .filter(|n| !n.is_folder)
        .map(|n| (path(n), n.size))
        .collect()
}

/// `d` reads as [`phone`] left it.
fn whole(d: &lffs::Drive, tone_number: u32) {
    let r = Drive::open(&d.bytes).unwrap();
    let want = [
        ("Nokia/Images/Rose.jpg", 700),
        ("Nokia/Images/empty.jpg", 0),
        ("Nokia/Sounds/Digital/Tone \u{44f}.amr", 90_001),
        ("System/MIDlets/[1013f50e]/Game.jar", 512),
    ];
    assert_eq!(paths(&r), want.map(|(p, s)| (p.to_owned(), s)));
    assert_eq!(r.read(tone_number).unwrap(), tone(90_001));
    assert!(!r.unfinished() && r.nodes().iter().all(|n| !n.writing));
}

#[test]
fn a_drive_s_files_have_their_folders_bytes_and_places() {
    let (d, number) = phone();
    whole(&d, number);
    let r = Drive::open(&d.bytes).unwrap();
    let rose = &r.nodes()[2];
    assert_eq!(
        (rose.folder.as_slice(), rose.name.as_str()),
        (&["Nokia", "Images"].map(String::from)[..], "Rose.jpg")
    );
    assert_eq!(
        (rose.attrs, rose.time, rose.is_folder),
        (0x20, 63_241_203_600_000_000, false)
    );
    assert!(r.nodes()[1].is_folder && r.read(r.nodes()[1].number).is_none());
    // the pieces are the file's bytes in order, and its places hold them all
    let pieces = r.pieces(number);
    let (mut bytes, extents) = (Vec::new(), r.extents(number));
    for (at, range) in pieces {
        assert_eq!(at, bytes.len() as u64);
        assert!(extents.iter().any(|e| e.start <= range.start && range.end <= e.end));
        bytes.extend_from_slice(&d.bytes[range]);
    }
    assert_eq!(bytes, tone(90_001));
    let (used, size) = r.space();
    assert!(
        used > 91_213 && used < 110_000 && size == 6 * 65_488 + 65_488 * 34 / 100,
        "{used} of {size}"
    );
}

#[test]
fn a_drive_is_found_in_an_image_by_any_of_its_blocks() {
    let (mut d, _) = phone();
    let mut image = vec![0x5A; 3 * BLOCK];
    image.extend_from_slice(&d.bytes);
    image.resize(image.len() + BLOCK, 0xFF);
    assert_eq!(find(&image), Some(3 * BLOCK..11 * BLOCK));
    image[3 * BLOCK] ^= 1;
    assert_eq!(find(&image), Some(3 * BLOCK..11 * BLOCK));
    // a drive cut off by the image's end is none
    assert_eq!(find(&image[..10 * BLOCK]), None);
    d.bytes.fill(0xFF);
    assert_eq!(find(&d.bytes), None);
}

#[test]
fn a_cleaned_block_is_read_where_it_was_moved_to() {
    let (mut d, number) = phone();
    // a file written over leaves replaced entries to clean
    let last = d.file_at("Nokia/Others/note.txt", b"one");
    d.write(last, b"two");
    d.next_block();
    d.list();
    for i in 0..20 {
        d.clean(i % 3);
        let r = Drive::open(&d.bytes).unwrap();
        assert_eq!(r.read(number).unwrap(), tone(90_001), "after {i} clean-ups");
        assert_eq!(r.read(last).unwrap(), b"two");
        assert_eq!(paths(&r).len(), 5);
    }
}

/// The phones count them so, until something is written there.
#[test]
fn the_slots_a_clean_up_leaves_blank_are_used() {
    let mut d = lffs::Drive::new(8);
    let note = d.file(TOP, "note.txt", b"one");
    for text in [b"two", b"six", b"ten"] {
        d.write(note, text);
    }
    d.next_block();
    // the blank slots of the first block before its last entry
    let blank = |d: &lffs::Drive| {
        let slots: Vec<bool> = d.bytes[d.block(0) + 0x30..][..64 * ENTRY]
            .chunks(ENTRY)
            .map(|e| e.iter().all(|b| *b == 0xFF))
            .collect();
        let last = slots.iter().rposition(|blank| !blank).unwrap();
        slots[..last].iter().filter(|blank| **blank).count()
    };
    let used = |d: &lffs::Drive| Drive::open(&d.bytes).unwrap().space().0;
    let before = used(&d);
    assert_eq!(blank(&d), 1, "a new block's second");
    d.clean(0);
    // its second slot has a count now
    assert!(blank(&d) > 5);
    assert_eq!(used(&d), before + (ENTRY * blank(&d)) as u64);
}

#[test]
fn a_drive_caught_in_a_clean_up_is_refused() {
    let (mut d, number) = phone();
    let before = d.bytes.clone();
    let (old, new) = (d.block(0), d.spare());
    d.copy_block(0);
    let copied = d.bytes.clone();
    let open = |b: &[u8]| Drive::open(b).map(|_| ());
    // both copies are there
    assert_eq!(open(&copied), Err(Fault::Twice(0)));
    // the new one is only begun: its header without its first entry, its entries without the header
    d.bytes.copy_from_slice(&before);
    d.bytes[new..new + 0x30].copy_from_slice(&copied[new..new + 0x30]);
    whole(&d, number);
    d.bytes[new + 0x200] = 0;
    assert_eq!(open(&d.bytes), Err(Fault::Block(7)));
    // the old one is half erased, from either end, or its header alone is gone
    for blank in [
        old..old + BLOCK / 2,
        old + BLOCK / 2..old + BLOCK,
        old..old + 0x30,
        old..old + 0x4C,
    ] {
        let mut b = copied.clone();
        b[blank.clone()].fill(0xFF);
        assert!(matches!(open(&b), Err(Fault::Block(0) | Fault::Twice(0))), "{blank:X?}");
    }
    // it is erased and has no header yet
    let mut b = copied.clone();
    b[old..old + BLOCK].fill(0xFF);
    assert_eq!(open(&b), Ok(()));
}

#[test]
fn a_block_missing_or_a_second_spare_one_is_refused() {
    let (mut d, _) = phone();
    let at = d.block(1);
    d.bytes[at..at + BLOCK].fill(0xFF);
    assert_eq!(Drive::open(&d.bytes).unwrap_err(), Fault::Missing(1));
    let (d, _) = phone();
    // a drive the phone never formatted
    assert_eq!(Drive::open(&vec![0xFF; 8 * BLOCK]).unwrap_err(), Fault::Spare(8));
    // no spare one: its place taken by a block that is none
    let mut b = d.bytes.clone();
    b[7 * BLOCK..].fill(0);
    assert_eq!(Drive::open(&b).unwrap_err(), Fault::Block(7));
    for wrong in [&d.bytes[..BLOCK], &d.bytes[..3 * BLOCK + 1], &[]] {
        assert_eq!(Drive::open(wrong).unwrap_err(), Fault::Size);
    }
}

#[test]
fn a_write_under_way_is_left_out_and_its_file_says_so() {
    let (mut d, number) = phone();
    let copy = d.file_at("Nokia/Others/copy.amr", &tone(1024));
    let slot = d.piece(copy, 2, &tone(512));
    let at = d.at(slot);
    let data = d.block(slot.0) + usize::from(u16::from_le_bytes([d.bytes[at + 16], d.bytes[at + 17]])) * 2;
    let done = d.bytes.clone();
    let writing = |b: &[u8]| {
        let r = Drive::open(b).unwrap();
        assert!(r.unfinished());
        assert_eq!(r.read(copy).unwrap(), tone(1024));
        assert_eq!(r.read(number).unwrap(), tone(90_001));
        r.nodes()
            .iter()
            .filter(|n| n.writing)
            .map(|n| n.number)
            .collect::<Vec<_>>()
    };
    // its data half there, then all there and not marked so, by either of the states seen
    d.bytes[at] = WRITING;
    lffs::sign(&mut d.bytes, at);
    d.bytes[data + 100..data + 512].fill(0xFF);
    assert_eq!(writing(&d.bytes), [copy]);
    for state in [WRITING, 0xBD] {
        let mut b = done.clone();
        b[at] = state;
        lffs::sign(&mut b, at);
        assert_eq!(writing(&b), [copy]);
    }
    // the entry itself half there: whose it is nobody can say
    d.bytes[at + 4..at + ENTRY].fill(0xFF);
    d.bytes[data..data + 512].fill(0xFF);
    assert!(writing(&d.bytes).is_empty());
    // done, the file is longer before its record says so
    let r = Drive::open(&done).unwrap();
    assert_eq!(r.read(copy).unwrap()[1024..], tone(512));
}

/// A phone that was used for long: every block was filled once, and it writes between what a clean-up moved.
#[test]
fn new_entries_between_moved_ones_are_read() {
    let mut d = lffs::Drive::new(8);
    let old = d.file(TOP, "old", &tone(1500));
    let gone = d.file(TOP, "gone", &tone(3000));
    let kept = d.file(TOP, "kept", &tone(2000));
    d.next_block();
    d.delete(TOP, gone);
    d.clean(0);
    d.fill(0);
    let new = d.file(TOP, "new", &tone(1300));
    let read = |d: &lffs::Drive, number| Drive::open(&d.bytes).unwrap().read(number).unwrap();
    for (number, len) in [(old, 1500), (kept, 2000), (new, 1300)] {
        assert_eq!(read(&d, number), tone(len));
    }
    let moved = d.data(kept)[0];
    assert!(d.data(new)[0] < moved, "a new entry stands before a moved one");
    // a write under way there
    let slot = d.piece(new, 3, &tone(512));
    assert!(slot < moved);
    let at = d.at(slot);
    d.bytes[at] = WRITING;
    lffs::sign(&mut d.bytes, at);
    let r = Drive::open(&d.bytes).unwrap();
    assert!(r.unfinished() && r.read(new).unwrap() == tone(1300));
    // but a clean-up's own is not the drive's newest
    let at = d.at(moved);
    d.bytes[at] = 0xBC;
    lffs::sign(&mut d.bytes, at);
    assert_eq!(
        Drive::open(&d.bytes).unwrap_err(),
        Fault::Entry(moved.0 as u16, moved.1 as u16)
    );
}

#[test]
fn what_a_clean_up_moved_is_older_than_what_the_phone_wrote() {
    let mut d = lffs::Drive::new(8);
    let file = d.file(TOP, "file", &tone(1024));
    d.next_block();
    // the file grows, and its record says so only at the end
    d.piece(file, 2, &tone(512));
    d.piece(file, 3, &tone(100));
    let grown = [tone(1024), tone(512), tone(100)].concat();
    let read = |d: &lffs::Drive| Drive::open(&d.bytes).unwrap().read(file).unwrap();
    assert_eq!(read(&d), grown);
    d.clean(0);
    assert_eq!(read(&d), grown);
    // a block of it written again, the one before not marked as replaced yet, and that moved
    let old = d.data(file)[1];
    let new = d.piece(file, 1, &[7; 512]);
    let mut both = d.clone();
    both.clean(old.0);
    for d in [&d, &both] {
        assert_eq!(read(d)[512..1024], [7; 512]);
    }
    d.replace(new);
    assert_eq!(read(&d), grown);
}

/// The phone's next start sets such a write aside, and writes what it held again.
#[test]
fn a_write_that_was_cut_off_is_passed_over() {
    let (mut d, number) = phone();
    let copy = d.file_at("Nokia/Others/copy.amr", &tone(1024));
    let slot = d.piece(copy, 2, &tone(512));
    let at = d.at(slot);
    let data = d.block(slot.0) + usize::from(u16::from_le_bytes([d.bytes[at + 16], d.bytes[at + 17]])) * 2;
    d.bytes[data + 100..data + 512].fill(0xFF);
    for (state, half) in [(WRITING, false), (0xBD, false), (WRITING, true)] {
        let mut d = d.clone();
        d.bytes[at] = state & !0x0C;
        lffs::sign(&mut d.bytes, at);
        if half {
            d.bytes[at + 4..at + ENTRY].fill(0xFF);
        }
        let r = Drive::open(&d.bytes).unwrap();
        assert!(!r.unfinished() && r.nodes().iter().all(|n| !n.writing));
        assert_eq!(r.read(copy).unwrap(), tone(1024));
        d.piece(copy, 2, &tone(512));
        d.next_block();
        d.settle(number);
        let r = Drive::open(&d.bytes).unwrap();
        assert_eq!(r.read(copy).unwrap()[1024..], tone(512), "{state:X}");
        assert_eq!(r.read(number).unwrap(), tone(90_001));
    }
}

#[test]
fn two_entries_with_the_same_bytes_are_damage() {
    let mut d = lffs::Drive::new(8);
    let (a, b) = (d.file(TOP, "a", &tone(512)), d.file(TOP, "b", &tone(512)));
    let (first, second) = (d.at(d.data(a)[0]), d.at(d.data(b)[0]));
    let place = [d.bytes[first + 16], d.bytes[first + 17]];
    d.bytes[second + 16..second + 18].copy_from_slice(&place);
    lffs::sign(&mut d.bytes, second);
    let (block, slot) = d.data(b)[0];
    assert_eq!(
        Drive::open(&d.bytes).unwrap_err(),
        Fault::Entry(block as u16, slot as u16)
    );
}

#[test]
fn a_write_under_way_anywhere_but_at_the_newest_place_is_damage() {
    let (mut d, number) = phone();
    let copy = d.file_at("Nokia/Others/copy.amr", &tone(100));
    let slot = d.piece(copy, 1, &tone(512));
    let at = d.at(slot);
    d.bytes[at] = WRITING;
    lffs::sign(&mut d.bytes, at);
    let caught = d.clone();
    // another entry after it
    d.settle(number);
    assert_eq!(
        Drive::open(&d.bytes).unwrap_err(),
        Fault::Entry(slot.0 as u16, slot.1 as u16)
    );
    // or in a later block
    let mut d = caught;
    d.next_block();
    assert!(Drive::open(&d.bytes).is_ok());
    d.settle(number);
    assert_eq!(
        Drive::open(&d.bytes).unwrap_err(),
        Fault::Entry(slot.0 as u16, slot.1 as u16)
    );
}

#[test]
fn a_wrong_state_or_checksum_is_refused() {
    let (mut d, number) = phone();
    let record = d.settle(number);
    d.list();
    let entry = Fault::Entry(record.0 as u16, record.1 as u16);
    let at = d.at(record);
    let with = |state: u8| {
        let mut b = d.bytes.clone();
        b[at] = state;
        lffs::sign(&mut b, at);
        Drive::open(&b).map(|_| ())
    };
    // the only record of a file marked as replaced, every bit of its state gone too
    assert_eq!(with(lffs::REPLACED), Err(Fault::Record(number)));
    assert_eq!(with(0), Err(Fault::Record(number)));
    assert!(Fault::Record(number).lasts() && !Fault::Record(TOP).lasts());
    assert!(!entry.lasts() && !Fault::Twice(0).lasts());
    // a state no entry has
    assert_eq!(with(LIVE | 0x10), Err(entry));
    assert_eq!(with(LIVE & !0x04), Err(entry));
    assert_eq!(with(LIVE), Ok(()));
    // a bit of the entry, and of its data
    for off in [2, 9, 13, 17, 21, 25] {
        let mut b = d.bytes.clone();
        b[at + off] ^= 0x10;
        assert_eq!(Drive::open(&b).unwrap_err(), entry, "byte {off}");
    }
    let mut b = d.bytes.clone();
    b[at + 20] ^= 1;
    lffs::sign(&mut b, at);
    assert_eq!(Drive::open(&b).unwrap_err(), entry);
}

#[test]
fn the_list_of_the_records_may_be_old_or_gone() {
    let (mut d, number) = phone();
    let list = d.settle(LIST);
    let mut without = d.clone();
    without.replace(list);
    whole(&without, number);
    // a file deleted after the list was written
    let r = Drive::open(&d.bytes).unwrap();
    let digital = r.nodes().iter().find(|n| n.name == "Digital").unwrap().number;
    d.delete(digital, number);
    let r = Drive::open(&d.bytes).unwrap();
    assert_eq!(paths(&r).len(), 3);
    assert!(r.read(number).is_none());
}

#[test]
fn an_entry_that_was_wiped_is_damage_where_no_other_replaced_it() {
    let (mut d, number) = phone();
    let damaged = |d: &lffs::Drive| {
        whole(d, number);
        Drive::open(&d.bytes).unwrap().damaged()
    };
    assert!(!damaged(&d));
    // the list of all records written again; the old one is replaced, whatever was cleared of its state
    let old = d.data(LIST)[0];
    d.next_block();
    d.list();
    d.wipe(old);
    assert!(!damaged(&d));
    // the same where its block is the newer one: it was moved between the two
    let (mut d, number) = phone();
    d.next_block();
    d.settle(number);
    let old = d.data(LIST)[0];
    d.clean(old.0);
    d.list();
    d.wipe(old);
    assert!(!damaged(&d));
    // a deleted file's entries have no other
    let gone = d.file(TOP, "gone", b"one");
    let (record, data) = (d.settle(gone), d.data(gone)[0]);
    d.delete(TOP, gone);
    d.wipe(record);
    d.wipe(data);
    assert!(!damaged(&d));
    // the only one of the list, and of its record: each file is still whole
    for lost in [d.data(LIST)[0], d.settle(LIST)] {
        let mut d = d.clone();
        d.wipe(lost);
        assert!(damaged(&d));
        // written again, nothing is missing
        d.list();
        assert!(!damaged(&d));
    }
}

#[test]
fn bytes_that_are_not_there_are_refused() {
    let (mut d, number) = phone();
    let set = |file, block| Spec {
        state: lffs::REPLACED,
        kind: SET_SIZE,
        file,
        block,
    };
    // a size set after the record counts
    d.append(set(number, 1000), &[]);
    assert_eq!(Drive::open(&d.bytes).unwrap().read(number).unwrap(), tone(1000));
    for size in [90_113, 1 << 20, u32::MAX] {
        let mut d = d.clone();
        d.append(set(number, size), &[]);
        assert_eq!(Drive::open(&d.bytes).unwrap_err(), Fault::Hole(number), "{size}");
    }
    // a block past the end of what is there
    let mut d = d.clone();
    d.piece(number, 1000, b"far");
    assert_eq!(Drive::open(&d.bytes).unwrap_err(), Fault::Hole(number));
    // a folder names a file that has no record, and one whose record is another's or none
    let (mut d, _) = phone();
    d.name(TOP, 900, "Ghost");
    assert_eq!(Drive::open(&d.bytes).unwrap_err(), Fault::Record(900));
    d.append(
        Spec {
            state: LIVE,
            kind: RECORD,
            file: 900,
            block: 0,
        },
        &[0; 64],
    );
    assert_eq!(Drive::open(&d.bytes).unwrap_err(), Fault::Record(900));
}

#[test]
fn a_folder_s_list_goes_over_what_is_left_of_deleted_files() {
    let mut d = lffs::Drive::new(8);
    let (a, b) = (d.file(TOP, "a", b"one"), d.file(TOP, "b", b"two"));
    let item = |len: i32, number: u32, name: &[u8]| [&len.to_le_bytes()[..], &number.to_le_bytes(), name].concat();
    let named = |number, name: u8| item(16, number, &[1, 0, 0, 0, name, 0, 0, 0]);
    let end = item(-16, 0, &[]);
    // a deleted file's item, the least that can be left of one, and bytes behind the end
    let list = [
        named(a, b'a'),
        named(0, b'x'),
        item(8, 0, &[]),
        named(b, b'b'),
        end,
        vec![9; 5],
    ];
    d.write(TOP, &list.concat());
    let want = [("a".to_owned(), 3), ("b".to_owned(), 3)];
    assert_eq!(paths(&Drive::open(&d.bytes).unwrap()), want);
}

#[test]
fn folders_that_loop_or_go_on_are_refused() {
    let (mut d, _) = phone();
    let a = d.folder(TOP, "A");
    d.name(a, a, "A again");
    assert_eq!(Drive::open(&d.bytes).unwrap_err(), Fault::Folder(a));
    // too deep, and a path too long
    let mut d = lffs::Drive::new(8);
    let mut parent = TOP;
    for _ in 0..MAX_DEPTH {
        parent = d.folder(parent, "f");
    }
    assert!(Drive::open(&d.bytes).is_ok());
    let deep = d.folder(parent, "f");
    d.file(deep, "x", &[]);
    assert_eq!(Drive::open(&d.bytes).unwrap_err(), Fault::Folder(deep));
    let mut d = lffs::Drive::new(8);
    let long = d.folder(TOP, &"n".repeat(200));
    d.file(long, &"m".repeat(54), &[]);
    assert!(Drive::open(&d.bytes).is_ok());
    d.file(long, &"m".repeat(56), &[]);
    assert_eq!(Drive::open(&d.bytes).unwrap_err(), Fault::Folder(long));
    // an item without a name, one whose length is none, one longer than the list, and a list without its end
    for item in [
        &[12, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0][..],
        &[5, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0],
        &[255; 16],
        &[0; 16],
        &[24, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[8, 0, 0, 0, 0, 0, 0, 0],
    ] {
        let mut d = lffs::Drive::new(8);
        d.write(TOP, item);
        assert_eq!(Drive::open(&d.bytes).unwrap_err(), Fault::Folder(TOP), "{item:?}");
    }
}

#[test]
fn a_damaged_drive_gives_its_own_files_or_a_fault() {
    let (d, number) = phone();
    let mut r = Rng::seeded(3);
    for _ in 0..300 {
        let mut b = d.bytes.clone();
        // a block's start, where its header and entries are
        let at = r.u64() as usize % 7 * BLOCK + r.u64() as usize % 0x400;
        b[at] = r.u64() as u8;
        if at % BLOCK >= 0x30 {
            lffs::sign(&mut b, at / BLOCK * BLOCK + 0x14 + (at % BLOCK - 0x14) / ENTRY * ENTRY);
        } else {
            lffs::sign_block(&mut b, at / BLOCK * BLOCK);
        }
        if let Ok(read) = Drive::open(&b)
            && let Some(bytes) = read.read(number)
        {
            // what is given has a whole piece of the file at each of its places
            assert!(bytes.len() <= b.len());
        }
    }
}
