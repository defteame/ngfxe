// SPDX-License-Identifier: MPL-2.0

//! Every file and folder of a made Series 60 phone's C: and Z:, the system's own among them.

use ngfxe_fw_media::{Attrs, DriveNode, Mark, Media, Refusal, Rom, Store};
use ngfxe_testkit::synth::lffs::{Drive, TOP, WRITING, sign};
use ngfxe_testkit::synth::wd2;

/// The files of the made C:, which has some 70,000 bytes in one of them.
fn files() -> Vec<(&'static str, Vec<u8>)> {
    let long = (0..70_000u32).map(|n| (n ^ n >> 8) as u8).collect();
    vec![
        ("Nokia/Images/Rose.jpg", b"a picture".to_vec()),
        ("Nokia/Images/_PAlbTN/Rose.jpg", b"a small one".to_vec()),
        ("System/Data/Contacts.cdb", long),
        ("System/Mail/00001001_S/1", b"a message".to_vec()),
        ("System/MIDlets/[1013f50e]/Game.jar", b"a game".to_vec()),
        ("cache/entrylist.hps", Vec::new()),
    ]
}

/// The files of the made Z:.
const ROM: [(&str, &[u8]); 5] = [
    ("Nokia/Sounds/Digital/Nokia tune.mid", b"a tone"),
    ("Nokia/Sounds/Digital/none.mid", b""),
    ("Nokia/Images/Rose.jpg", b"the phone's own"),
    ("System/Apps/Clock/Clock.app", b"an app"),
    ("System/Libs/a.dll", b"a library"),
];

fn drive() -> Drive {
    let mut d = Drive::new(8);
    for (path, bytes) in files() {
        d.file_at(path, &bytes);
    }
    d.folder(TOP, "Empty");
    d.list();
    d
}

fn phone(rom: &[(&str, &[u8])], drive: &[u8]) -> Vec<u8> {
    wd2::phone(&wd2::core(7), rom, drive)
}

/// The paths of `nodes`, sorted, a folder's with a `/` after it.
fn paths<'a>(nodes: impl IntoIterator<Item = &'a DriveNode>) -> Vec<String> {
    let path = |n: &DriveNode| n.path() + if n.is_folder { "/" } else { "" };
    let mut out: Vec<String> = nodes.into_iter().map(path).collect();
    out.sort();
    out
}

fn node<'a>(nodes: &'a [DriveNode], path: &str) -> &'a DriveNode {
    nodes.iter().find(|n| n.path() == path).unwrap()
}

/// Where the entry of the file `name` is in the ROM's tree: its size, its address, its attributes, its name.
fn entry(image: &[u8], name: &str) -> usize {
    let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    image.windows(name.len()).position(|w| w == name).unwrap() - 10
}

#[test]
fn every_file_and_folder_of_both_drives_is_there_with_its_bytes() {
    let image = phone(&ROM, &drive().bytes);
    let rom = Rom::of(&image);
    let m = Media::open_with(&image, &rom).unwrap();
    let c = m.nodes();
    assert_eq!(
        paths(&c),
        [
            "/Empty/",
            "/Nokia/",
            "/Nokia/Images/",
            "/Nokia/Images/Rose.jpg",
            "/Nokia/Images/_PAlbTN/",
            "/Nokia/Images/_PAlbTN/Rose.jpg",
            "/System/",
            "/System/Data/",
            "/System/Data/Contacts.cdb",
            "/System/MIDlets/",
            "/System/MIDlets/[1013f50e]/",
            "/System/MIDlets/[1013f50e]/Game.jar",
            "/System/Mail/",
            "/System/Mail/00001001_S/",
            "/System/Mail/00001001_S/1",
            "/cache/",
            "/cache/entrylist.hps",
        ]
    );
    assert_eq!(
        paths(rom.nodes()),
        [
            "/Nokia/",
            "/Nokia/Images/",
            "/Nokia/Images/Rose.jpg",
            "/Nokia/Sounds/",
            "/Nokia/Sounds/Digital/",
            "/Nokia/Sounds/Digital/Nokia tune.mid",
            "/Nokia/Sounds/Digital/none.mid",
            "/System/",
            "/System/Apps/",
            "/System/Apps/Clock/",
            "/System/Apps/Clock/Clock.app",
            "/System/Libs/",
            "/System/Libs/a.dll",
        ]
    );
    assert!(rom.whole());
    let made = files();
    let want = made
        .iter()
        .map(|(p, b)| (&c[..], *p, b.as_slice()))
        .chain(ROM.map(|(p, b)| (rom.nodes(), p, b)));
    for (nodes, path, bytes) in want {
        let n = node(nodes, &format!("/{path}"));
        assert_eq!((n.size as usize, n.marks.iter().count()), (bytes.len(), 0), "{path}");
        assert_eq!(*n.bytes(&image).unwrap(), *bytes, "{path}");
        let mut at = 0;
        for p in &n.places {
            assert_eq!(p.at, at);
            at += p.range.len() as u64;
        }
    }
    let top = node(&c, "/Nokia");
    assert_eq!((top.size, top.bytes(&image)), (0, None));
    let time = |n: &DriveNode| n.time.map(|t| t.to_string());
    assert_eq!(time(top).as_deref(), Some("2004-01-01 09:00:00"));
    let lib = node(rom.nodes(), "/System/Libs/a.dll");
    assert_eq!((lib.store, time(lib)), (Store::Rom, None));
    assert!(matches!(lib.attrs, Attrs::Symbian(_)));
}

