// SPDX-License-Identifier: MPL-2.0

//! The C: of a phone that keeps it on a DiskOnChip, a FAT volume by itself: its files read as those of a Series 60
//! phone's drive are.

use ngfxe_fmt_fat::{Dos, Format, New, SECTOR, Volume, make};
use ngfxe_fw_media::{Mark, Media, PrebuiltSet, Refusal, Rom, Store, is_series60, is_symbian};
use ngfxe_media::Kind;

const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\0\x04JF\xFF\xDA\0\x02\x01\xFF\0\xFF\xD9";
/// The bytes of a unit in use.
const UNIT: usize = 0x1_0000;

/// A drive with `files`, as long as the units of it that hold something.
fn drive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let time = Dos {
        year: 2004,
        mdhms: [12, 7, 10, 42, 30],
    };
    let split: Vec<(Vec<String>, &str, &[u8])> = files
        .iter()
        .map(|(path, data)| {
            let mut names: Vec<&str> = path.split('/').collect();
            let name = names.pop().unwrap();
            (names.into_iter().map(str::to_owned).collect(), name, *data)
        })
        .collect();
    let new: Vec<New<'_>> = split
        .iter()
        .map(|(folder, name, data)| New {
            folder,
            name,
            data: Some(data),
            time: Some(time),
        })
        .collect();
    let format = Format {
        sectors: 40_000,
        before: 0,
        serial: 1,
        label: "",
        time,
    };
    let mut bytes = Vec::new();
    make(&format, &new, &mut |at, sector| {
        let at = at as usize * SECTOR;
        if bytes.len() < at + SECTOR {
            bytes.resize((at + SECTOR).next_multiple_of(UNIT), 0);
        }
        bytes[at..][..SECTOR].copy_from_slice(sector);
    })
    .unwrap();
    bytes
}

fn phone() -> Vec<u8> {
    let long: Vec<u8> = (0..90_000u32).map(|n| (n ^ n >> 8) as u8).collect();
    drive(&[
        ("Mydocs/A picture with a long name.jpg", JPEG),
        ("Mydocs/Trip/Clip.bin", &long),
        ("System/Data/Contacts.cdb", b"the phone's own"),
        ("System/MIDlets/[1013f50e]/Game.jad", b"MIDlet-Name: Game\r\n"),
    ])
}

#[test]
fn a_drive_on_a_diskonchip_is_read_as_one_in_the_flash() {
    let image = phone();
    assert!(is_symbian(&image) && !is_series60(&image));
    let m = Media::open(&image).unwrap();
    let rows: Vec<(String, Store, bool)> = m
        .entries()
        .iter()
        .map(|e| (e.path(), e.store, e.marks.has(Mark::Prebuilt)))
        .collect();
    let row = |p: &str| (p.to_owned(), Store::Drive, false);
    assert_eq!(
        rows,
        [
            row("/Mydocs/A picture with a long name.jpg"),
            row("/Mydocs/Trip/Clip.bin"),
            row("/System/MIDlets/[1013f50e]/Game.jad"),
        ]
    );
    assert_eq!(m.entries()[0].kind.kind, Kind::Jpeg);
    assert_eq!(m.entries()[0].time.unwrap().to_string(), "2004-12-07 10:42:30");
    let folders: Vec<String> = m.folders().iter().map(ngfxe_fw_media::Folder::path).collect();
    assert_eq!(folders, ["/Mydocs", "/Mydocs/Trip"]);
    // the whole drive, the system's own too
    let mut paths: Vec<String> = m
        .nodes()
        .iter()
        .filter(|n| !n.is_folder)
        .map(|n| n.name.clone())
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        ["A picture with a long name.jpg", "Clip.bin", "Contacts.cdb", "Game.jad"]
    );
    assert!(m.integrity().at_rest());
    let (used, size) = m.volume_space().unwrap();
    assert!(used > 90_000 && size > 19_000_000, "{used} of {size}");
    assert_eq!(m.spans(), std::slice::from_ref(&(0..image.len())));
}

#[test]
fn a_file_is_its_pieces() {
    let image = phone();
    let m = Media::open(&image).unwrap();
    for n in m.nodes().iter().filter(|n| !n.is_folder) {
        let mut bytes = Vec::new();
        for p in &n.places {
            assert_eq!(p.at, bytes.len() as u64);
            bytes.extend_from_slice(&image[p.range.clone()]);
        }
        assert_eq!(n.bytes(&image).unwrap(), bytes, "{}", n.name);
        assert_eq!(bytes.len(), n.size as usize);
        if n.persons {
            assert_eq!(*m.read(n.id).unwrap(), bytes, "{}", n.name);
            let extents = m.extents(n.id);
            let within = |p: &std::ops::Range<usize>| extents.iter().any(|e| e.start <= p.start && p.end <= e.end);
            assert!(n.places.iter().all(|p| within(&p.range)));
        }
    }
}

#[test]
fn what_came_with_the_phone_is_told_from_what_is_put_there() {
    let factory = drive(&[("Mydocs/view.jpg", JPEG)]);
    let set = PrebuiltSet::of(&Media::open(&factory).unwrap());
    let image = drive(&[("Mydocs/view.jpg", JPEG), ("Mydocs/mine.jpg", JPEG)]);
    let mut m = Media::open(&image).unwrap();
    m.mark(&set);
    let marks: Vec<(&str, bool)> = m
        .entries()
        .iter()
        .map(|e| (e.name.as_str(), e.marks.has(Mark::Prebuilt)))
        .collect();
    assert_eq!(marks, [("mine.jpg", false), ("view.jpg", true)]);
}

#[test]
fn a_drive_that_is_cut_short_or_not_made_yet() {
    let image = phone();
    // the clip's end is on a unit that is not there
    let cut = &image[..image.len() - UNIT];
    let m = Media::open(cut).unwrap();
    let clip = m.entries().iter().find(|e| e.name == "Clip.bin").unwrap();
    assert!(clip.marks.has(Mark::CutShort) && (clip.size as usize) < 90_000);
    // one table written and not the other
    let v = Volume::open(&image).unwrap();
    assert!(v.tables_agree());
    let mut between = image.clone();
    let first = usize::from(u16::from_le_bytes([image[14], image[15]])) * SECTOR;
    between[first + 0x80] ^= 1;
    assert!(!Volume::open(&between).unwrap().tables_agree());
    assert!(!Media::open(&between).unwrap().integrity().at_rest());

    let unmade = vec![0xFF; UNIT];
    assert!(is_symbian(&unmade) && Rom::of(&unmade).nodes().is_empty());
    assert_eq!(Media::open(&unmade).unwrap_err(), Refusal::NoDrive);
    assert!(!is_symbian(&unmade[1..]) && !is_symbian(&[]) && !is_symbian(&vec![0; UNIT]));
}
