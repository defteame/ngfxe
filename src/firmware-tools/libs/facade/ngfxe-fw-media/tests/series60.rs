// SPDX-License-Identifier: MPL-2.0

//! A made Series 60 phone's files: those of its C: drive and its ROM's tones, the system's own left out, and nothing of a
//! drive that does not read whole.

use ngfxe_fmt_lffs::Fault;
use ngfxe_fw_media::{Mark, Media, PrebuiltSet, Refusal, Store, is_series60};
use ngfxe_media::Kind;
use ngfxe_testkit::synth::lffs::{self, Drive, LIST, WRITING};
use ngfxe_testkit::synth::{wd2, zip};

const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\0\x04JF\xFF\xDA\0\x02\x01\xFF\0\xFF\xD9";
const AMR: &[u8] = b"#!AMR\n\x7C\x7C";
/// A person's own recording.
const CLIP: &[u8] = b"#!AMR\n\x7C\x7D";
const MIDI: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x04\0\xFF\x2F\0";

/// What stands before the drive in the image.
const ROM: usize = 2 * wd2::DIE0 as usize;

/// A JAR of one stored member.
fn jar() -> Vec<u8> {
    let manifest = zip::Entry {
        name: "META-INF/MANIFEST.MF".to_owned(),
        data: b"Manifest-Version: 1.0\r\nMIDlet-Name: Game\r\n".to_vec(),
        method: zip::Method::Stored,
    };
    zip::build(&[manifest], &[])
}

fn drive() -> Drive {
    let mut d = Drive::new(8);
    d.file_at("Nokia/Images/Backgrounds/Rose.jpg", JPEG);
    d.file_at("Nokia/Images/_PAlbTN/Rose.jpg", JPEG);
    d.file_at("Nokia/Sounds/Digital/Clip.amr", CLIP);
    d.file_at("Nokia/Others/Copy.jar", &jar());
    for f in ["Contacts.cdb", "Applications.dat"] {
        d.file_at(&format!("System/Data/{f}"), b"the phone's own");
    }
    d.file_at("System/Mail/00001001_S/1", b"a message");
    d.file_at("System/MIDlets/[1013f50e]/Game.jar", &jar());
    d.file_at("System/MIDlets/[1013f50e]/uids", &[0; 8]);
    d.file_at("System/MIDlets/RMSProtectionFile", &[0; 64]);
    d.file_at("System/Apps/Game.jar", &jar());
    d.file_at("cache/entrylist.hps", b"");
    d.list();
    d
}

fn phone(d: &Drive) -> Vec<u8> {
    let tones: [(&str, &[u8]); 4] = [
        ("Nokia/Sounds/Digital/Nokia tune.mid", MIDI),
        ("Nokia/Sounds/Simple/Knock.amr", AMR),
        ("Nokia/Images/Rose.jpg", JPEG),
        ("System/Data/x.mid", MIDI),
    ];
    wd2::phone(&wd2::core(7), &tones, &d.bytes)
}

