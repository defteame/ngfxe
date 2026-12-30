// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's files, followed: its C: drive and its ROM's tones by the names its File manager gives, the listing
//! kept while the phone cleans its flash up, and what is said where its memory does not read.

mod support;

use std::collections::BTreeMap;

use ngfxe_app_files::card::{Given, SECTORS_32_MB, new_card};
use ngfxe_app_files::reader::{BLOCK, Head, MadeFrom, QUIET_US, Reader};
use ngfxe_app_files::{About, Batch, Chosen, Next, PhoneTime};
use ngfxe_app_proto::protocol::{DriveList, DriveName, FileGroup, FileMark, FilesState, PhoneFile, Space};
use ngfxe_card::volumes::is_boot_sector;
use ngfxe_testkit::synth::images::Images;
use ngfxe_testkit::synth::lffs::{Drive, LIST};
use ngfxe_testkit::synth::wd2;
use support::{amr, gif, jar, jpeg};

const MIDI: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x04\0\xFF\x2F\0";
const GAME: &str =
    "MIDlet-Name: Snake EX\r\nMIDlet-Version: 1.0\r\nMIDlet-Vendor: N\r\nMIDlet-1: Snake EX, icon.png, a.M\r\n";

const NOT_STARTED: &str = "This phone's memory can't be shown until it has been started once";
const NOT_READ: &str = "This phone's memory can't be read";
const CUT_OFF: &str = "This phone's memory can't be read. Starting the phone may help.";
const DAMAGED: &str =
    "This phone's memory is damaged. Only a reset to factory state repairs it, and that erases the phone.";

/// The drive's first block in the image.
const FIRST: u32 = 2 * wd2::DIE0 / BLOCK as u32;

fn drive() -> Drive {
    let mut d = Drive::new(8);
    d.file_at("Nokia/Images/Photo.jpg", &jpeg(1));
    d.file_at("Nokia/Sounds/Digital/Clip.amr", &amr());
    d.file_at("Nokia/Note.gif", &gif());
    d.file_at("Nokia/Images/_PAlbTN/Photo.jpg", &gif());
    d.file_at("System/Data/Contacts.cdb", b"the phone's own");
    d.file_at("System/MIDlets/[1013f50e]/Snake.jar", &jar(GAME));
    d.list();
    d
}

/// The drive of a phone that was never started.
fn blank() -> Drive {
    let mut d = Drive::new(8);
    d.bytes.fill(0xFF);
    d
}

/// [`drive`] after a clean-up that lost a file's record: the only one there is marked as replaced.
fn damaged() -> Drive {
    let mut d = drive();
    let lost = d.file_at("Nokia/Images/Lost.jpg", &jpeg(3));
    let record = d.settle(lost);
    d.list();
    d.replace(record);
    d
}

/// [`drive`] after one that lost an entry of the drive's own list of records: every file reads.
fn half_damaged() -> Drive {
    let mut d = drive();
    d.wipe(d.data(LIST)[0]);
    d
}

fn phone(d: &Drive) -> Vec<u8> {
    phone_with(d, &[("Nokia/Sounds/Digital/Nokia tune.mid", MIDI)])
}

/// The phone of drive `d` with the files `rom` in its ROM.
fn phone_with(d: &Drive, rom: &[(&str, &[u8])]) -> Vec<u8> {
    wd2::phone(&wd2::core(7), rom, &d.bytes)
}

fn whole(running: bool, guest_us: u64) -> Head {
    Head {
        whole: true,
        followed: true,
        running,
        guest_us,
        ..Head::default()
    }
}

/// The whole drive of `image` as a running phone's changed blocks, seen to change at `guest_us`.
fn changed(image: &[u8], guest_us: u64) -> (Head, Vec<u8>) {
    let blocks: Vec<u32> = (FIRST..(image.len() / BLOCK) as u32).collect();
    let head = Head {
        running: true,
        followed: true,
        guest_us,
        changed: blocks.iter().map(|b| (*b, guest_us)).collect(),
        blocks,
        ..Head::default()
    };
    (head, image[FIRST as usize * BLOCK..].to_vec())
}

/// Time alone went by.
fn later(guest_us: u64) -> Head {
    Head {
        running: true,
        followed: true,
        guest_us,
        ..Head::default()
    }
}

fn card() -> Vec<u8> {
    card_of(&["Sounds/Trip/a.gif", "b.gif"])
}

/// A card with a picture at each of `paths`.
fn card_of(paths: &[&str]) -> Vec<u8> {
    let given = |p: &&str| Given {
        path: (*p).to_owned(),
        data: Some(gif()),
        time: None,
    };
    let files: Vec<Given> = paths.iter().map(given).collect();
    let now = PhoneTime::new(2004, [6, 1, 12, 0, 0]).unwrap();
    new_card(SECTORS_32_MB, now, &files).unwrap().to_file()
}

/// Each file's folder and name, `/` between them.
fn listed(files: &[PhoneFile]) -> Vec<String> {
    let path = |f: &PhoneFile| format!("{}/{}", f.folder.join("/"), f.view.name.as_deref().unwrap_or_default());
    files.iter().map(path).collect()
}

const PHONE: [&str; 5] = [
    "Phone memory/Note.gif",
    "Images/Photo.jpg",
    "Sound clips/Digital/Clip.amr",
    "Sound clips/Digital/Nokia tune.mid",
    "Java apps/Snake.jar",
];

#[test]
fn a_phone_at_rest_is_listed_as_its_file_manager_shows_it() {
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), phone(&drive()));
    let v = r.view();
    assert_eq!((v.state, v.error.as_deref()), (FilesState::Ready, None));
    assert_eq!(listed(&v.files), PHONE);
    let groups: Vec<FileGroup> = v.files.iter().map(|f| f.group).collect();
    let want = [
        FileGroup::Pictures,
        FileGroup::Photos,
        FileGroup::Sounds,
        FileGroup::Sounds,
        FileGroup::Apps,
    ];
    assert_eq!(groups, want);
    // the ROM's tone came with the phone
    let badges: Vec<bool> = v
        .files
        .iter()
        .map(|f| f.view.marks.contains(&FileMark::Prebuilt))
        .collect();
    assert_eq!(badges, [false, false, false, true, false]);
    // a person's files can be named to the phone; not that tone, nor an installed app's
    let named: Vec<bool> = v.files.iter().map(|f| f.held.is_some()).collect();
    assert_eq!(named, [true, true, true, false, false]);
    assert!(v.messages.is_empty());
    assert_eq!(v.apps.len(), 1);
    assert_eq!((v.apps[0].name.as_str(), v.apps[0].held.is_none()), ("Snake EX", true));
    let Some(Space { used, size }) = v.memory else {
        panic!("how full the drive is")
    };
    assert!(used > 500 && used < 10_000 && size > 4 * 65_000, "{used} of {size}");
    let photo = r.rows().iter().find(|r| r.entry.name == "Photo.jpg").unwrap();
    assert_eq!(r.bytes(&photo.id, None), Ok((jpeg(1).into(), None)));
}

