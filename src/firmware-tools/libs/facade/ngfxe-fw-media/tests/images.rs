// SPDX-License-Identifier: MPL-2.0

//! The Z: of a phone that starts from images in a DiskOnChip, put together of its ROMs and its ROFS images.

use ngfxe_fw_media::{DriveNode, Mark, Media, Refusal, Rom, Store};
use ngfxe_testkit::synth::images::{CORE, EXTENSION, Images, ROFS, ROFX, entry};
use ngfxe_testkit::synth::wd2;

type File = (&'static str, &'static [u8]);

const IN_CORE: [File; 2] = [
    ("System/Libs/euser.dll", b"a library in the core"),
    ("System/Programs/ekern.exe", b"the kernel"),
];
const IN_LANGUAGE: [File; 2] = [
    ("System/Apps/Clock/Clock.rsc", b"words"),
    ("Nokia/Sounds/Digital/Tune.mid", b"a tone"),
];
const IN_ROFS: [File; 2] = [
    ("System/Apps/Paint/Paint.app", b"a program"),
    ("system/Data/Printers.pdl", b"printers"),
];
const IN_ROFX: [File; 1] = [("System/Apps/Paint/Paint.rsc", b"more words")];

fn images() -> Images {
    Images::of(&IN_CORE, &IN_LANGUAGE, &IN_ROFS, &IN_ROFX)
}

/// The files of `rom` by their paths, each with its bytes, sorted.
fn files(rom: &Rom) -> Vec<(String, Option<Vec<u8>>)> {
    let bytes = |n: &DriveNode| rom.bytes(n, &[]).map(|b| b.into_owned());
    let files = rom.nodes().iter().filter(|n| !n.is_folder);
    let mut out: Vec<_> = files.map(|n| (n.path()[1..].to_owned(), bytes(n))).collect();
    out.sort();
    out
}

fn want(sets: &[&[File]]) -> Vec<(String, Option<Vec<u8>>)> {
    let mut out: Vec<_> = (sets.concat().into_iter())
        .map(|(p, b)| (p.to_owned(), Some(b.to_vec())))
        .collect();
    out.sort();
    out
}

#[test]
fn the_drive_has_the_files_of_every_image() {
    let rom = Rom::of_images(images().volume());
    assert!(rom.whole());
    assert_eq!(files(&rom), want(&[&IN_CORE, &IN_LANGUAGE, &IN_ROFS, &IN_ROFX]));
    // a folder of several is there once, by its first name
    let mut folders: Vec<String> = (rom.nodes().iter())
        .filter(|n| n.is_folder)
        .map(DriveNode::path)
        .collect();
    folders.sort();
    assert_eq!(
        folders,
        [
            "/Nokia",
            "/Nokia/Sounds",
            "/Nokia/Sounds/Digital",
            "/System",
            "/System/Apps",
            "/System/Apps/Clock",
            "/System/Apps/Paint",
            "/System/Libs",
            "/System/Programs",
            "/system/Data",
        ]
    );
    for n in rom.nodes() {
        assert_eq!((n.store, n.time, n.persons), (Store::Rom, None, false), "{}", n.name);
        assert_eq!(rom.node(n.id), Some(n));
        assert_eq!(n.marks.iter().count(), 0);
        let bytes = rom.bytes(n, &[]).map(|b| b.len());
        assert_eq!(bytes, (!n.is_folder).then_some(n.size as usize), "{}", n.name);
    }
    // the directory's copy
    let mut copy = images().volume();
    copy[0x40] ^= 1;
    assert_eq!(files(&Rom::of_images(copy)), files(&rom));
}

#[test]
fn a_drive_without_a_language_is_the_core_s_own() {
    let mut i = images();
    i.0.retain(|(id, _)| ![EXTENSION, ROFX].contains(id));
    let rom = Rom::of_images(i.volume());
    assert!(rom.whole());
    assert_eq!(files(&rom), want(&[&IN_CORE, &IN_ROFS]));
    // the 7710's: a language in the ROM alone
    let mut i = images();
    i.0.retain(|(id, _)| *id != ROFX);
    let rom = Rom::of_images(i.volume());
    assert_eq!(files(&rom), want(&[&IN_CORE, &IN_LANGUAGE, &IN_ROFS]));
    // and what is there without the ROMs, or without the ROFS
    let mut i = images();
    i.0.retain(|(id, _)| [ROFS, ROFX].contains(id));
    assert_eq!(files(&Rom::of_images(i.volume())), want(&[&IN_ROFS, &IN_ROFX]));
    let mut i = images();
    i.0.retain(|(id, _)| [CORE, EXTENSION].contains(id));
    assert_eq!(files(&Rom::of_images(i.volume())), want(&[&IN_CORE, &IN_LANGUAGE]));
}