#[test]
fn a_person_s_files_and_the_phone_s_tones_are_listed() {
    let image = phone(&drive());
    assert!(is_series60(&image));
    let m = Media::open(&image).unwrap();
    let rows: Vec<(String, Store, Kind, bool)> = m
        .entries()
        .iter()
        .map(|e| (e.path(), e.store, e.kind.kind, e.marks.has(Mark::Prebuilt)))
        .collect();
    let row = |p: &str, s, k, b| (p.to_owned(), s, k, b);
    assert_eq!(
        rows,
        [
            // the phone copied it out of its ROM
            row("/Nokia/Images/Backgrounds/Rose.jpg", Store::Drive, Kind::Jpeg, true),
            row("/Nokia/Others/Copy.jar", Store::Drive, Kind::Jar, false),
            row("/Nokia/Sounds/Digital/Clip.amr", Store::Drive, Kind::Amr, false),
            row("/Nokia/Sounds/Digital/Nokia tune.mid", Store::Rom, Kind::Midi, true),
            row("/Nokia/Sounds/Simple/Knock.amr", Store::Rom, Kind::Amr, true),
            row("/System/MIDlets/[1013f50e]/Game.jar", Store::Drive, Kind::Jar, false),
        ]
    );
    let folders: Vec<String> = m.folders().iter().map(ngfxe_fw_media::Folder::path).collect();
    let want = [
        "",
        "/Images",
        "/Others",
        "/Sounds",
        "/Images/Backgrounds",
        "/Sounds/Digital",
    ];
    assert_eq!(folders, want.map(|f| format!("/Nokia{f}")));
    let e = m.entries();
    assert_eq!(e[0].time.unwrap().to_string(), "2004-01-01 09:00:00");
    assert_eq!((e[0].recorded_size, e[3].time), (Some(JPEG.len() as u32), None));
    // an installed app's JAR is saved as one, another as an archive
    assert_eq!((e[1].saved_as(), e[5].saved_as()), (Kind::Zip, Kind::Jar));
    assert_eq!(
        e[5].log_label(),
        format!("object {}, System, {}", e[5].id, Kind::Jar.words())
    );
    assert!(m.integrity().at_rest());
    let (used, size) = m.volume_space().unwrap();
    assert!(used > 1000 && used < 10_000 && size > 4 * 65_000, "{used} of {size}");
}

#[test]
fn a_file_is_its_pieces_and_only_the_drive_is_followed() {
    let long: Vec<u8> = (0..70_000u32).map(|n| (n ^ n >> 8) as u8).collect();
    let mut d = drive();
    d.file_at("Nokia/Videos/Clip.3gp", &long);
    let image = phone(&d);
    let m = Media::open(&image).unwrap();
    assert_eq!(m.spans(), std::slice::from_ref(&(ROM..image.len())));
    for e in m.entries() {
        let mut bytes = Vec::new();
        for p in m.pieces(e.id) {
            assert_eq!(p.at, bytes.len() as u64);
            bytes.extend_from_slice(&image[p.range]);
        }
        assert_eq!(bytes, *m.read(e.id).unwrap(), "{}", e.path());
        assert_eq!(bytes.len() as u64, e.size);
        let on_drive = e.store == Store::Drive;
        let extents = m.extents(e.id);
        assert!(!extents.is_empty() && extents.iter().all(|r| on_drive == (r.start >= ROM)));
    }
    let clip = m.entries().iter().find(|e| e.name == "Clip.3gp").unwrap();
    assert_eq!(*m.read(clip.id).unwrap(), long);
}

#[test]
fn the_same_files_came_with_the_phone_after_a_block_moved() {
    let mut d = drive();
    let factory = phone(&d);
    let set = PrebuiltSet::of(&Media::open(&factory).unwrap());
    let photo = d.file_at("Nokia/Images/Photo.jpg", &[JPEG, b"a photo"].concat());
    d.next_block();
    d.list();
    d.clean(0);
    let image = phone(&d);
    let mut m = Media::open(&image).unwrap();
    m.mark(&set);
    let own: Vec<String> = m
        .entries()
        .iter()
        .filter(|e| !e.marks.has(Mark::Prebuilt))
        .map(ngfxe_fw_media::Entry::path)
        .collect();
    assert_eq!(own, ["/Nokia/Images/Photo.jpg"]);
    // the tones, and the picture copied out of the ROM, are the phone's whatever the set says
    m.mark(&PrebuiltSet::default());
    let kept = m.entries().iter().filter(|e| e.marks.has(Mark::Prebuilt)).count();
    assert_eq!((kept, m.entries().len()), (3, 7));
    // a file written on is cut short, and says so
    let next = d.piece(photo, 1, &[1; 512]);
    let at = d.at(next);
    d.bytes[at] = WRITING;
    lffs::sign(&mut d.bytes, at);
    let image = phone(&d);
    let m = Media::open(&image).unwrap();
    assert_eq!((m.integrity().cut_short, m.integrity().unfinished), (1, 1));
    let cut = m.entries().iter().find(|e| e.marks.has(Mark::CutShort)).unwrap();
    assert_eq!((cut.name.as_str(), cut.size), ("Photo.jpg", JPEG.len() as u64 + 7));
}