#[test]
fn what_came_with_the_phone_is_what_its_image_had() {
    let prebuilt = |image: &[u8], from| {
        let mut r = Reader::new("k");
        r.prebuilt_of(image, from).expect("the image's files");
        let mut d = drive();
        d.file_at("Nokia/Images/New.jpg", &jpeg(2));
        d.list();
        r.flash(whole(false, 0), phone(&d));
        let v = r.view();
        assert!(v.prebuilt);
        let came = v
            .files
            .iter()
            .filter(|f| f.view.marks.contains(&FileMark::Prebuilt))
            .count();
        (came, v.files.len())
    };
    // the factory's: all of its files, the new photo not
    assert_eq!(prebuilt(&phone(&drive()), MadeFrom::Factory).0, PHONE.len());
    // a used phone's files are its user's, and one never started has none: the ROM's tone alone
    assert_eq!(prebuilt(&phone(&drive()), MadeFrom::Elsewhere).0, 1);
    assert_eq!(prebuilt(&phone(&blank()), MadeFrom::Factory), (1, PHONE.len() + 1));
    // a block of it was being moved: not known
    let mut d = drive();
    d.copy_block(0);
    assert!(Reader::new("k").prebuilt_of(&phone(&d), MadeFrom::Factory).is_err());
}

#[test]
fn what_the_phone_copied_out_of_its_rom_came_with_it() {
    let (rose, tune) = (jpeg(1), "Nokia/Sounds/Digital/Nokia tune.mid");
    let rom: [(&str, &[u8]); 2] = [(tune, MIDI), ("Nokia/Images/Pictures/Rose.jpg", &rose)];
    let mut r = Reader::new("k");
    // made before its first start, when it had no drive yet
    r.prebuilt_of(&phone_with(&blank(), &rom), MadeFrom::Factory)
        .expect("the image's files");
    r.flash(whole(false, 0), phone_with(&drive(), &rom));
    let came = |r: &Reader| -> Vec<String> {
        let v = r.view();
        let came = v.files.iter().filter(|f| f.view.marks.contains(&FileMark::Prebuilt));
        came.filter_map(|f| f.view.name.clone()).collect()
    };
    assert_eq!(came(&r), ["Photo.jpg", "Nokia tune.mid"]);
    // an export without what came with the phone leaves it out
    let (names, _) = export(&r, false);
    assert!(
        !names.is_empty() && names.iter().all(|n| !n.ends_with("Photo.jpg")),
        "{names:?}"
    );
    // another picture in its place is a person's
    let mut d = drive();
    d.file_at("Nokia/Images/New.jpg", &jpeg(2));
    d.list();
    r.flash(whole(false, 0), phone_with(&d, &rom));
    assert_eq!(came(&r), ["Photo.jpg", "Nokia tune.mid"]);
}

#[test]
fn a_card_s_folders_have_the_phone_s_names_too() {
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), phone(&drive()));
    r.card(Some(&card()), 0);
    let v = r.view();
    let of_card = ["Memory card/b.gif", "Memory card/Sound clips/Trip/a.gif"];
    assert_eq!(listed(&v.files)[..5], PHONE);
    let mut on_card = listed(&v.files)[5..].to_vec();
    on_card.sort_unstable_by_key(String::len);
    assert_eq!(on_card, of_card);
    // named to the card by the folder it is
    let a = v
        .files
        .iter()
        .find(|f| f.view.name.as_deref() == Some("a.gif"))
        .unwrap();
    assert_eq!(a.held.as_ref().unwrap().folder, ["Sounds", "Trip"]);
    let of_card = v.folders.iter().filter(|f| f.held.card);
    let words: Vec<&str> = of_card.map(|f| f.held.words.as_str()).collect();
    let want = [
        "Memory card",
        "Memory card › Sound clips",
        "Memory card › Sound clips › Trip",
    ];
    assert_eq!(words, want);

    // a phone that isn't a Series 60 one, by the letter it has for the card, shows them as they are on the card
    r.card_drive(Some('D'));
    let v = r.view();
    let of_card = v.folders.iter().filter(|f| f.held.card);
    let words: Vec<&str> = of_card.map(|f| f.held.words.as_str()).collect();
    assert_eq!(
        words,
        ["Memory card", "Memory card › Sounds", "Memory card › Sounds › Trip"]
    );
    assert_eq!(listed(&v.files)[..5], PHONE, "the phone's own as before");
}

/// What a computer may change in the phone's own memory: the folders in `Nokia`, the ones the phone counts on kept, and the
/// files in them that are whole. Not the system's, an installed app, or a tone of the ROM that has the same folder.
#[test]
fn a_person_s_files_and_folders_on_the_phone_s_drive_are_named() {
    let mut d = drive();
    d.file_at("Nokia/Images/Trip/Sea.jpg", &jpeg(2));
    d.file_at("Others/Else.gif", &gif());
    d.list();
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), phone(&d));
    let v = r.view();
    let folders: Vec<(String, bool)> = v.folders.iter().map(|f| (f.held.path.join("/"), f.stays)).collect();
    let named = |all: &[(&str, bool)]| all.iter().map(|&(p, s)| (p.to_owned(), s)).collect::<Vec<_>>();
    let mut sorted = folders;
    sorted.sort();
    assert_eq!(
        sorted,
        named(&[
            ("Nokia", true),
            ("Nokia/Images", true),
            ("Nokia/Images/Trip", false),
            ("Nokia/Sounds", true),
            ("Nokia/Sounds/Digital", false),
        ])
    );
    assert!(v.folders.iter().all(|f| !f.held.card && f.held.id.is_none()));
    let mut held: Vec<String> = v
        .files
        .iter()
        .filter_map(|f| f.held.as_ref())
        .map(|h| format!("{}/{}", h.folder.join("/"), h.name))
        .collect();
    held.sort();
    assert_eq!(
        held,
        [
            "Nokia/Images/Photo.jpg",
            "Nokia/Images/Trip/Sea.jpg",
            "Nokia/Note.gif",
            "Nokia/Sounds/Digital/Clip.amr",
        ]
    );
}

