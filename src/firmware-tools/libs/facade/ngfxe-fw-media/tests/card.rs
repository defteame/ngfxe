// SPDX-License-Identifier: MPL-2.0

//! A memory card's files: a card made and read back, one with a partition table, cards nobody can read, and files added
//! and deleted in place.

use ngfxe_card::{Image, SECTOR, SECTORS_32_MB};
use ngfxe_fw_media::card::{Card, EditError, NewFile, NotChanged, Unread, add, delete, make, room};
use ngfxe_fw_media::{Mark, PhoneTime, Refusal, Store};
use ngfxe_media::Kind;

const NOW: PhoneTime = PhoneTime {
    year: 2004,
    month: 6,
    day: 1,
    hour: 12,
    minute: 30,
    second: 10,
};
const GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x00\x00\x00;";

fn card() -> Image {
    let images = [String::from("Images")];
    let old = PhoneTime { year: 2003, ..NOW };
    let files = [
        NewFile {
            folder: &images,
            name: "A dot.gif",
            data: Some(GIF),
            time: Some(old),
        },
        NewFile {
            folder: &[],
            name: "cut.gif",
            data: Some(&GIF[..10]),
            time: None,
        },
        NewFile {
            folder: &[],
            name: "Empty",
            data: None,
            time: None,
        },
    ];
    make(SECTORS_32_MB, NOW, &files).unwrap()
}

#[test]
fn a_card_s_files_are_listed_and_read() {
    let c = Card::open(&card()).unwrap();
    let [dot, cut] = c.entries() else {
        panic!("{:?}", c.entries())
    };
    assert_eq!(
        (dot.path().as_str(), cut.path().as_str()),
        ("/Images/A dot.gif", "/cut.gif")
    );
    assert_eq!(
        (dot.store, dot.kind.kind, dot.size),
        (Store::Card, Kind::Gif, GIF.len() as u64)
    );
    assert_eq!((dot.time.unwrap().year, cut.time), (2003, Some(NOW)));
    assert!(dot.id.is_on_card() && dot.id.is_in_volume() && dot.id != cut.id);
    assert!(cut.marks.has(Mark::CutShort) && !dot.marks.has(Mark::CutShort));
    assert_eq!(c.read(dot.id).unwrap(), GIF);
    let mut folders: Vec<_> = c.folders().iter().map(|f| f.path()).collect();
    folders.sort();
    assert_eq!(folders, ["/Empty", "/Images"]);
    assert_eq!(c.read(c.folders()[0].id), Err(Refusal::NoEntry(c.folders()[0].id)));
    assert_eq!(c.space(), (4 * 2048, room(SECTORS_32_MB).unwrap()));
}

/// A card as a computer may format one: the volume after a partition table.
#[test]
fn a_card_with_a_partition_table_reads_the_same() {
    let plain = card();
    let mut parted = Image::blank(2 * SECTORS_32_MB).unwrap();
    let mut table = [0; SECTOR];
    table[446 + 4] = 6;
    table[446 + 8..446 + 12].copy_from_slice(&32u32.to_le_bytes());
    table[446 + 12..446 + 16].copy_from_slice(&SECTORS_32_MB.to_le_bytes());
    table[510..].copy_from_slice(&[0x55, 0xAA]);
    parted.write(0, &table);
    for n in 0..SECTORS_32_MB {
        parted.write(n + 32, plain.sector(n).unwrap());
    }
    let (a, b) = (Card::open(&plain).unwrap(), Card::open(&parted).unwrap());
    assert_eq!(a.entries(), b.entries());
    assert_eq!(b.read(b.entries()[0].id).unwrap(), GIF);
}

#[test]
fn a_card_nobody_formatted_or_can_read_says_which() {
    let mut c = Image::blank(SECTORS_32_MB).unwrap();
    assert_eq!(Card::open(&c).unwrap_err(), Unread::Blank);
    c.write(5, &[1; SECTOR]);
    let e = Card::open(&c).unwrap_err();
    assert_eq!(
        e.to_string(),
        "the memory card's files can't be read: a boot sector whose sector size is out of range"
    );
}

#[test]
fn a_file_added_and_one_deleted_read_as_a_card_reader_left_them() {
    let song: Vec<u8> = (0..20_000u32).map(|n| (n * 7 % 251) as u8).collect();
    let music = [String::from("Music files")];
    let images = [String::from("Images")];
    let mut c = card();
    add(&mut c, &music, "A song.mp3", &song, NOW).unwrap();
    delete(&mut c, &[], "cut.gif").unwrap();
    let r = Card::open(&c).unwrap();
    let paths: Vec<String> = r.entries().iter().map(|e| e.path()).collect();
    assert_eq!(paths, ["/Images/A dot.gif", "/Music files/A song.mp3"]);
    let e = &r.entries()[1];
    assert_eq!((e.kind.kind, e.time, e.store), (Kind::Unknown, Some(NOW), Store::Card));
    assert_eq!(r.read(e.id).unwrap(), song);
    // the new folder's cluster and the song's ten taken, the one cut.gif had freed
    assert_eq!(r.space().0, (4 + 1 + 10 - 1) * 2048);
    // what can't be done leaves the card as it was
    let before = c.digest();
    assert_eq!(
        add(&mut c, &images, "a DOT.gif", GIF, NOW),
        Err(NotChanged::Edit(EditError::There(String::from("a DOT.gif"))))
    );
    assert_eq!(
        delete(&mut c, &music, "none.mp3").unwrap_err().to_string(),
        "there is no file none.mp3"
    );
    assert_eq!(c.digest(), before);
    assert_eq!(
        delete(&mut Image::blank(SECTORS_32_MB).unwrap(), &[], "a").unwrap_err(),
        NotChanged::Unread(Unread::Blank)
    );
}

#[test]
fn a_card_with_a_partition_table_is_changed_in_its_volume() {
    let plain = card();
    let mut parted = Image::blank(2 * SECTORS_32_MB).unwrap();
    let mut table = [0; SECTOR];
    table[446 + 4] = 6;
    table[446 + 8..446 + 12].copy_from_slice(&32u32.to_le_bytes());
    table[446 + 12..446 + 16].copy_from_slice(&SECTORS_32_MB.to_le_bytes());
    table[510..].copy_from_slice(&[0x55, 0xAA]);
    parted.write(0, &table);
    for n in 0..SECTORS_32_MB {
        parted.write(n + 32, plain.sector(n).unwrap());
    }
    add(&mut parted, &[], "Note.txt", b"a note", NOW).unwrap();
    assert_eq!(parted.sector(0).unwrap(), &table);
    let r = Card::open(&parted).unwrap();
    let note = r.entries().iter().find(|e| e.name == "Note.txt").unwrap();
    assert_eq!(r.read(note.id).unwrap(), b"a note");
}