#[test]
fn a_file_with_the_bytes_of_one_in_the_rom_came_with_the_phone() {
    // cut short by its format's end, as the factory wrote it
    let cut = &JPEG[..JPEG.len() - 2];
    let mut other = JPEG.to_vec();
    other[6] ^= 1;
    let mut d = Drive::new(8);
    d.file_at("Nokia/Images/Rose.jpg", JPEG);
    d.file_at("Nokia/Images/Renamed.jpg", JPEG);
    d.file_at("Nokia/Images/Cut.jpg", cut);
    // of the same size, longer, and empty as one in the ROM is
    d.file_at("Nokia/Images/Changed.jpg", &other);
    d.file_at("Nokia/Images/Longer.jpg", &[JPEG, b"+"].concat());
    d.file_at("Nokia/Images/Empty.jpg", b"");
    d.list();
    let of = |rom: &[(&str, &[u8])]| {
        let image = wd2::phone(&wd2::core(7), rom, &d.bytes);
        let mut m = Media::open(&image).unwrap();
        let came = |m: &Media<'_>| -> Vec<String> {
            let came = m.entries().iter().filter(|e| e.marks.has(Mark::Prebuilt));
            came.map(|e| {
                assert!(!e.marks.has(Mark::CutShort));
                e.name.clone()
            })
            .collect()
        };
        let first = came(&m);
        // a set of the phone's own files takes none of them away
        m.mark(&PrebuiltSet::default());
        assert_eq!(came(&m), first);
        first
    };
    let rom: [(&str, &[u8]); 3] = [
        ("System/Apps/Photos/first.jpg", JPEG),
        ("System/Apps/Photos/second.jpg", cut),
        ("System/Apps/Photos/none.jpg", b""),
    ];
    assert_eq!(of(&rom), ["Cut.jpg", "Renamed.jpg", "Rose.jpg"]);
    assert_eq!(of(&rom[1..]), ["Cut.jpg"]);
    assert!(of(&rom[2..]).is_empty());
}

#[test]
fn a_drive_that_lost_what_no_file_needs_gives_its_files_and_says_so() {
    let mut d = drive();
    let image = phone(&d);
    let before = Media::open(&image).unwrap();
    assert!(!before.damaged());
    d.wipe(d.data(LIST)[0]);
    let image = phone(&d);
    let m = Media::open(&image).unwrap();
    assert!(m.damaged());
    assert_eq!(m.entries(), before.entries());
}

#[test]
fn a_drive_that_is_not_whole_gives_nothing() {
    let mut d = drive();
    d.copy_block(0);
    let refused = Media::open(&phone(&d)).unwrap_err();
    assert_eq!(refused, Refusal::Drive(Fault::Twice(0)));
    assert!(
        refused
            .to_string()
            .ends_with("block 0 of the drive is there twice: it was being moved")
    );
    // a phone that was never started
    d.bytes.fill(0xFF);
    assert_eq!(Media::open(&phone(&d)).unwrap_err(), Refusal::NoDrive);
    // the ROM without an extension has no tones, and its core's tree is no person's
    let core = wd2::phone(&wd2::core(7), &[], &drive().bytes);
    assert!(
        Media::open(&core)
            .unwrap()
            .entries()
            .iter()
            .all(|e| e.store == Store::Drive)
    );
    assert!(!is_series60(&core[..0x8000]) && !is_series60(&vec![0xFF; 0x1_0000]));
}