/// What the phone itself puts on a card is not a person's: the system's folder but for installed Java apps, and the small
/// pictures it makes of the others.
#[test]
fn the_phone_s_own_files_on_a_card_are_left_out() {
    let on_card = [
        "Images/_PAlbTN/b.gif",
        "Images/b.gif",
        "system/favourites/x.gif",
        "system/apps/Tool/Tool.gif",
        "System2/c.gif",
    ];
    let snake = Given {
        path: "system/MIDlets/[1013f50e]/Snake.jar".to_owned(),
        data: Some(jar(GAME)),
        time: None,
    };
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), phone(&drive()));
    r.card(Some(&card_of(&on_card)), 0);
    let v = r.view();
    let want = ["Memory card/Images/b.gif", "Memory card/System2/c.gif"];
    assert_eq!(listed(&v.files)[PHONE.len()..], want);
    let of_card = v.folders.iter().filter(|f| f.held.card);
    let words: Vec<&str> = of_card.map(|f| f.held.words.as_str()).collect();
    assert_eq!(words, ["Memory card", "Memory card › Images", "Memory card › System2"]);
    // an app the phone installed there is listed as one, and not deleted from outside the phone
    let now = PhoneTime::new(2004, [6, 1, 12, 0, 0]).unwrap();
    let card = new_card(SECTORS_32_MB, now, &[snake]).unwrap().to_file();
    r.card(Some(&card), 0);
    let v = r.view();
    assert_eq!(listed(&v.files)[PHONE.len()..], ["Memory card/Java apps/Snake.jar"]);
    assert!(v.files[PHONE.len()..].iter().all(|f| f.held.is_none()) && v.apps.len() == 2);
    // the files it is installed from are no apps: they are listed by their names, and deleted as files
    let given = |path: &str| Given {
        path: path.to_owned(),
        data: Some(jar(GAME)),
        time: None,
    };
    let from = ["Snake.jar", "Games/Snake.jar", "system/MIDlets/[1013f50e]/Snake.jar"].map(given);
    let card = new_card(SECTORS_32_MB, now, &from).unwrap().to_file();
    r.card(Some(&card), 0);
    let v = r.view();
    let in_an_app = |f: &PhoneFile| v.apps.iter().any(|a| a.files.contains(&f.view.id));
    let apart: Vec<&PhoneFile> = v.files[PHONE.len()..].iter().filter(|f| !in_an_app(f)).collect();
    assert_eq!((v.apps.len(), apart.len()), (2, 2), "{:?}", listed(&v.files));
    assert!(apart.iter().all(|f| f.group == FileGroup::Apps && f.held.is_some()));
    // the card by itself has all that is on it
    let mut alone = Reader::new("k");
    alone.card_alone(&card_of(&on_card));
    assert_eq!(alone.rows().len(), on_card.len());
}

#[test]
fn a_running_phone_keeps_its_listing_while_it_moves_a_block() {
    let mut d = drive();
    let mut r = Reader::new("k");
    r.flash(whole(true, 0), phone(&d));
    let before = r.view();
    assert_eq!(listed(&before.files), PHONE);
    // the block is there twice, and stays so for longer than a file takes to settle
    d.next_block();
    d.file_at("Nokia/Images/New.jpg", &jpeg(2));
    d.list();
    d.copy_block(0);
    let (head, bytes) = changed(&phone(&d), 1_000_000);
    r.flash(head, bytes);
    r.flash(later(1_000_000 + 2 * QUIET_US), Vec::new());
    let v = r.view();
    assert_eq!((v.state, v.error.as_deref()), (FilesState::Ready, None));
    assert_eq!((listed(&v.files), v.memory), (listed(&before.files), before.memory));
    // the old one erased: the new photo is there, and waits as any file does
    d.erase(0);
    let (head, bytes) = changed(&phone(&d), 20_000_000);
    r.flash(head, bytes);
    let new = |r: &Reader| {
        let v = r.view();
        let f = v.files.iter().find(|f| f.view.name.as_deref() == Some("New.jpg"));
        f.map(|f| f.view.marks.clone())
    };
    assert_eq!(new(&r), Some(vec![FileMark::BeingWritten]));
    r.flash(later(20_000_000 + QUIET_US), Vec::new());
    assert_eq!(new(&r), Some(Vec::new()));
}

#[test]
fn a_memory_that_does_not_read_is_told_and_the_card_still_listed() {
    let mut moving = drive();
    moving.copy_block(0);
    for (d, why) in [(&moving, CUT_OFF), (&damaged(), DAMAGED), (&blank(), NOT_STARTED)] {
        let mut r = Reader::new("k");
        r.flash(whole(false, 0), phone(d));
        let v = r.view();
        assert_eq!((v.state, v.error.as_deref()), (FilesState::Ready, Some(why)));
        assert!(v.files.is_empty() && v.memory.is_none());
        r.card(Some(&card()), 0);
        let v = r.view();
        assert_eq!((v.state, v.error.as_deref()), (FilesState::Ready, Some(why)));
        assert_eq!((v.files.len(), v.folders.len()), (2, 3));
        // an empty card too: files are added to its top
        r.card(Some(&card_of(&[])), 0);
        let v = r.view();
        assert_eq!((v.state, v.error.as_deref()), (FilesState::Ready, Some(why)));
        assert_eq!((v.files.len(), v.folders.len()), (0, 1));
        r.card(None, 0);
        assert_eq!((r.state(), r.rows().len()), (FilesState::Ready, 0));
        // started: whole again
        r.flash(whole(true, 5), phone(&drive()));
        let v = r.view();
        assert_eq!((v.state, v.error.as_deref()), (FilesState::Ready, None));
        assert_eq!(listed(&v.files), PHONE);
    }
}

#[test]
fn a_running_phone_is_waited_for_while_it_writes() {
    let mut r = Reader::new("k");
    // its first start: no drive yet, then one that is being made
    r.flash(whole(true, 0), phone(&blank()));
    assert_eq!((r.state(), r.error()), (FilesState::Ready, Some(NOT_STARTED)));
    let mut half = drive();
    half.copy_block(0);
    let (head, bytes) = changed(&phone(&half), 1_000_000);
    r.flash(head, bytes);
    assert_eq!((r.state(), r.error()), (FilesState::Reading, None));
    r.flash(later(1_000_000 + QUIET_US), Vec::new());
    assert_eq!((r.state(), r.error()), (FilesState::Ready, Some(NOT_READ)));
    let (head, bytes) = changed(&phone(&drive()), 9_000_000);
    r.flash(head, bytes);
    assert_eq!((r.state(), r.error()), (FilesState::Ready, None));
    assert_eq!(listed(&r.view().files), PHONE);
    // a restart waits for the flash, not for a change
    r.dropped(FilesState::AfterRestart);
    assert_eq!((r.state(), r.error()), (FilesState::AfterRestart, None));
}