#[test]
fn a_person_s_are_those_listed_as_files_and_folders() {
    let image = phone(&ROM, &drive().bytes);
    let rom = Rom::of(&image);
    let m = Media::open_with(&image, &rom).unwrap();
    let c = m.nodes();
    let mut persons: Vec<_> = c
        .iter()
        .chain(rom.nodes())
        .filter(|n| n.persons)
        .map(|n| (n.id, n.path()))
        .collect();
    let files = m.entries().iter().map(|e| (e.id, e.path()));
    let mut listed: Vec<_> = files.chain(m.folders().iter().map(|f| (f.id, f.path()))).collect();
    persons.sort();
    listed.sort();
    assert_eq!(persons, listed);
    assert_eq!(listed.len(), 6, "{listed:?}");
    // the ids of the two drives never meet
    let mut ids: Vec<_> = c.iter().chain(rom.nodes()).map(|n| n.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), c.len() + rom.nodes().len());
    assert!(rom.nodes().iter().all(|n| rom.node(n.id) == Some(n)));
    assert!(c.iter().all(|n| rom.node(n.id).is_none()));
    // the ROM read before or with the drive, the same is listed
    let own = Media::open(&image).unwrap();
    assert_eq!((own.entries(), own.nodes()), (m.entries(), c));
}

#[test]
fn the_rom_drive_is_there_where_the_phone_s_own_is_not() {
    let whole = drive();
    let of = |drive: &[u8]| {
        let image = phone(&ROM, drive);
        (Media::open(&image).map(|m| m.entries().len()), Rom::of(&image))
    };
    let (_, rom) = of(&whole.bytes);
    // before the first start, and while a block is moved
    assert_eq!(of(&vec![0xFF; whole.bytes.len()]), (Err(Refusal::NoDrive), rom.clone()));
    let mut moved = whole.clone();
    moved.copy_block(0);
    let (refused, there) = of(&moved.bytes);
    assert!(matches!(refused, Err(Refusal::Drive(_))) && there == rom);
    // without an extension ROM the drive is the core's own
    let core = Rom::of(&phone(&[], &whole.bytes));
    assert!(core.whole() && !core.nodes().is_empty() && core.nodes().iter().all(|n| !n.persons));
    // and no other phone has one
    assert_eq!(Rom::of(&vec![0xFF; 0x1_0000]), Rom::default());
}

#[test]
fn a_file_whose_bytes_are_not_there_is_listed_and_says_so() {
    let mut image = phone(&ROM, &drive().bytes);
    let whole = Rom::of(&image);
    let at = entry(&image, "Nokia tune.mid");
    image[at..at + 4].copy_from_slice(&0x7000_0000u32.to_le_bytes());
    let rom = Rom::of(&image);
    assert_eq!(paths(rom.nodes()), paths(whole.nodes()));
    let tune = node(rom.nodes(), "/Nokia/Sounds/Digital/Nokia tune.mid");
    assert_eq!((tune.size, tune.bytes(&image)), (0x7000_0000, None));
    assert!(tune.marks.has(Mark::NoData) && !tune.persons);
    assert!(rom.nodes().iter().filter(|n| n.marks.has(Mark::NoData)).count() == 1);
    // cut off before a file's bytes, the image has none of them
    let lib = node(whole.nodes(), "/System/Libs/a.dll");
    assert_eq!(lib.bytes(&image[..lib.places[0].range.start + 1]), None);
}

#[test]
fn files_with_the_same_bytes_have_ids_of_their_own() {
    let mut image = phone(&ROM, &drive().bytes);
    let (app, lib) = (entry(&image, "Clock.app"), entry(&image, "a.dll"));
    image.copy_within(lib..lib + 8, app);
    let rom = Rom::of(&image);
    let of = |p: &str| node(rom.nodes(), p);
    let (app, lib) = (of("/System/Apps/Clock/Clock.app"), of("/System/Libs/a.dll"));
    assert_eq!((app.bytes(&image), &app.places), (lib.bytes(&image), &lib.places));
    assert_ne!(app.id, lib.id);
}

#[test]
fn a_tree_that_ends_early_is_not_whole() {
    let mut image = phone(&ROM, &drive().bytes);
    let at = entry(&image, "Libs");
    image[at + 4..at + 8].copy_from_slice(&0x1000u32.to_le_bytes());
    let rom = Rom::of(&image);
    assert!(!rom.whole());
    let paths = paths(rom.nodes());
    assert!(paths.contains(&"/System/Libs/".to_owned()) && !paths.contains(&"/System/Libs/a.dll".to_owned()));
}

#[test]
fn a_file_being_written_says_so() {
    let mut d = drive();
    let note = d.file_at("System/Data/Note.dat", b"a note");
    let next = d.piece(note, 1, &[1; 512]);
    let at = d.at(next);
    d.bytes[at] = WRITING;
    sign(&mut d.bytes, at);
    let image = phone(&ROM, &d.bytes);
    let nodes = Media::open(&image).unwrap().nodes();
    let written: Vec<String> = paths(nodes.iter().filter(|n| n.marks.has(Mark::BeingWritten)));
    assert_eq!(written, ["/System/Data/Note.dat"]);
}
