// SPDX-License-Identifier: MPL-2.0

//! A volume changed in place, as a card reader changes it, and read back by the reader: files added beside those there,
//! folders made and grown, short names that would clash, files deleted, a folder made empty and one deleted with all in it, a
//! full volume, a FAT12 volume and one whose bytes end early.

use ngfxe_fmt_fat::{Dos, EditError, Format, Limits, New, SECTOR, Volume, Write, attr, make};

const TIME: Dos = Dos {
    year: 2004,
    mdhms: [6, 1, 12, 30, 0],
};
const LATER: Dos = Dos {
    year: 2026,
    mdhms: [12, 10, 9, 15, 20],
};

/// A new volume of `sectors` with `files` on it, its bytes up to its last sector that is not empty.
fn volume(sectors: u32, files: &[New<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    let format = Format {
        sectors,
        before: 0,
        serial: 0x1234_5678,
        label: "Memory card",
        time: TIME,
    };
    make(&format, files, &mut |n, s: &[u8; SECTOR]| {
        let at = n as usize * SECTOR;
        if out.len() < at + SECTOR {
            out.resize(at + SECTOR, 0);
        }
        out[at..at + SECTOR].copy_from_slice(s);
    })
    .unwrap();
    out
}

fn apply(bytes: &mut Vec<u8>, writes: &[Write]) {
    for w in writes {
        if bytes.len() < w.at + w.bytes.len() {
            bytes.resize(w.at + w.bytes.len(), 0);
        }
        bytes[w.at..w.at + w.bytes.len()].copy_from_slice(&w.bytes);
    }
}

fn all() -> Limits {
    Limits {
        entries: 10_000,
        depth: 8,
    }
}

fn names(bytes: &[u8]) -> Vec<String> {
    let v = Volume::open(bytes).unwrap();
    v.files(&all())
        .iter()
        .map(|f| {
            let mut p = f.folder.join("/");
            if !p.is_empty() {
                p.push('/');
            }
            p + &f.name
        })
        .collect()
}

fn read(bytes: &[u8], path: &str) -> Vec<u8> {
    let v = Volume::open(bytes).unwrap();
    let f = v
        .files(&all())
        .into_iter()
        .find(|f| {
            let mut p = f.folder.join("/");
            if !p.is_empty() {
                p.push('/');
            }
            p + &f.name == path
        })
        .unwrap();
    assert!(!f.short, "{path} whole");
    v.read(&f)
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(ToString::to_string).collect()
}

/// Bytes no two runs of which are alike.
fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

#[test]
fn a_file_added_is_read_back_with_its_long_name_time_and_bytes_beside_those_there() {
    let music = s(&["Music files"]);
    let song = noise(5000, 7);
    let mut bytes = volume(
        62_720,
        &[New {
            folder: &music,
            name: "old.mp3",
            data: Some(&song[..100]),
            time: None,
        }],
    );
    let v = Volume::open(&bytes).unwrap();
    let (used, room) = v.space();
    let w = v.add(&music, "A song of mine.mp3", &song, LATER).unwrap();
    apply(&mut bytes, &w);
    assert_eq!(
        names(&bytes),
        s(&["Music files", "Music files/old.mp3", "Music files/A song of mine.mp3"])
    );
    assert_eq!(read(&bytes, "Music files/A song of mine.mp3"), song);
    assert_eq!(read(&bytes, "Music files/old.mp3"), &song[..100]);
    let v = Volume::open(&bytes).unwrap();
    let f = v
        .files(&all())
        .into_iter()
        .find(|f| f.name == "A song of mine.mp3")
        .unwrap();
    assert_eq!((f.time, f.size, f.attrs), (Some(LATER), 5000, attr::ARCHIVE));
    // its clusters taken in both tables, and the two the same
    let cluster = 4 * SECTOR as u64;
    assert_eq!(v.space(), (used + 5000u64.div_ceil(cluster) * cluster, room));
    let t = v.table();
    let len = t.len();
    assert_eq!(bytes[t.clone()], bytes[t.end..t.end + len]);
}

#[test]
fn a_folder_not_there_is_made_on_the_way_and_a_name_is_free_whatever_its_case() {
    let mut bytes = volume(62_720, &[]);
    let v = Volume::open(&bytes).unwrap();
    let w = v
        .add(&s(&["Video clips", "Holiday"]), "CLIP.3GP", b"clip", LATER)
        .unwrap();
    apply(&mut bytes, &w);
    assert_eq!(
        names(&bytes),
        s(&["Video clips", "Video clips/Holiday", "Video clips/Holiday/CLIP.3GP"])
    );
    let v = Volume::open(&bytes).unwrap();
    assert_eq!(
        v.add(&s(&["video CLIPS", "holiday"]), "clip.3gp", b"x", LATER),
        Err(EditError::There("clip.3gp".to_string()))
    );
    assert_eq!(
        v.add(&s(&["Video clips", "Holiday", "CLIP.3GP"]), "a", b"x", LATER),
        Err(EditError::There("CLIP.3GP".to_string()))
    );
    assert_eq!(v.add(&[], "a:b", b"x", LATER), Err(EditError::Name("a:b".to_string())));
    // a folder made has its links to itself and to the one above (none for the top)
    let made = v.files(&all());
    let holiday = made.iter().find(|f| f.name == "Holiday").unwrap();
    let first = &bytes[holiday.runs[0].start..holiday.runs[0].start + 64];
    assert_eq!(&first[..11], b".          ");
    assert_eq!(&first[32..43], b"..         ");
    assert_ne!(u16::from_le_bytes([first[58], first[59]]), 0);
}

#[test]
fn each_long_name_gets_a_short_one_of_its_own_and_a_short_one_names_its_file() {
    let mut bytes = volume(62_720, &[]);
    for name in ["My song.mp3", "My songs.mp3", "mysong.mp3"] {
        let v = Volume::open(&bytes).unwrap();
        let w = v.add(&[], name, name.as_bytes(), LATER).unwrap();
        apply(&mut bytes, &w);
    }
    assert_eq!(names(&bytes), s(&["My song.mp3", "My songs.mp3", "mysong.mp3"]));
    for name in ["My song.mp3", "My songs.mp3", "mysong.mp3"] {
        assert_eq!(read(&bytes, name), name.as_bytes());
    }
    // the short names made up are the first free ones; one names its file, as on a computer
    let v = Volume::open(&bytes).unwrap();
    assert_eq!(
        v.add(&[], "MYSONG~1.MP3", b"x", LATER),
        Err(EditError::There("MYSONG~1.MP3".to_string()))
    );
    let w = v.delete(&[], "mysong~2.mp3").unwrap();
    apply(&mut bytes, &w);
    assert_eq!(names(&bytes), s(&["My song.mp3", "mysong.mp3"]));
    let w = Volume::open(&bytes).unwrap().delete(&[], "MYSONG~3.MP3").unwrap();
    apply(&mut bytes, &w);
    assert_eq!(names(&bytes), s(&["My song.mp3"]));
}

#[test]
fn a_folder_full_of_entries_grows_by_a_cluster_and_the_top_does_not() {
    // 2 KiB clusters: 64 entries, the first two the folder's links
    let mut bytes = volume(
        62_720,
        &[New {
            folder: &[],
            name: "Tones",
            data: None,
            time: None,
        }],
    );
    let tones = s(&["Tones"]);
    for n in 0..70 {
        let v = Volume::open(&bytes).unwrap();
        let name = format!("tone number {n}.mid");
        let w = v.add(&tones, &name, name.as_bytes(), LATER).unwrap();
        apply(&mut bytes, &w);
    }
    let listed = names(&bytes);
    assert_eq!(listed.len(), 71);
    for n in 0..70 {
        let name = format!("tone number {n}.mid");
        assert_eq!(read(&bytes, &format!("Tones/{name}")), name.as_bytes());
    }
    let v = Volume::open(&bytes).unwrap();
    let folder = v.files(&all()).into_iter().find(|f| f.name == "Tones").unwrap();
    assert!(folder.runs.iter().map(|r| r.len()).sum::<usize>() >= 3 * 2048);
    // the top holds 512 entries, the label not among them here
    let mut bytes = volume(62_720, &[]);
    let mut refused = None;
    for n in 0..600 {
        let v = Volume::open(&bytes).unwrap();
        match v.add(&[], &format!("F{n}.TXT"), b"", LATER) {
            Ok(w) => apply(&mut bytes, &w),
            Err(e) => {
                refused = Some((n, e));
                break;
            }
        }
    }
    assert_eq!(refused, Some((512, EditError::TopFull)));
}

#[test]
fn what_files_need_is_what_adding_them_takes_counted_before_their_bytes_are_read() {
    // 2 KiB clusters; a folder with 62 of its 64 entries taken (its two links among them): a long name grows it
    let mut bytes = volume(
        62_720,
        &[New {
            folder: &[],
            name: "TONES",
            data: None,
            time: None,
        }],
    );
    let tones = s(&["TONES"]);
    for n in 0..60 {
        let v = Volume::open(&bytes).unwrap();
        let w = v.add(&tones, &format!("T{n}.MID"), b"x", LATER).unwrap();
        apply(&mut bytes, &w);
    }
    let clips = s(&["Video clips", "Holiday"]);
    let files: [(&[String], &str, u64); 3] = [
        (&tones, "tone number one.mid", 3000),
        (&tones, "B.MID", 0),
        (&clips, "clip.3gp", 5000),
    ];
    let v = Volume::open(&bytes).unwrap();
    let (used, room) = v.space();
    let need = v.need(&files, LATER).unwrap();
    for (folder, name, len) in files {
        let v = Volume::open(&bytes).unwrap();
        let w = v.add(folder, name, &noise(len as usize, 7), LATER).unwrap();
        apply(&mut bytes, &w);
    }
    assert_eq!(need, Volume::open(&bytes).unwrap().space().0 - used);
    // more than their bytes in whole clusters: the folder grown and the two made take a cluster each
    assert_eq!(need, (2 + 3 + 1 + 2) * 2048);
    // their bytes the room left to a byte, but one cluster more in whole clusters: refused, with what they take in all
    let free = room - used;
    let v = Volume::open(&bytes).unwrap();
    let free_now = v.space().1 - v.space().0;
    assert_eq!(free_now, free - need);
    let more: [(&[String], &str, u64); 2] = [(&[], "A.BIN", 2049), (&[], "B.BIN", free_now - 2049)];
    assert_eq!(
        v.need(&more, LATER),
        Err(EditError::Full {
            need: free_now + 2048,
            free: free_now
        })
    );
    // a cluster each way, they fit; a name no entry holds is said as the add says it
    let fit: [(&[String], &str, u64); 2] = [(&[], "A.BIN", 2048), (&[], "B.BIN", free_now - 2048)];
    assert_eq!(v.need(&fit, LATER), Ok(free_now));
    assert_eq!(
        v.need(&[(&[], "a:b", 1)], LATER),
        Err(EditError::Name("a:b".to_string()))
    );
}

#[test]
fn a_file_deleted_leaves_its_neighbours_and_frees_its_clusters_in_both_tables() {
    let a = noise(9000, 1);
    let b = noise(3000, 2);
    let music = s(&["Music files"]);
    let mut bytes = volume(
        62_720,
        &[
            New {
                folder: &music,
                name: "first song.mp3",
                data: Some(&a),
                time: None,
            },
            New {
                folder: &music,
                name: "B.MP3",
                data: Some(&b),
                time: None,
            },
        ],
    );
    let v = Volume::open(&bytes).unwrap();
    let (used, _) = v.space();
    let w = v.delete(&music, "FIRST SONG.MP3").unwrap();
    apply(&mut bytes, &w);
    assert_eq!(names(&bytes), s(&["Music files", "Music files/B.MP3"]));
    assert_eq!(read(&bytes, "Music files/B.MP3"), b);
    let v = Volume::open(&bytes).unwrap();
    assert_eq!(v.space().0, used - 9000u64.div_ceil(2048) * 2048);
    let t = v.table();
    let len = t.len();
    assert_eq!(bytes[t.clone()], bytes[t.end..t.end + len]);
    // its long name's entries are marked too: the name comes back as a deleted file's
    let folder = v.files(&all()).into_iter().find(|f| f.name == "Music files").unwrap();
    let entries = &bytes[folder.runs[0].clone()];
    let gone = v.deleted(&music, entries, folder.runs[0].start);
    assert_eq!(
        gone.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["first song.mp3"]
    );
    // its clusters are taken again by the next file
    let c = noise(9000, 3);
    let w = v.add(&music, "c.mp3", &c, LATER).unwrap();
    apply(&mut bytes, &w);
    assert_eq!(read(&bytes, "Music files/c.mp3"), c);
    assert_eq!(Volume::open(&bytes).unwrap().space().0, used);
    // what is not there, or is a folder, is said so
    let v = Volume::open(&bytes).unwrap();
    assert_eq!(
        v.delete(&music, "none.mp3"),
        Err(EditError::NoFile("none.mp3".to_string()))
    );
    assert_eq!(
        v.delete(&[], "Music files"),
        Err(EditError::Folder("Music files".to_string()))
    );
    assert_eq!(
        v.delete(&s(&["Nowhere"]), "c.mp3"),
        Err(EditError::NoFolder("Nowhere".to_string()))
    );
}

#[test]
fn a_folder_is_made_with_nothing_in_it_and_deleted_with_all_there_is_in_it() {
    let mut bytes = volume(62_720, &[]);
    let v = Volume::open(&bytes).unwrap();
    let (none, _) = v.space();
    for (folder, name) in [(&[][..], "Holiday"), (&["Holiday"][..], "Day one, by the sea")] {
        let v = Volume::open(&bytes).unwrap();
        let w = v.add_folder(&s(folder), name, LATER).unwrap();
        apply(&mut bytes, &w);
    }
    assert_eq!(names(&bytes), s(&["Holiday", "Holiday/Day one, by the sea"]));
    let v = Volume::open(&bytes).unwrap();
    assert_eq!(v.space().0, none + 2 * 2048, "a cluster each");
    // a name taken, by a folder or a file, whatever its case, and one no entry holds
    let there = |n: &str| Err(EditError::There(n.to_string()));
    assert_eq!(v.add_folder(&[], "HOLIDAY", LATER), there("HOLIDAY"));
    assert_eq!(v.add_folder(&[], "a/b", LATER), Err(EditError::Name("a/b".to_string())));

    // files in both, enough in the inner one for a second cluster of entries, and one beside them
    let beach = noise(5000, 9);
    let deep = s(&["Holiday", "Day one, by the sea"]);
    let mut put = |folder: &[String], name: &str, data: &[u8]| {
        let w = Volume::open(&bytes).unwrap().add(folder, name, data, LATER).unwrap();
        apply(&mut bytes, &w);
    };
    put(&deep[..1], "Beach.jpg", &beach);
    (0..40).for_each(|n| put(&deep, &format!("A picture of day one {n}.jpg"), &beach[..n * 100]));
    put(&[], "Holidays.txt", b"stays");
    let v = Volume::open(&bytes).unwrap();
    assert_eq!(v.add_folder(&[], "Holidays.txt", LATER), there("Holidays.txt"));

    let w = v.delete_folder(&deep[..1]).unwrap();
    apply(&mut bytes, &w);
    assert_eq!(names(&bytes), s(&["Holidays.txt"]));
    assert_eq!(read(&bytes, "Holidays.txt"), b"stays");
    let v = Volume::open(&bytes).unwrap();
    assert_eq!(v.space().0, none + 2048, "every cluster of it is free");
    let t = v.table();
    let len = t.len();
    assert_eq!(bytes[t.clone()], bytes[t.end..t.end + len]);

    // what is no folder there, and the top
    let no = |n: &str| Err(EditError::NoFolder(n.to_string()));
    assert_eq!(v.delete_folder(&s(&["Holiday"])), no("Holiday"));
    assert_eq!(v.delete_folder(&s(&["Holidays.txt"])), no("Holidays.txt"));
    assert_eq!(v.delete_folder(&[]), no(""));
}

#[test]
fn a_damaged_folder_that_leads_back_to_one_over_it_takes_only_itself_with_it() {
    let mut bytes = volume(62_720, &[]);
    for (folder, name) in [
        (&[][..], "Outer"),
        (&["Outer"][..], "Inner"),
        (&["Outer", "Inner"][..], "Back"),
    ] {
        let w = Volume::open(&bytes).unwrap();
        let w = w.add_folder(&s(folder), name, LATER).unwrap();
        apply(&mut bytes, &w);
    }
    let w = Volume::open(&bytes).unwrap();
    let w = w.add(&s(&["Outer"]), "keep.txt", b"kept", LATER).unwrap();
    apply(&mut bytes, &w);
    let v = Volume::open(&bytes).unwrap();
    let at = |name: &str| v.files(&all()).into_iter().find(|f| f.name == name).unwrap().at;
    let (outer, back) = (at("Outer"), at("Back"));
    let cluster = [bytes[outer + 26], bytes[outer + 27]];
    bytes[back + 26..back + 28].copy_from_slice(&cluster);
    let v = Volume::open(&bytes).unwrap();
    let w = v.delete_folder(&s(&["Outer", "Inner"])).unwrap();
    apply(&mut bytes, &w);
    assert_eq!(names(&bytes), s(&["Outer", "Outer/keep.txt"]));
    assert_eq!(read(&bytes, "Outer/keep.txt"), b"kept");
}

#[test]
fn a_file_larger_than_the_free_clusters_is_refused_and_a_scattered_room_still_takes_one() {
    // the smallest FAT16 volume: 8401 sectors, 1 KiB clusters
    let mut bytes = volume(8401, &[]);
    let v = Volume::open(&bytes).unwrap();
    let (used, room) = v.space();
    let free = room - used;
    let big = vec![1u8; usize::try_from(free).unwrap() + 1];
    assert!(matches!(
        v.add(&[], "BIG.BIN", &big, LATER),
        Err(EditError::Full { .. })
    ));
    // every other cluster taken, then those freed: a file then lies in clusters apart
    for n in 0..8 {
        let v = Volume::open(&bytes).unwrap();
        let w = v.add(&[], &format!("P{n}.BIN"), &[n; 1024], LATER).unwrap();
        apply(&mut bytes, &w);
    }
    for n in (0..8).step_by(2) {
        let v = Volume::open(&bytes).unwrap();
        let w = v.delete(&[], &format!("P{n}.BIN")).unwrap();
        apply(&mut bytes, &w);
    }
    let v = Volume::open(&bytes).unwrap();
    let (used, room) = v.space();
    let fill = noise(usize::try_from(room - used).unwrap(), 9);
    let w = v.add(&[], "FILL.BIN", &fill, LATER).unwrap();
    apply(&mut bytes, &w);
    assert_eq!(read(&bytes, "FILL.BIN"), fill);
    for n in (1..8).step_by(2) {
        assert_eq!(read(&bytes, &format!("P{n}.BIN")), [n; 1024]);
    }
}

#[test]
fn a_fat12_volume_is_changed_as_one_of_its_entries_shares_its_bytes_with_the_next() {
    // a FAT12 volume as a phone's memory keeps one: 4 KiB at most, laid by hand
    let mut bytes = vec![0u8; 2048 * SECTOR];
    let boot = &mut bytes[..SECTOR];
    boot[11..13].copy_from_slice(&512u16.to_le_bytes());
    boot[13] = 1;
    boot[14..16].copy_from_slice(&1u16.to_le_bytes());
    boot[16] = 2;
    boot[17..19].copy_from_slice(&64u16.to_le_bytes());
    boot[19..21].copy_from_slice(&2048u16.to_le_bytes());
    boot[21] = 0xF8;
    boot[22..24].copy_from_slice(&6u16.to_le_bytes());
    boot[510] = 0x55;
    boot[511] = 0xAA;
    for t in 0..2 {
        let at = (1 + t * 6) * SECTOR;
        bytes[at..at + 3].copy_from_slice(&[0xF8, 0xFF, 0xFF]);
    }
    let files: Vec<Vec<u8>> = (0..5).map(|n| noise(700 + n * 300, n as u32 + 11)).collect();
    for (n, f) in files.iter().enumerate() {
        let v = Volume::open(&bytes).unwrap();
        let w = v.add(&s(&["Images"]), &format!("Picture {n}.jpg"), f, LATER).unwrap();
        apply(&mut bytes, &w);
    }
    let v = Volume::open(&bytes).unwrap();
    let w = v.delete(&s(&["Images"]), "Picture 2.jpg").unwrap();
    apply(&mut bytes, &w);
    for (n, f) in files.iter().enumerate().filter(|(n, _)| *n != 2) {
        assert_eq!(read(&bytes, &format!("Images/Picture {n}.jpg")), *f, "{n}");
    }
    let v = Volume::open(&bytes).unwrap();
    let w = v.add(&s(&["Images"]), "again.jpg", &files[4], LATER).unwrap();
    apply(&mut bytes, &w);
    assert_eq!(read(&bytes, "Images/again.jpg"), files[4]);
    assert_eq!(read(&bytes, "Images/Picture 3.jpg"), files[3]);
}

#[test]
fn a_volume_whose_bytes_end_early_takes_a_file_past_them() {
    // the card's image ends with its last piece written: the clusters after are empty
    let bytes = volume(62_720, &[]);
    let v = Volume::open(&bytes).unwrap();
    let data = noise(70_000, 5);
    let w = v.add(&s(&["Music files"]), "long.mp3", &data, LATER).unwrap();
    assert!(w.iter().any(|w| w.at + w.bytes.len() > bytes.len()));
    let mut bytes = bytes;
    apply(&mut bytes, &w);
    assert_eq!(read(&bytes, "Music files/long.mp3"), data);
}