/// A card's files alone would pass for all the phone has: they wait until its memory is known not to read.
#[test]
fn a_card_waits_while_a_running_phone_s_memory_may_read_yet() {
    let mut half = drive();
    half.copy_block(0);
    let listing = |r: &Reader| {
        let v = r.view();
        (v.state, v.files.len(), v.folders.len(), v.card.is_some(), v.error)
    };
    let waits = (FilesState::Reading, 0, 0, false, None);
    let told = (FilesState::Ready, 2, 3, true, Some(NOT_READ.to_owned()));
    let begin = |card_first: bool| {
        let mut r = Reader::new("k");
        if card_first {
            r.card(Some(&card()), 0);
        }
        let head = Head {
            changed: vec![(FIRST, 1_000_000)],
            ..whole(true, 1_000_000)
        };
        r.flash(head, phone(&half));
        r
    };
    for card_first in [true, false] {
        let mut r = begin(card_first);
        assert_eq!(listing(&r), waits);
        r.card(Some(&card()), 1_500_000);
        assert_eq!(listing(&r), waits);
        r.flash(later(1_000_000 + QUIET_US), Vec::new());
        assert_eq!(listing(&r), told);
        // told once, and still not whole after the next change: the card stays listed
        let (head, bytes) = changed(&phone(&half), 9_000_000);
        r.flash(head, bytes);
        assert_eq!(listing(&r), told);
        assert!(r.rows().iter().all(|r| r.settled), "its files can be saved");
        // whole at last: the phone's files and the card's
        let (head, bytes) = changed(&phone(&drive()), 20_000_000);
        r.flash(head, bytes);
        assert_eq!((r.state(), r.error()), (FilesState::Ready, None));
        assert_eq!(r.rows().len(), PHONE.len() + 2);
    }
    // no card then: one put in later is listed at once
    let mut r = begin(false);
    r.flash(later(1_000_000 + QUIET_US), Vec::new());
    assert_eq!(listing(&r), (FilesState::Ready, 0, 0, false, Some(NOT_READ.to_owned())));
    r.card(Some(&card()), 9_000_000);
    assert_eq!(listing(&r), told);
}

#[test]
fn a_drive_damaged_while_the_phone_runs_is_told_beside_its_last_listing() {
    let mut r = Reader::new("k");
    r.flash(whole(true, 0), phone(&drive()));
    let (head, bytes) = changed(&phone(&damaged()), 1_000_000);
    r.flash(head, bytes);
    assert_eq!(
        (r.state(), r.error()),
        (FilesState::Ready, None),
        "it may be writing yet"
    );
    r.flash(later(1_000_000 + QUIET_US), Vec::new());
    assert_eq!((r.state(), r.error()), (FilesState::Ready, Some(DAMAGED)));
    // what was read before can still be saved, whatever the phone writes after
    let (head, bytes) = changed(&phone(&damaged()), 20_000_000);
    r.flash(head, bytes);
    assert_eq!((r.state(), r.error()), (FilesState::Ready, Some(DAMAGED)));
    r.flash(later(20_000_000 + QUIET_US), Vec::new());
    assert_eq!(listed(&r.view().files), PHONE);
    assert!(r.rows().iter().all(|r| r.settled));
    // a card put in, and another, beside it
    let with = |more: &[&str]| -> Vec<String> { PHONE.iter().chain(more).map(|s| (*s).to_owned()).collect() };
    r.card(Some(&card_of(&["b.gif"])), 21_000_000);
    assert_eq!(listed(&r.view().files), with(&["Memory card/b.gif"]));
    r.card(Some(&card_of(&["c.gif"])), 22_000_000);
    assert_eq!(listed(&r.view().files), with(&["Memory card/c.gif"]));
    assert_eq!((r.state(), r.error()), (FilesState::Ready, Some(DAMAGED)));
    r.card(None, 23_000_000);
    assert_eq!(listed(&r.view().files), PHONE);
    // a drive that reads again ends it
    let (head, bytes) = changed(&phone(&drive()), 40_000_000);
    r.flash(head, bytes);
    assert_eq!((r.state(), r.error()), (FilesState::Ready, None));
}

#[test]
fn a_damaged_drive_whose_files_read_is_listed_and_told() {
    let listing = |r: &Reader| (r.state(), listed(&r.view().files), r.error().map(str::to_owned));
    let files = || PHONE.map(str::to_owned).to_vec();
    let told = || (FilesState::Ready, files(), Some(DAMAGED.to_owned()));
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), phone(&half_damaged()));
    assert_eq!(listing(&r), told());
    assert!(r.view().memory.is_some() && r.rows().iter().all(|r| r.settled));
    let (paths, readme) = export(&r, true);
    assert_eq!(paths.len(), PHONE.len());
    let said = format!("  Files the phone saved last may be missing: {DAMAGED}\r\n");
    assert!(readme.contains(&said), "{readme}");
    // a card comes in beside them
    r.card(Some(&card()), 0);
    assert_eq!((r.rows().len(), r.error()), (PHONE.len() + 2, Some(DAMAGED)));
    // while the phone runs: once it writes no more, and then until it is whole
    let mut r = Reader::new("k");
    r.flash(whole(true, 0), phone(&drive()));
    let (head, bytes) = changed(&phone(&half_damaged()), 1_000_000);
    r.flash(head, bytes);
    assert_eq!(listing(&r), (FilesState::Ready, files(), None));
    r.flash(later(1_000_000 + QUIET_US), Vec::new());
    assert_eq!(listing(&r), told());
    let (head, bytes) = changed(&phone(&half_damaged()), 20_000_000);
    r.flash(head, bytes);
    assert_eq!(listing(&r), told());
    let (head, bytes) = changed(&phone(&drive()), 40_000_000);
    r.flash(head, bytes);
    assert_eq!(listing(&r), (FilesState::Ready, files(), None));
}