/// A program that is packed by itself: as many bytes as its folder says, on into the next image.
#[test]
fn a_file_s_bytes_go_on_from_the_core_s_rofs_into_the_language_s() {
    let mut i = images();
    let first = i.get(ROFS).clone();
    let at = entry(&first, "Printers.pdl", 30);
    let address = u32::from_le_bytes(first[at + 24..][..4].try_into().unwrap()) as usize;
    let past = (first.len() - address + 100) as u32;
    let more = i.get(ROFX);
    let at = entry(more, "Printers.pdl", 30);
    more[at + 20..][..4].copy_from_slice(&past.to_le_bytes());
    let expect = [&first[address..], &more[..100]].concat();
    let rom = Rom::of_images(i.volume());
    let n = rom.nodes().iter().find(|n| n.name == "Printers.pdl").unwrap();
    assert_eq!((n.size, n.places.len()), (past, 2));
    assert!(*rom.bytes(n, &[]).unwrap() == expect);
    // past the last image there is nothing
    let more = i.get(ROFX);
    let far = (first.len() - address + more.len() + 1) as u32;
    more[at + 20..][..4].copy_from_slice(&far.to_le_bytes());
    let rom = Rom::of_images(i.volume());
    let n = rom.nodes().iter().find(|n| n.name == "Printers.pdl").unwrap();
    assert!(n.marks.has(Mark::NoData) && rom.bytes(n, &[]).is_none());
}

#[test]
fn images_that_do_not_read_leave_their_files_out() {
    let of = |change: fn(&mut Images)| {
        let mut i = images();
        change(&mut i);
        Rom::of_images(i.volume())
    };
    // the core does not unpack: its files are listed, and have no bytes
    let rom = of(|i| i.get(CORE)[0x40..].fill(0xFF));
    let read: Vec<(String, bool)> = files(&rom).into_iter().map(|(p, b)| (p, b.is_some())).collect();
    let own = |p: &str| IN_CORE.iter().any(|(c, _)| *c == p);
    assert_eq!(read.len(), 7);
    assert!(read.iter().all(|(p, there)| own(p) != *there), "{read:?}");
    // an extension of another sum is none
    let rom = of(|i| i.get(EXTENSION)[8] ^= 1);
    assert_eq!(files(&rom), want(&[&IN_CORE, &IN_ROFS, &IN_ROFX]));
    // a folder outside the ROFx: the tree ended early
    let rom = of(|i| {
        let more = i.get(ROFX);
        let at = entry(more, "Paint", 30);
        more[at + 24..][..4].copy_from_slice(&8u32.to_le_bytes());
    });
    assert!(!rom.whole() && !rom.nodes().is_empty());
    for none in [Vec::new(), vec![0xFF; 0x1_0000], images().volume()[..0x8000].to_vec()] {
        assert_eq!(Rom::of_images(none), Rom::default());
    }
}

/// The phone's own drive read with it: a file there with the bytes of one in the ROM came with the phone, in either part.
#[test]
fn the_phone_s_flash_is_read_with_it_as_with_its_own_rom() {
    let rom = Rom::of_images(images().volume());
    let unmade = vec![0xFF; 0x1_0000];
    assert_eq!(Media::open_with(&unmade, &rom).unwrap_err(), Refusal::NoDrive);
    // the ROM of a phone's one flash image is in that image
    let image = wd2::phone(&wd2::core(7), &[("a/b.txt", b"text")], &[]);
    let rom = Rom::of(&image);
    let n = rom.nodes().iter().find(|n| n.name == "b.txt").unwrap();
    assert_eq!(rom.bytes(n, &image).as_deref(), Some(&b"text"[..]));
    assert_eq!(rom.bytes(n, &[]), None);
}
