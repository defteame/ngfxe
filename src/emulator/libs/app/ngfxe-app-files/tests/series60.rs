// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's files, followed: its C: drive and its ROM's tones by the names its File manager gives, the listing
//! kept while the phone cleans its flash up, and what is said where its memory does not read.

mod support;

use ngfxe_app_files::card::{Given, SECTORS_32_MB, new_card};
use ngfxe_app_files::reader::{BLOCK, Head, MadeFrom, QUIET_US, Reader};
use ngfxe_app_files::{About, Batch, Next, PhoneTime};
use ngfxe_app_proto::protocol::{FileGroup, FileMark, FilesState, PhoneFile, Space};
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
    let tones: [(&str, &[u8]); 1] = [("Nokia/Sounds/Digital/Nokia tune.mid", MIDI)];
    wd2::phone(&wd2::core(7), &tones, &d.bytes)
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
    // the ROM's tone came with the phone, and nothing here is deleted from outside it
    let badges: Vec<bool> = v
        .files
        .iter()
        .map(|f| f.view.marks.contains(&FileMark::Prebuilt))
        .collect();
    assert_eq!(badges, [false, false, false, true, false]);
    assert!(v.files.iter().all(|f| f.held.is_none()));
    assert!(v.folders.is_empty() && v.messages.is_empty());
    assert_eq!(v.apps.len(), 1);
    assert_eq!((v.apps[0].name.as_str(), v.apps[0].held.is_none()), ("Snake EX", true));
    let Some(Space { used, size }) = v.memory else {
        panic!("how full the drive is")
    };
    assert!(used > 500 && used < 10_000 && size > 4 * 65_000, "{used} of {size}");
    let photo = r.rows().iter().find(|r| r.entry.name == "Photo.jpg").unwrap();
    assert_eq!(r.bytes(&photo.id, None), Ok((jpeg(1).as_slice(), None)));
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
    let words: Vec<&str> = v.folders.iter().map(|f| f.held.words.as_str()).collect();
    let want = [
        "Memory card",
        "Memory card › Sound clips",
        "Memory card › Sound clips › Trip",
    ];
    assert_eq!(words, want);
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
    let words: Vec<&str> = v.folders.iter().map(|f| f.held.words.as_str()).collect();
    assert_eq!(words, ["Memory card", "Memory card › Images", "Memory card › System2"]);
    // an app the phone installed there is listed as one, and not deleted from outside the phone
    let now = PhoneTime::new(2004, [6, 1, 12, 0, 0]).unwrap();
    let card = new_card(SECTORS_32_MB, now, &[snake]).unwrap().to_file();
    r.card(Some(&card), 0);
    let v = r.view();
    assert_eq!(listed(&v.files)[PHONE.len()..], ["Memory card/Java apps/Snake.jar"]);
    assert!(v.files.iter().all(|f| f.held.is_none()) && v.apps.len() == 2);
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
        assert_eq!((v.state, v.error.as_deref()), (FilesState::Failed, Some(why)));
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
        assert_eq!((r.state(), r.rows().len()), (FilesState::Failed, 0));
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
    assert_eq!((r.state(), r.error()), (FilesState::Failed, Some(NOT_STARTED)));
    let mut half = drive();
    half.copy_block(0);
    let (head, bytes) = changed(&phone(&half), 1_000_000);
    r.flash(head, bytes);
    assert_eq!((r.state(), r.error()), (FilesState::Reading, None));
    r.flash(later(1_000_000 + QUIET_US), Vec::new());
    assert_eq!((r.state(), r.error()), (FilesState::Failed, Some(NOT_READ)));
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
    assert_eq!(
        listing(&r),
        (FilesState::Failed, 0, 0, false, Some(NOT_READ.to_owned()))
    );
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

fn export(r: &Reader, prebuilt: bool) -> (Vec<String>, String) {
    let groups = [
        FileGroup::Photos,
        FileGroup::Pictures,
        FileGroup::Sounds,
        FileGroup::Apps,
    ];
    let about = About {
        name: "My 7610".into(),
        model: "Nokia 7610 (RH-51)".into(),
        firmware: "V 5.0509".into(),
        today: "2026-12-25".into(),
    };
    let mut b = Batch::export(r, "k", &groups, prebuilt, None, &about);
    let (mut paths, mut readme) = (Vec::new(), String::new());
    loop {
        match b.next(r) {
            Next::File(i, _) => paths.push(i.path),
            Next::Made(f) => readme = String::from_utf8(f.bytes).expect("text"),
            Next::Waiting => panic!("nothing is being written"),
            Next::Done => return (paths, readme),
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