#[test]
fn only_the_drive_s_blocks_are_read_again() {
    let image = phone(&drive());
    let mut r = Reader::new("k");
    r.flash(whole(true, 0), image.clone());
    let head = Head {
        blocks: vec![1],
        changed: vec![(1, 9_000_000)],
        ..later(9_000_000)
    };
    // the ROM's own block, wiped: the listing is as it was
    r.flash(head, vec![0; BLOCK]);
    assert_eq!(listed(&r.view().files), PHONE);
    assert!(r.rows().iter().all(|r| r.settled));
}

/// The files an export of a person's kinds writes, and its README.
fn export(r: &Reader, prebuilt: bool) -> (Vec<String>, String) {
    let (files, readme) = exported(r, prebuilt, false);
    (files.into_iter().map(|(path, _)| path).collect(), readme)
}

/// The files an export writes, each with its bytes, with the drives or without, and its README.
fn exported(r: &Reader, prebuilt: bool, drives: bool) -> (Vec<(String, Vec<u8>)>, String) {
    let chosen = Chosen {
        groups: vec![
            FileGroup::Photos,
            FileGroup::Pictures,
            FileGroup::Sounds,
            FileGroup::Apps,
        ],
        prebuilt,
        drives,
        personal: None,
    };
    let about = About {
        name: "My 7610".into(),
        model: "Nokia 7610 (RH-51)".into(),
        firmware: "V 5.0509".into(),
        today: "2026-12-25".into(),
    };
    let mut b = Batch::export(r, "k", &chosen, &about);
    let (mut files, mut readme) = (Vec::new(), String::new());
    loop {
        match b.next(r) {
            Next::File(i, d) => files.push((i.path, d.into_owned())),
            Next::Made(f) => readme = String::from_utf8(f.bytes).expect("text"),
            Next::Waiting => b.give_up(r),
            Next::Done => return (files, readme),
        }
    }
}

#[test]
fn an_export_keeps_the_phone_s_folders() {
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), phone(&drive()));
    r.card(Some(&card()), 0);
    let (mut paths, readme) = export(&r, true);
    paths.sort_unstable();
    let want = [
        "Apps and games/Snake EX/Snake.jar",
        "Memory card/Sound clips/Trip/a.gif",
        "Memory card/b.gif",
        "Phone memory/Images/Photo.jpg",
        "Phone memory/Note.gif",
        "Phone memory/Sound clips/Digital/Clip.amr",
        "Phone memory/Sound clips/Digital/Nokia tune.mid",
    ];
    assert_eq!(paths, want);
    for words in [
        "  Phone memory/ - the files in the phone's own memory, in the phone's folders: 4 files",
        "  Memory card/ - the files on the memory card, in the card's folders: 2 files",
    ] {
        assert!(readme.contains(words), "{words}\n{readme}");
    }
    assert_eq!(export(&r, false).0.len(), want.len() - 1, "without the tone");
    // the card alone: the README says what is not there
    r.flash(whole(false, 0), phone(&blank()));
    let (paths, readme) = export(&r, true);
    assert_eq!(paths.len(), 2);
    let said = format!("  The phone's own files: {NOT_STARTED}.\r\n");
    assert!(readme.contains(&said), "{readme}");
    // a running phone's files as they were last read
    r.flash(whole(true, 0), phone(&drive()));
    let (head, bytes) = changed(&phone(&damaged()), 1_000_000);
    r.flash(head, bytes);
    r.flash(later(1_000_000 + QUIET_US), Vec::new());
    let (paths, readme) = export(&r, true);
    assert_eq!(paths.len(), want.len());
    let said = format!("  Files the phone saved last may be missing: {DAMAGED}\r\n");
    assert!(readme.contains(&said), "{readme}");
}

/// The files of the drive `name`, by path from its top, with their ids, as a page reads its list.
fn on(r: &Reader, name: DriveName) -> BTreeMap<String, String> {
    let v = r.view();
    let d = v.drives.iter().find(|d| d.drive == name).expect("the drive");
    let (json, more) = r.bytes(&d.list, None).expect("its list");
    let list: DriveList = serde_json::from_slice(&json).expect("a list");
    assert_eq!((list.drive, more), (name, None));
    let mut out = BTreeMap::new();
    let mut bytes = 0;
    for folder in list.folders {
        for f in folder.files {
            bytes += u64::from(f.size);
            out.insert([folder.path.as_slice(), &[f.name]].concat().join("/"), f.id);
        }
    }
    assert_eq!((d.files as usize, d.bytes), (out.len(), bytes));
    out
}

fn drives(r: &Reader) -> Vec<DriveName> {
    r.view().drives.iter().map(|d| d.drive).collect()
}

/// What a save of the files `ids` writes, by path.
fn saved(r: &Reader, ids: &[&String]) -> BTreeMap<String, Vec<u8>> {
    let ids: Vec<String> = ids.iter().map(|id| (*id).clone()).collect();
    let mut b = Batch::save(r, "k", &ids, None, &About::default());
    let mut out = BTreeMap::new();
    loop {
        match b.next(r) {
            Next::File(i, d) => assert!(out.insert(i.path, d.into_owned()).is_none(), "a path of its own"),
            Next::Made(f) => panic!("{f:?}"),
            Next::Waiting => panic!("nothing is being written"),
            Next::Done => return out,
        }
    }
}

const ON_CARD: [&str; 3] = ["Images/_PAlbTN/b.gif", "system/apps/Tool/Tool.gif", "b.gif"];

#[test]
fn every_file_of_the_drives_is_listed_by_its_real_name() {
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), phone(&drive()));
    assert_eq!(drives(&r), [DriveName::Phone, DriveName::BuiltIn]);
    r.card(Some(&card_of(&ON_CARD)), 0);
    assert_eq!(drives(&r), [DriveName::Phone, DriveName::Card, DriveName::BuiltIn]);
    let c = on(&r, DriveName::Phone);
    let want = [
        "Nokia/Images/Photo.jpg",
        "Nokia/Images/_PAlbTN/Photo.jpg",
        "Nokia/Note.gif",
        "Nokia/Sounds/Digital/Clip.amr",
        "System/Data/Contacts.cdb",
        "System/MIDlets/[1013f50e]/Snake.jar",
    ];
    assert_eq!(c.keys().collect::<Vec<_>>(), want);
    let mut on_card = ON_CARD;
    on_card.sort_unstable();
    assert_eq!(on(&r, DriveName::Card).keys().collect::<Vec<_>>(), on_card);
    let z = on(&r, DriveName::BuiltIn);
    assert_eq!(z["Nokia/Sounds/Digital/Nokia tune.mid"].get(..1), Some("@"));
    // the listing of a person's files is as it was, and its files are the same ones there
    let v = r.view();
    assert_eq!(listed(&v.files)[..5], PHONE);
    let photo = v.files.iter().find(|f| f.view.name.as_deref() == Some("Photo.jpg"));
    assert_eq!(c["Nokia/Images/Photo.jpg"], format!("@{}", photo.unwrap().view.id));
    // each file's bytes are its own
    let read = |id: &String| r.bytes(id, None).expect("its bytes").0.into_owned();
    assert_eq!(read(&c["Nokia/Images/Photo.jpg"]), jpeg(1));
    assert_eq!(read(&c["Nokia/Images/_PAlbTN/Photo.jpg"]), gif());
    assert_eq!(read(&c["System/Data/Contacts.cdb"]), b"the phone's own");
    assert_eq!(read(&on(&r, DriveName::Card)["system/apps/Tool/Tool.gif"]), gif());
    assert_eq!(read(&z["Nokia/Sounds/Digital/Nokia tune.mid"]), MIDI);
    let first = r.bytes(&c["System/Data/Contacts.cdb"], Some(3));
    assert_eq!(first, Ok((b"the"[..].into(), Some(15))));
    // a phone of another kind has none
    let mut other = Reader::new("k");
    other.card_alone(&card());
    assert!(other.view().drives.is_empty());
}

#[test]
fn a_save_of_a_drive_s_files_keeps_their_folders() {
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), phone(&drive()));
    let (c, z) = (on(&r, DriveName::Phone), on(&r, DriveName::BuiltIn));
    // the whole drive, by the phone's own names; an ending no computer is to run gets a harmless one
    let all = saved(&r, &c.values().collect::<Vec<_>>());
    let want = [
        "Nokia/Images/Photo.jpg",
        "Nokia/Images/_PAlbTN/Photo.jpg",
        "Nokia/Note.gif",
        "Nokia/Sounds/Digital/Clip.amr",
        "System/Data/Contacts.cdb",
        "System/MIDlets/[1013f50e]/Snake.jar.bin",
    ];
    assert_eq!(all.keys().collect::<Vec<_>>(), want);
    assert_eq!(all["System/Data/Contacts.cdb"], b"the phone's own");
    // a folder's, from the first that they do not share
    let images: Vec<&String> = c
        .iter()
        .filter(|(p, _)| p.starts_with("Nokia/Images"))
        .map(|(_, id)| id)
        .collect();
    let paths: Vec<String> = saved(&r, &images).into_keys().collect();
    assert_eq!(paths, ["Photo.jpg", "_PAlbTN/Photo.jpg"]);
    // several drives', each under its letter
    let two = [&c["Nokia/Note.gif"], &z["Nokia/Sounds/Digital/Nokia tune.mid"]];
    let paths: Vec<String> = saved(&r, &two).into_keys().collect();
    assert_eq!(paths, ["C/Nokia/Note.gif", "Z/Nokia/Sounds/Digital/Nokia tune.mid"]);
}

/// The card's drive goes by the letter its phone has for it.
#[test]
fn a_card_s_drive_has_the_phone_s_letter() {
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), phone(&drive()));
    r.card(Some(&card_of(&ON_CARD)), 0);
    let letters = |r: &Reader| r.view().drives.iter().map(|d| d.letter).collect::<String>();
    let paths = |r: &Reader| -> Vec<String> {
        let two = [
            &on(r, DriveName::Phone)["Nokia/Note.gif"],
            &on(r, DriveName::Card)["b.gif"],
        ];
        saved(r, &two).into_keys().collect()
    };
    assert_eq!(letters(&r), "CEZ", "Series 60's");
    assert_eq!(paths(&r), ["C/Nokia/Note.gif", "E/b.gif"]);
    r.card_drive(Some('D'));
    assert_eq!(letters(&r), "CDZ");
    assert_eq!(paths(&r), ["C/Nokia/Note.gif", "D/b.gif"]);
}

/// An export has the drives whole beside a person's files by their kinds: the files a save of all of them has, as many and
/// as large as the listing says.
#[test]
fn an_export_has_the_drives_whole_where_they_are_chosen() {
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), phone(&drive()));
    r.card(Some(&card_of(&ON_CARD)), 0);
    let ids: Vec<String> = [DriveName::Phone, DriveName::Card, DriveName::BuiltIn]
        .into_iter()
        .flat_map(|d| on(&r, d).into_values())
        .collect();
    let all: BTreeMap<String, Vec<u8>> = (saved(&r, &ids.iter().collect::<Vec<_>>()).into_iter())
        .map(|(path, d)| (format!("File system/{path}"), d))
        .collect();
    let system = |files: Vec<(String, Vec<u8>)>| -> BTreeMap<String, Vec<u8>> {
        (files.into_iter())
            .filter(|(p, _)| p.starts_with("File system/"))
            .collect()
    };
    let (files, readme) = exported(&r, true, true);
    let (kinds, _) = exported(&r, true, false);
    assert_eq!(files.len(), kinds.len() + all.len());
    assert!(kinds.iter().all(|f| files.contains(f)), "the kinds are as they were");
    let got = system(files);
    assert_eq!(got, all);
    for drive in ["C", "E", "Z"] {
        assert!(got.keys().any(|p| p.starts_with(&format!("File system/{drive}/"))));
    }
    assert_eq!(got["File system/C/System/Data/Contacts.cdb"], b"the phone's own");
    let v = r.view();
    let (n, bytes) = (v.drives.iter()).fold((0, 0), |(n, b), d| (n + d.files as usize, b + d.bytes));
    let written = got.values().map(|d| d.len() as u64).sum::<u64>();
    assert_eq!((got.len(), written), (n, bytes));
    for words in [
        "  File system/ - every file of the phone's drives, the system's too, by each drive's letter: ",
        "This holds other people's names and numbers.\r\nSystem files may hold saved passwords.\r\n",
        "composed tunes: only in File system, in the phone's own formats.",
    ] {
        assert!(readme.contains(words), "{words}\n{readme}");
    }
    // not chosen: how many there are
    let (_, readme) = exported(&r, true, false);
    assert!(
        readme.contains(&format!("  File system: {n} files, not chosen.\r\n")),
        "{readme}"
    );
    assert!(!readme.contains("passwords"), "{readme}");
}

/// Without what came with the phone: no Z:, and of C: what the listing marks is left out.
#[test]
fn an_export_s_drives_leave_out_what_came_with_the_phone() {
    let mut r = Reader::new("k");
    let mut d = drive();
    let image = phone(&d);
    d.next_block();
    d.file_at("Nokia/Images/New.jpg", &jpeg(5));
    d.list();
    r.flash(whole(false, 0), phone(&d));
    r.prebuilt_of(&image, MadeFrom::Factory).expect("its files");
    let v = r.view();
    let c = on(&r, DriveName::Phone);
    let came: Vec<&PhoneFile> = v
        .files
        .iter()
        .filter(|f| f.view.marks.contains(&FileMark::Prebuilt))
        .collect();
    // of the listing's files that came with the phone, those that are not in the ROM are on C:
    let rom = on(&r, DriveName::BuiltIn);
    let own = |f: &&&PhoneFile| !rom.values().any(|id| *id == format!("@{}", f.view.id));
    let left = came.iter().filter(own).count();
    assert!(left > 0 && left < came.len(), "{left} of {}", came.len());
    let (files, readme) = exported(&r, false, true);
    let paths: Vec<&String> = files
        .iter()
        .map(|(p, _)| p)
        .filter(|p| p.starts_with("File system/"))
        .collect();
    assert_eq!(paths.len(), c.len() - left);
    assert!(paths.iter().all(|p| p.starts_with("File system/C/")), "{paths:?}");
    assert!(paths.iter().any(|p| p.ends_with("/Nokia/Images/New.jpg")), "{paths:?}");
    // each file left out is counted once, whether it is of a kind or on a drive alone
    let said = format!("  Pre-built content: {} files that came", left + rom.len());
    assert!(readme.contains(&said), "{said}\n{readme}");
}

/// A running phone writes on: what it has not let be is left out by its whole name, and the rest is there.
#[test]
fn an_export_names_the_system_s_files_it_left_out() {
    let mut r = Reader::new("k");
    let mut d = drive();
    r.flash(whole(true, 0), phone(&d));
    r.flash(later(QUIET_US), Vec::new());
    d.next_block();
    d.file_at("System/Data/New.dat", b"new");
    d.list();
    let (head, bytes) = changed(&phone(&d), 2 * QUIET_US);
    r.flash(head, bytes);
    let (files, readme) = exported(&r, true, true);
    assert!(files.iter().any(|(p, _)| p.starts_with("File system/Z/")));
    assert!(files.iter().all(|(p, _)| !p.ends_with("/New.dat")));
    let said = "  C:/System/Data/New.dat: the phone is still writing it\r\n";
    assert!(readme.contains(said), "{readme}");
}

#[test]
fn a_drive_s_list_is_another_once_something_on_it_changed() {
    let mut r = Reader::new("k");
    let mut d = drive();
    r.flash(whole(true, 0), phone(&d));
    let ids = |r: &Reader| r.view().drives.into_iter().map(|d| d.list).collect::<Vec<_>>();
    let before = ids(&r);
    r.flash(later(QUIET_US), Vec::new());
    let (head, bytes) = changed(&phone(&d), 2 * QUIET_US);
    r.flash(head, bytes);
    assert_eq!(ids(&r), before, "the same files");
    // a system file more: another list of C:, and Z:'s is as it was
    d.next_block();
    d.file_at("System/Data/New.dat", b"new");
    d.list();
    let (head, bytes) = changed(&phone(&d), 3 * QUIET_US);
    r.flash(head, bytes);
    let now = ids(&r);
    assert!(now[0] != before[0] && now[1] == before[1], "{now:?}");
    assert!(r.bytes(&before[0], None).is_err());
    // it is taken once the phone has let it be
    let new = on(&r, DriveName::Phone)["System/Data/New.dat"].clone();
    assert_eq!(r.held(&new).map(|h| h.settled), Some(false));
    r.flash(later(4 * QUIET_US), Vec::new());
    let held = r.held(&new).unwrap();
    assert_eq!((held.settled, held.data.as_ref()), (true, b"new".as_slice()));
    // a block of it is being moved: what lies at a file's places now may be another's
    d.copy_block(0);
    let (head, bytes) = changed(&phone(&d), 5 * QUIET_US);
    r.flash(head, bytes);
    r.flash(later(7 * QUIET_US), Vec::new());
    assert_eq!(r.held(&new).map(|h| h.settled), Some(false));
}

/// The ROM is there where the phone's own memory does not read, or was never made.
#[test]
fn the_built_in_files_are_listed_without_the_phone_s_memory() {
    for (d, why) in [(damaged(), DAMAGED), (blank(), NOT_STARTED)] {
        let mut r = Reader::new("k");
        r.flash(whole(false, 0), phone(&d));
        let v = r.view();
        assert_eq!((v.state, v.error.as_deref()), (FilesState::Ready, Some(why)));
        assert_eq!(drives(&r), [DriveName::BuiltIn]);
        assert!(!on(&r, DriveName::BuiltIn).is_empty() && v.files.is_empty());
        r.card(Some(&card()), 0);
        assert_eq!(drives(&r), [DriveName::Card, DriveName::BuiltIn]);
    }
}

/// The C: with `files` of a phone that keeps it on a DiskOnChip, as it is handed over: the drive alone, as long as what
/// is in use of it.
fn on_a_chip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let given = |(path, data): &(&str, Vec<u8>)| Given {
        path: (*path).to_owned(),
        data: Some(data.clone()),
        time: None,
    };
    let files: Vec<Given> = files.iter().map(given).collect();
    let now = PhoneTime::new(2004, [6, 1, 12, 0, 0]).unwrap();
    let raw = new_card(SECTORS_32_MB, now, &files).unwrap().raw();
    // a card has a table of its volumes before the first
    let at = raw.chunks(512).position(is_boot_sector).unwrap() * 512;
    let end = raw.iter().rposition(|b| *b != 0).unwrap() + 1;
    let mut drive = raw[at..end].to_vec();
    drive.resize(drive.len().next_multiple_of(BLOCK), 0);
    drive
}

#[test]
fn a_drive_on_a_diskonchip_is_followed_as_it_grows() {
    let mut files = vec![
        ("Mydocs/Trip/a.jpg", jpeg(1)),
        ("System/Data/Contacts.cdb", b"the phone's own".to_vec()),
    ];
    let first = on_a_chip(&files);
    let mut r = Reader::new("k");
    r.flash(whole(true, 1_000_000), first.clone());
    let v = r.view();
    assert_eq!((v.state, v.error.as_deref()), (FilesState::Ready, None));
    // as the phone shows it, by the name it gives the folder
    assert_eq!(listed(&v.files), ["My files/Trip/a.jpg"]);
    assert_eq!(drives(&r), [DriveName::Phone]);
    let c = on(&r, DriveName::Phone);
    assert_eq!(
        c.keys().collect::<Vec<_>>(),
        ["Mydocs/Trip/a.jpg", "System/Data/Contacts.cdb"]
    );
    let read = |r: &Reader, id: &String| r.bytes(id, None).expect("its bytes").0.into_owned();
    assert_eq!(read(&r, &c["System/Data/Contacts.cdb"]), b"the phone's own");

    // a longer one is handed over whole, with the blocks that changed; what lies in no such block is settled as it was
    let clip: Vec<u8> = (0..150_000u32).map(|n| (n ^ n >> 8) as u8).collect();
    files.push(("Mydocs/Clip.bin", clip.clone()));
    let grown = on_a_chip(&files);
    assert!(grown.len() > first.len());
    let mut head = whole(true, 30_000_000);
    let new = (first.len() / BLOCK..grown.len() / BLOCK).map(|b| (b as u32, 30_000_000));
    head.changed = new.collect();
    r.flash(head, grown);
    let marks = |r: &Reader| -> Vec<(String, Vec<FileMark>)> {
        let of = |f: &PhoneFile| (f.view.name.clone().unwrap(), f.view.marks.clone());
        r.view().files.iter().map(of).collect()
    };
    let being = vec![FileMark::BeingWritten];
    assert_eq!(
        marks(&r),
        [("Clip.bin".to_owned(), being), ("a.jpg".to_owned(), vec![])]
    );
    r.flash(later(30_000_000 + QUIET_US), Vec::new());
    assert_eq!(
        marks(&r),
        [("Clip.bin".to_owned(), vec![]), ("a.jpg".to_owned(), vec![])]
    );
    let c = on(&r, DriveName::Phone);
    assert_eq!(
        saved(&r, &[&c["Mydocs/Clip.bin"]]).into_values().collect::<Vec<_>>(),
        [clip]
    );
    // and an export has the drive whole
    let (all, _) = exported(&r, true, true);
    for (path, bytes) in &files {
        assert!(all.iter().any(|(p, b)| p.ends_with(path) && b == bytes), "{path}");
    }
}

#[test]
fn a_drive_that_the_first_start_makes_is_waited_for() {
    let mut r = Reader::new("k");
    r.flash(whole(false, 0), vec![0xFF; BLOCK]);
    let v = r.view();
    assert_eq!(v.error.as_deref(), Some(NOT_STARTED));
    assert!(v.files.is_empty() && v.drives.is_empty());
    // the phone made it
    r.flash(whole(true, 1_000_000), on_a_chip(&[("Mydocs/a.jpg", jpeg(1))]));
    let v = r.view();
    assert_eq!((v.state, v.error.as_deref()), (FilesState::Ready, None));
    assert_eq!(listed(&v.files), ["My files/a.jpg"]);
}

/// What a phone with a DiskOnChip starts from holds its Z:, which comes by itself before its C: and stays while that grows.
#[test]
fn the_built_in_files_of_a_phone_with_a_diskonchip_come_with_what_it_starts_from() {
    let core = [("System/Libs/a.dll", b"a library".as_slice())];
    let language = [("System/Apps/Clock/Clock.rsc", b"words".as_slice())];
    let rofs = [("Documents/Letter", b"Dear".as_slice())];
    let volume = Images::of(&core, &language, &rofs, &[("System/Data/Tune.mid", MIDI)]).volume();
    let mine = ("Mydocs/Trip/a.jpg", jpeg(1));
    // a copy of one that is built in, as a phone makes it at its first start
    let copied = ("Mydocs/Letter", b"Dear".to_vec());

    let mut r = Reader::new("k");
    r.card_drive(Some('D'));
    r.images(volume.clone());
    assert!(r.view().drives.is_empty(), "with the phone's memory, not before");
    // before the phone's first start it has no C:
    r.flash(whole(false, 0), vec![0xFF; BLOCK]);
    assert_eq!(r.view().error.as_deref(), Some(NOT_STARTED));
    assert_eq!(drives(&r), [DriveName::BuiltIn]);

    r.flash(whole(true, 0), on_a_chip(&[mine.clone(), copied.clone()]));
    r.card(Some(&card_of(&ON_CARD)), 0);
    let v = r.view();
    let letters: String = v.drives.iter().map(|d| d.letter).collect();
    assert_eq!((v.error, letters.as_str()), (None, "CDZ"));
    let came: Vec<(Option<&str>, bool)> = (v.files.iter())
        .map(|f| (f.view.name.as_deref(), f.view.marks.contains(&FileMark::Prebuilt)))
        .collect();
    for (name, built_in) in [("a.jpg", false), ("Letter", true)] {
        assert!(came.contains(&(Some(name), built_in)), "{came:?}");
    }
    let z = on(&r, DriveName::BuiltIn);
    let all: Vec<(&str, &[u8])> = vec![rofs[0], language[0], ("System/Data/Tune.mid", MIDI), core[0]];
    assert_eq!(
        z.keys().collect::<Vec<_>>(),
        all.iter().map(|(p, _)| *p).collect::<Vec<_>>()
    );
    for (path, bytes) in &all {
        // the phone never writes them
        let held = r.held(&z[*path]).expect("its bytes");
        assert_eq!((held.settled, &*held.data), (true, *bytes), "{path}");
    }
    let list = |r: &Reader| r.view().drives.last().map(|d| (d.letter, d.list.clone()));
    let before = list(&r);
    let long = ("Mydocs/Clip.bin", vec![7; 150_000]);
    r.flash(whole(true, 30_000_000), on_a_chip(&[mine, copied, long]));
    assert_eq!(list(&r), before);
    let (files, _) = exported(&r, true, true);
    for (path, bytes) in &all {
        let there =
            |(p, b): &(String, Vec<u8>)| *p == format!("File system/Z/{path}.bin") || p.ends_with(path) && b == bytes;
        assert!(files.iter().any(there), "{path}");
    }
    let (files, _) = exported(&r, false, true);
    assert!(!files.iter().any(|(p, _)| p.starts_with("File system/Z/")));

    // back to a snapshot, or started again: handed over anew
    r.dropped(FilesState::AfterRestart);
    r.flash(whole(true, 0), on_a_chip(&[("Mydocs/a.gif", gif())]));
    assert_eq!(drives(&r), [DriveName::Phone]);
}
