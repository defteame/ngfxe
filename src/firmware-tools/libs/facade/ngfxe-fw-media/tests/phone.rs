// SPDX-License-Identifier: MPL-2.0

//! A made phone's files listed, read and marked: the live ones alone, each with its facts; what was cut or moved said so;
//! a hostile store bounded.

use ngfxe_fw_media::{EntryId, MAX_DEPTH, MAX_ENTRIES, Mark, Media, PrebuiltSet, Refusal, Store};
use ngfxe_media::{By, Kind};
use ngfxe_testkit::synth::cnt::{self, SlotSpec};
use ngfxe_testkit::synth::fat::{FatFile, FatSpec, volume};
use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, SECTORS_BASE, phone};
use ngfxe_testkit::synth::pmm::{RecSpec, object};
use ngfxe_testkit::synth::ppm::{ChunkSpec, FmanEntry, SubSpec, WindowSpec, fman_chunk, window};
use ngfxe_testkit::synth::{little, nand};

const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\0\x04JF\xFF\xDA\0\x02\x01\xFF\0\xFF\xD9";
const GIF: &[u8] = b"GIF89a\x01\0\x01\0\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B";
const AMR: &[u8] = b"#!AMR\n\x7C\x7C";

/// A phone with a factory picture and tone, a camera photo, a message, a Java app's data and a file in pieces.
fn spec() -> PhoneSpec {
    let camera = FileSpec {
        size: 0,
        ..FileSpec::new("Gallery/Images/Image001.jpg", 0x2_0001, JPEG)
    };
    let tone = FileSpec {
        attrs: [1, 0, 0, 0],
        ..FileSpec::new("Gallery/Tones/Alert", 0x4_0002, AMR)
    };
    let message = FileSpec {
        record: 19,
        ..FileSpec::new(
            "Messages/INBOX/19+15550100TYPE=PLMN",
            0x1_0001,
            b"\x8C\x84\x98a\0\x8D\x90",
        )
    };
    let saved = FileSpec {
        record: 18,
        ..FileSpec::new("java/games/Chess/rms", 1, b"midp-rms\0\x01")
    };
    let mut long = b"PK\x05\x06".to_vec();
    long.resize(5000, 0);
    let pieces = FileSpec {
        piece: Some(1500),
        ..FileSpec::new("java/games/Chess/big.bin", 0x10_0001, &long)
    };
    PhoneSpec {
        files: vec![
            FileSpec::new("Gallery/Graphics/Sun.gif", 0x2_0005, GIF),
            tone,
            camera,
            message,
            saved,
            pieces,
        ],
        ..PhoneSpec::default()
    }
}

fn paths(m: &Media<'_>) -> Vec<String> {
    m.entries().iter().map(ngfxe_fw_media::Entry::path).collect()
}

#[test]
fn the_live_files_with_their_facts() {
    let spec = spec();
    let p = phone(&spec);
    let m = Media::open(&p.die).unwrap();
    assert_eq!(
        paths(&m),
        [
            "/Gallery/Graphics/Sun.gif",
            "/Gallery/Images/Image001.jpg",
            "/Gallery/Tones/Alert",
            "/Messages/INBOX/19+15550100TYPE=PLMN",
            "/java/games/Chess/big.bin",
            "/java/games/Chess/rms",
        ]
    );
    assert_eq!(m.folders().len(), 10, "the store itself and nine folders");
    assert_eq!(m.folders()[0].path(), "/");
    for (f, id) in spec.files.iter().zip(&p.ids) {
        let id = EntryId(0x1_0000 | u32::from(*id));
        assert_eq!(m.read(id).unwrap(), f.data.as_deref().unwrap(), "{}", f.path);
        assert_eq!(m.entry(id).unwrap().path(), format!("/{}", f.path));
    }
    assert!(m.integrity().at_rest());

    let e = |path: &str| m.entries().iter().find(|e| e.path() == path).unwrap();
    let photo = e("/Gallery/Images/Image001.jpg");
    assert_eq!((photo.size, photo.recorded_size), (JPEG.len() as u64, None));
    assert_eq!((photo.kind.kind, photo.kind.by), (Kind::Jpeg, By::Magic));
    assert_eq!(photo.time.unwrap().to_string(), "2004-05-06 07:08:09");
    assert_eq!(photo.store, Store::FileManager);
    assert_eq!(photo.marks.iter().count(), 0);
    assert_eq!(photo.crc16, ngfxe_digest::crc::fman16(JPEG));
    let tone = e("/Gallery/Tones/Alert");
    assert_eq!(
        (tone.kind.kind, tone.store_type),
        (Kind::Amr, Some(0x4_0002)),
        "what it is, beside what its store calls it"
    );
    assert_eq!(tone.marks.iter().collect::<Vec<_>>(), [Mark::ForwardLocked]);
    assert_eq!(m.read(tone.id).unwrap(), AMR, "a mark refuses nothing");
    assert_eq!(e("/Messages/INBOX/19+15550100TYPE=PLMN").kind.kind, Kind::Mms);
    assert_eq!(e("/java/games/Chess/rms").kind.kind, Kind::JavaData);
}

/// A log line names a file by its id and what it is, never by the name the person or a stranger gave it.
#[test]
fn a_log_line_never_holds_a_name() {
    let p = phone(&spec());
    let m = Media::open(&p.die).unwrap();
    let labels: Vec<String> = m.entries().iter().map(ngfxe_fw_media::Entry::log_label).collect();
    assert!(labels[3].ends_with(", Messages, multimedia message"), "{}", labels[3]);
    assert!(
        labels
            .iter()
            .all(|l| !l.contains("15550100") && !l.contains("Image001"))
    );
}

/// Where a file lies holds its bytes and its object; a file elsewhere does not touch it; the stores' span holds both.
#[test]
fn a_file_s_place_in_the_image() {
    let p = phone(&spec());
    let m = Media::open(&p.die).unwrap();
    let places = |path: &str| m.extents(m.entries().iter().find(|e| e.path() == path).unwrap().id);
    let (photo, pieces) = (
        places("/Gallery/Images/Image001.jpg"),
        places("/java/games/Chess/big.bin"),
    );
    assert_eq!(
        (photo.len(), pieces.len()),
        (2, 2),
        "an object, and its data or its neighbouring pieces"
    );
    assert!(
        photo
            .iter()
            .any(|r| p.die[r.clone()].windows(JPEG.len()).any(|w| w == JPEG))
    );
    for r in photo.iter().chain(&pieces) {
        assert!(m.spans().iter().any(|s| s.start <= r.start && r.end <= s.end));
    }
    assert!(
        photo
            .iter()
            .all(|a| pieces.iter().all(|b| a.end <= b.start || b.end <= a.start))
    );
    assert_eq!(m.extents(EntryId(7)), []);
}

/// A file's pieces in the image, put together, are its bytes: one record's, several records', a volume's sectors.
#[test]
fn a_file_s_pieces_make_its_bytes() {
    let p = phone(&PhoneSpec {
        sectors: cnt::store(&gallery()),
        ..spec()
    });
    let m = Media::open(&p.die).unwrap();
    let mut several = 0;
    for e in m.entries() {
        let pieces = m.pieces(e.id);
        several += usize::from(pieces.len() > 1);
        let mut bytes = Vec::new();
        for piece in &pieces {
            assert_eq!(piece.at, bytes.len() as u64, "{}", e.path());
            bytes.extend_from_slice(&p.die[piece.range.clone()]);
        }
        assert_eq!(bytes, m.read(e.id).unwrap().as_ref(), "{}", e.path());
    }
    assert_eq!(several, 2, "one in records, one in sectors");
    assert!(m.pieces(EntryId(0x1_FFFF)).is_empty());
}

/// A JAR the phone's Java folders hold is saved as one; from anywhere else it is an archive.
#[test]
fn a_jar_from_outside_the_java_folders_is_saved_as_an_archive() {
    let p = phone(&spec());
    let m = Media::open(&p.die).unwrap();
    let mut e = m.entries()[0].clone();
    e.kind.kind = Kind::Jar;
    assert_eq!(e.saved_as(), Kind::Zip, "{}", e.path());
    for java in ["java", "predefjava"] {
        e.folder = vec![java.to_owned(), "games".to_owned()];
        assert_eq!(e.saved_as(), Kind::Jar);
    }
}

/// What a delete and a rewrite leave: the deleted file with its bytes, through a folder that is gone too; a file's earlier
/// beginnings; and no copy of an object alone. None of it among the live files.
#[test]
fn what_is_left_of_files_that_are_no_more() {
    const DELETED: u16 = 0xCF30;
    const OLDER: u16 = 0xCC30;
    let was = |status, id, sub, payload: &[u8]| RecSpec {
        status,
        ..RecSpec::live(id, sub, payload)
    };
    let first = phone(&spec());
    let camera = first.ids[2];
    let parent = |id: u16| 0x1_0000 | u32::from(id);
    // object 200, a folder under the store's top, deleted with the picture in it
    let object = |name, typ, parent, size, sub| {
        let mut o = object(name, typ, parent, size, sub, &[]);
        o[0xE0..0xE4].fill(0);
        o
    };
    let gone = object("Trip", 2, parent(1), 0, 0);
    let picture = object("Gone.gif", 0x2_0005, parent(200), GIF.len() as u32, 90);
    // two files that used one data record in turn, neither's size the other's
    let second = object("Other.gif", 0x2_0005, parent(1), 9999, 90);
    let p = phone(&PhoneSpec {
        records: vec![
            was(DELETED, 157, 200, &gone),
            was(DELETED, 157, 201, &picture),
            was(DELETED, 157, 202, &second),
            was(DELETED, 158, 90, GIF),
            was(DELETED, 158, 90, b"something else"),
            // the camera's photo as it grew, and its object each time
            was(OLDER, 158, first.subs[2], &JPEG[..8]),
            was(OLDER, 157, camera, &picture),
            was(0xFFCC, 158, 91, &[0xFF; 40]),
        ],
        ..spec()
    });
    let m = Media::open(&p.die).unwrap();
    assert_eq!(paths(&m).len(), 6, "the live files alone");
    let h = m.history();
    let told: Vec<_> = h
        .entries()
        .iter()
        .map(|e| {
            (
                e.path(),
                e.marks.iter().map(Mark::name).collect::<Vec<_>>(),
                h.read(e.id),
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            (
                String::from("/Other.gif"),
                vec!["cut-short", "deleted"],
                Some(&b"something else"[..])
            ),
            (
                String::from("/Gallery/Images/Image001.jpg"),
                vec!["older-copy"],
                Some(&JPEG[..8])
            ),
            (String::from("/Trip/Gone.gif"), vec!["deleted"], Some(GIF)),
        ]
    );
    for e in h.entries() {
        let bytes: Vec<u8> = h
            .pieces(e.id)
            .iter()
            .flat_map(|p1| p.die[p1.range.clone()].to_vec())
            .collect();
        assert_eq!(Some(bytes.as_slice()), h.read(e.id));
        assert!(m.read(e.id).is_err(), "no id of the live files'");
    }
    assert!(Media::open(&first.die).unwrap().history().entries().is_empty());
}

/// A file too long for a record, deleted: whole while its pieces are there, cut where the first is gone.
#[test]
fn a_deleted_file_in_pieces() {
    let long: Vec<u8> = (0..3000u16).map(|n| (n >> 4) as u8).collect();
    let file = FileSpec {
        piece: Some(1000),
        ..FileSpec::new("Long.bin", 1, &long)
    };
    let p = phone(&PhoneSpec {
        files: vec![file],
        ..PhoneSpec::default()
    });
    // its records, each a header of 16 bytes: the status the word at its start
    let mut die = p.die.clone();
    let at = |die: &[u8], id: u16, sub: u16, fraglink: u8| {
        let head = [&id.to_be_bytes()[..], &sub.to_be_bytes(), &[fraglink]].concat();
        let from = 0xA0_0000;
        from + die[from..].windows(head.len()).position(|w| w == head).unwrap() - 2
    };
    let records: Vec<usize> = [
        (157, p.ids[0], 0xFF),
        (158, p.subs[0], 0),
        (158, p.subs[0], 1),
        (158, p.subs[0], 2),
        (158, p.subs[0], 3),
    ]
    .map(|(id, sub, f)| at(&die, id, sub, f))
    .to_vec();
    for r in &records {
        die[*r..r + 2].copy_from_slice(&0xCF30u16.to_be_bytes());
    }
    let m = Media::open(&die).unwrap();
    assert!(m.entries().is_empty());
    let h = m.history();
    let [e] = h.entries() else { panic!("{:?}", h.entries()) };
    assert_eq!((h.read(e.id), h.pieces(e.id).len()), (Some(long.as_slice()), 3));
    assert!(e.marks.has(Mark::Deleted) && !e.marks.has(Mark::CutShort));
    // the second piece another file's since
    let sub = records[3] + 4;
    die[sub..sub + 2].copy_from_slice(&[0, 77]);
    let m = Media::open(&die).unwrap();
    let h = m.history();
    let e = &h.entries()[0];
    assert_eq!(h.read(e.id), Some(&long[..1000]));
    assert!(e.marks.has(Mark::CutShort));
}

#[test]
fn a_file_the_phone_was_writing() {
    let mut s = spec();
    s.files[2].data = Some(JPEG[..12].to_vec());
    s.files[0].size += 1;
    s.files.push(FileSpec {
        data: None,
        ..FileSpec::new("Gallery/Images/Image002.jpg", 0x2_0001, JPEG)
    });
    // a record laid but not marked written
    s.records.push(RecSpec {
        status: 0xFFCC,
        ..RecSpec::live(158, 90, b"half")
    });
    let p = phone(&s);
    let m = Media::open(&p.die).unwrap();
    let marked = |mark| -> Vec<String> {
        m.entries()
            .iter()
            .filter(|e| e.marks.has(mark))
            .map(ngfxe_fw_media::Entry::path)
            .collect()
    };
    assert_eq!(
        marked(Mark::CutShort),
        ["/Gallery/Graphics/Sun.gif", "/Gallery/Images/Image001.jpg"]
    );
    assert_eq!(marked(Mark::NoData), ["/Gallery/Images/Image002.jpg"]);
    assert_eq!(
        m.integrity().to_string(),
        "The phone was writing when this was kept: 2 files may be cut short"
    );
    let gone = m.entries().iter().find(|e| e.marks.has(Mark::NoData)).unwrap();
    assert_eq!(
        (gone.size, gone.kind.kind, gone.kind.by),
        (0, Kind::Jpeg, By::StoreType)
    );
    assert_eq!(m.read(gone.id), Err(Refusal::NoData(gone.id)));
    assert_eq!(m.read(EntryId(9)), Err(Refusal::NoEntry(EntryId(9))));
}

/// What an image's listing is: each file's path, size and checksum, and the folders.
fn listed(m: &Media<'_>) -> (Vec<(String, u64, u16)>, Vec<String>) {
    let files = m.entries().iter().map(|e| (e.path(), e.size, e.crc16));
    (files.collect(), m.folders().iter().map(|f| f.path()).collect())
}

/// The phone writes a record again by marking the old copy, writing the new one, marking it live and retiring the old one;
/// a clean-up moves one by the same steps and leaves the old copy live. Whichever record it is, a file's or a folder's
/// object, its data, a piece of them or their index, the listing is the same at each step.
#[test]
fn a_record_written_again_is_never_gone() {
    use ngfxe_fmt_pm::{Space, scan};
    const BASE: u32 = 0x0100_0000;
    let first = phone(&spec());
    let m = Media::open(&first.die).unwrap();
    let (want, geometry) = (listed(&m), m.layout().geometry.clone());
    let records = |die: &[u8]| scan(&Space::flat(BASE, die), &geometry, 0).records;
    let at = |addr: u32| (addr - BASE) as usize;
    let mut tried = 0;
    for old in records(&first.die) {
        let payload = old.payload(&Space::flat(BASE, &first.die)).unwrap().to_vec();
        let mut s = spec();
        s.records.push(RecSpec {
            fraglink: old.fraglink,
            ..RecSpec::live(old.id, old.sub, &payload)
        });
        let die = phone(&s).die;
        let new = records(&die).last().copied().unwrap();
        assert!(new.addr > old.addr && new.len == old.len);
        // the old copy's word, the new one's (none: not begun), whether its bytes are there, and what the image is then
        for (was, is, written, rest) in [
            (0xFC30u16, 0xFFFFu16, false, false),
            (0xFC30, 0xFFFC, false, false),
            (0xFC30, 0xFFF0, false, false),
            (0xFC30, 0xFF30, true, false),
            (0xCC30, 0xFF30, true, true),
            (0xF330, 0xFFF0, false, false),
            (0xF330, 0xFF30, true, false),
        ] {
            let mut die = die.clone();
            die[at(old.addr)..][..2].copy_from_slice(&was.to_be_bytes());
            die[at(new.addr)..][..2].copy_from_slice(&is.to_be_bytes());
            let data = at(new.payload_addr())..at(new.payload_addr()) + payload.len();
            if is == 0xFFFF {
                die[at(new.addr)..data.end].fill(0xFF);
            } else if !written {
                die[data].fill(0xFF);
            }
            let m = Media::open(&die).unwrap();
            let what = format!("{}/{}.{:X}: {was:04X} and {is:04X}", old.id, old.sub, old.fraglink);
            assert_eq!(listed(&m), want, "{what}");
            assert_eq!(m.integrity().at_rest(), rest, "{what}: {}", m.integrity());
            assert!(written || m.history().entries().is_empty(), "{what}: still in use");
            tried += 1;
        }
    }
    assert_eq!(
        tried,
        7 * (16 + 5 + 5),
        "every object, the data of five files, and the pieces of one with their index"
    );
}

/// An image taken while the phone moved a record holds it twice; a file in pieces is no such thing, and neither is a dead
/// copy.
#[test]
fn a_record_there_are_two_of() {
    let mut s = spec();
    s.records.push(RecSpec::live(158, 1, GIF));
    s.records.push(RecSpec {
        status: 0xCC30,
        ..RecSpec::live(158, 3, b"older")
    });
    s.records.push(RecSpec {
        status: 0xCF30,
        ..RecSpec::live(157, 99, &object("gone.jpg", 0x2_0001, 0x1_0001, 5, 98, &[]))
    });
    let p = phone(&s);
    let m = Media::open(&p.die).unwrap();
    let twice: Vec<String> = m
        .entries()
        .iter()
        .filter(|e| e.marks.has(Mark::TwoCopies))
        .map(ngfxe_fw_media::Entry::path)
        .collect();
    assert_eq!(twice, ["/Gallery/Graphics/Sun.gif"]);
    assert_eq!(m.entries().len(), 6, "a deleted file is no live file");
    assert_eq!(
        m.integrity().to_string(),
        "Kept during a clean-up: 1 record has two copies"
    );
}

#[test]
fn the_files_a_phone_came_with() {
    let factory = phone(&spec());
    let set = PrebuiltSet::of(&Media::open(&factory.die).unwrap());
    assert_eq!(set.len(), 6);
    let mut s = spec();
    // the person changed one file and took a photo
    s.files[0].data = Some(AMR.to_vec());
    s.files[0].size = AMR.len() as u32;
    s.files
        .push(FileSpec::new("Gallery/Images/Image002.jpg", 0x2_0001, JPEG));
    let used = phone(&s);
    let mut m = Media::open(&used.die).unwrap();
    m.mark(&PrebuiltSet::from_tsv(&set.to_tsv()).unwrap());
    let own: Vec<String> = m
        .entries()
        .iter()
        .filter(|e| !e.marks.has(Mark::Prebuilt))
        .map(ngfxe_fw_media::Entry::path)
        .collect();
    assert_eq!(own, ["/Gallery/Graphics/Sun.gif", "/Gallery/Images/Image002.jpg"]);
    m.mark(&PrebuiltSet::default());
    assert!(m.entries().iter().all(|e| !e.marks.has(Mark::Prebuilt)));

    // from the content pack the factory put on it
    let pack = window(&WindowSpec::ucp(&[
        FmanEntry::folder("/Gallery/", "Graphics"),
        FmanEntry::file("/Gallery/Graphics/", "Sun.gif", 0x2_0005, GIF),
    ]));
    let set = PrebuiltSet::of_pack(&pack).unwrap();
    assert_eq!(set.len(), 1);
    let mut m = Media::open(&factory.die).unwrap();
    m.mark(&set);
    assert_eq!(m.entries().iter().filter(|e| e.marks.has(Mark::Prebuilt)).count(), 1);
    assert_eq!(PrebuiltSet::of_pack(GIF), None);
}

#[test]
fn the_window_s_chunks() {
    let midi = SubSpec {
        id: 1,
        name: *b"BANK",
        flags: [0; 4],
        body: b"IREZ....".to_vec(),
    };
    let mut s = spec();
    s.window = window(&WindowSpec::ppm(vec![ChunkSpec::new(b"MIDI", b"ABC0101", vec![midi])]));
    let p = phone(&s);
    let m = Media::open(&p.die).unwrap();
    assert_eq!(m.window().unwrap(), s.window);
    let chunk = m.window_chunk(*b"MIDI").unwrap();
    assert!(chunk.windows(8).any(|w| w == b"IREZ...."));
    assert_eq!(m.window_chunk(*b"TEXT"), None);
    let bare = phone(&spec());
    assert_eq!(Media::open(&bare.die).unwrap().window(), None);
}

/// Folders that are their own parents, a chain deeper than a phone's, two files over one record and more files than a
/// phone holds: each ends in bounds.
#[test]
fn a_hostile_store_is_bounded() {
    let folder =
        |id: u16, parent: u16| RecSpec::live(157, id, &object("d", 2, 0x1_0000 | u32::from(parent), 0, 0, &[]));
    let mut s = spec();
    s.records.extend([folder(200, 201), folder(201, 200)]);
    s.records.extend((300..400).map(|i| folder(i, i + 1)));
    let file = |id: u16, parent: u16, sub: u16| {
        RecSpec::live(
            157,
            id,
            &object("f", 0x2_0001, 0x1_0000 | u32::from(parent), 0, sub, &[]),
        )
    };
    s.records
        .extend([file(210, 200, 1), file(211, 300, 80), file(212, 9999, 81)]);
    let p = phone(&s);
    let m = Media::open(&p.die).unwrap();
    let e = |id: u32| m.entry(EntryId(0x1_0000 | id)).unwrap();
    assert_eq!(e(210).path(), "/d/d/f");
    assert!(e(210).marks.has(Mark::NoData), "its record is another file's");
    assert_eq!(e(211).folder.len(), MAX_DEPTH);
    assert_eq!(e(212).path(), "/f", "under no folder there is");

    let many = PhoneSpec {
        records: (2..=MAX_ENTRIES as u16 + 1).map(|id| folder(id, 1)).collect(),
        ..PhoneSpec::default()
    };
    let p = phone(&many);
    let refused = Media::open(&p.die).err();
    assert_eq!(refused, Some(Refusal::TooMany(MAX_ENTRIES + 1)));

    assert!(matches!(Media::open(&[]), Err(Refusal::NoStores(_))));
    assert!(matches!(Media::open(&p.die[..0x100]), Err(Refusal::NoStores(_))));
    let cut = Media::open(&p.die[..0x2_0000]).unwrap();
    assert!(
        cut.entries().is_empty() && cut.folders().is_empty(),
        "the firmware alone"
    );
}

/// A content list in the pack's own order of folders is no concern of the set's: the same files give the same set.
#[test]
fn a_pack_s_set_is_its_files() {
    let a = FmanEntry::file("/Gallery/", "a.gif", 0x2_0005, GIF);
    let b = FmanEntry::file("/Gallery/", "b.amr", 0x4_0002, AMR);
    let set = |entries: &[FmanEntry]| {
        let spec = WindowSpec {
            chunks: vec![fman_chunk(entries, true)],
            ..WindowSpec::ucp(&[])
        };
        PrebuiltSet::of_pack(&window(&spec)).unwrap()
    };
    assert_eq!(set(&[a.clone(), b.clone()]), set(&[b, a.clone()]));
    // a pack that names the drive, as the 6230's does
    let on_drive = FmanEntry::file("C:/Gallery/", "a.gif", 0x2_0005, GIF);
    assert_eq!(set(&[on_drive]), set(&[a]));
}

/// The 3220's Gallery: a volume in a sector store, its files beside the FileManager's.
fn gallery() -> Vec<SlotSpec> {
    cnt::slots_of(&volume(&FatSpec::phone(vec![
        FatFile::new("predefgallery/predefphotos/Image001.jpg", JPEG),
        FatFile {
            attrs: 0x60,
            ..FatFile::new("predefgallery/predeftones/Alert.amr", AMR)
        },
        FatFile::new("predefgallery/predefgraphics/big.bin", &[7; 3000]),
        FatFile {
            deleted: true,
            ..FatFile::new("predefgallery/predefphotos/Gone.jpg", JPEG)
        },
    ])))
}

/// The same of the volume's sectors: the table of its clusters, a folder's entries, a file's bytes.
#[test]
fn a_sector_written_again_is_never_gone() {
    use ngfxe_testkit::synth::cnt::{DEAD, REPLACED, WRITING};
    let slots = gallery();
    let read = |slots: &[SlotSpec]| {
        let die = phone(&PhoneSpec {
            sectors: cnt::store(slots),
            ..spec()
        })
        .die;
        let m = Media::open(&die).unwrap();
        (listed(&m), m.integrity().at_rest())
    };
    let (want, rest) = read(&slots);
    assert!(rest && want.0.len() == 9);
    for (k, old) in slots.iter().enumerate() {
        let half = SlotSpec {
            status: WRITING,
            data: old.data[..40].to_vec(),
            ..old.clone()
        };
        for (status, new, rest) in [
            (REPLACED, None, false),
            (REPLACED, Some(half), false),
            (REPLACED, Some(old.clone()), false),
            (DEAD, Some(old.clone()), true),
        ] {
            let mut now = slots.clone();
            now[k].status = status;
            now.extend(new);
            assert_eq!(read(&now), (want.clone(), rest), "sector {}: {status:04X}", old.sector);
        }
    }
}

#[test]
fn a_volume_s_files_beside_the_filemanager_s() {
    let slots = gallery();
    let with = |slots: &[SlotSpec]| {
        phone(&PhoneSpec {
            sectors: cnt::store(slots),
            ..spec()
        })
    };
    let p = with(&slots);
    let m = Media::open(&p.die).unwrap();
    assert_eq!(m.entries().len(), 6 + 3);
    let e = |path: &str| m.entries().iter().find(|e| e.path() == path).unwrap();
    let photo = e("/predefgallery/predefphotos/Image001.jpg");
    assert_eq!(
        (photo.store, photo.recorded_size),
        (Store::Fat, Some(JPEG.len() as u32))
    );
    assert_eq!((photo.kind.kind, photo.store_type), (Kind::Jpeg, None));
    assert_eq!(photo.time.unwrap().to_string(), "2004-12-07 10:42:30");
    assert_eq!(m.read(photo.id).unwrap(), JPEG);
    let tone = e("/predefgallery/predeftones/Alert.amr");
    assert!(tone.marks.has(Mark::ForwardLocked) && m.read(tone.id).unwrap() == AMR);
    assert!(m.integrity().at_rest());
    // its sectors, its directory entry's among them, inside the store's own span
    let big = e("/predefgallery/predefgraphics/big.bin");
    let places = m.extents(big.id);
    let held: usize = places.iter().map(ExactSizeIterator::len).sum();
    assert_eq!(held, (6 + 1) * 520, "six sectors of bytes and one of its folder");
    let store = (SECTORS_BASE - 0x0100_0000) as usize;
    let span = m.spans().iter().find(|s| s.contains(&store)).unwrap();
    assert!(places.iter().all(|r| span.start <= r.start && r.end <= span.end));

    // a sector there are two live copies of, and one the volume lost
    let seven = |s: &SlotSpec| s.data.iter().all(|b| *b == 7);
    let of_big = slots.iter().position(seven).unwrap();
    let mut two = slots.clone();
    two.push(slots[of_big].clone());
    let p = with(&two);
    let m = Media::open(&p.die).unwrap();
    let marked: Vec<String> = m
        .entries()
        .iter()
        .filter(|e| e.marks.has(Mark::TwoCopies))
        .map(ngfxe_fw_media::Entry::path)
        .collect();
    assert_eq!(marked, ["/predefgallery/predefgraphics/big.bin"]);
    assert_eq!(m.integrity().twice, 1);
    let mut lost = slots;
    lost[of_big].status = cnt::GIVEN_UP;
    let p = with(&lost);
    let m = Media::open(&p.die).unwrap();
    let big = m.entries().iter().find(|e| e.path() == marked[0]).unwrap();
    assert!(big.marks.has(Mark::CutShort));
    assert_eq!(big.size, 3000);
}

/// The 6230: little-endian, linked at 0, its Gallery in a NAND after the NOR. The same files give the same entries as the
/// big-endian phone's, and those of the volume are beside them, each placed in the NAND.
#[test]
fn a_little_endian_phone_s_files_and_its_nand_s() {
    let gallery = volume(&FatSpec {
        sectors: 900,
        per_cluster: 4,
        files: vec![
            FatFile::new("predefgallery/predefphotos/Image001.jpg", JPEG),
            FatFile::new("predefgallery/predefgraphics/big.bin", &[7; 3000]),
        ],
        scattered: true,
    });
    let nand = nand::store(&gallery, 60);
    let image = little::image(&spec(), &nand);
    let m = Media::open(&image).unwrap();
    let big = phone(&spec());
    let big = Media::open(&big.die).unwrap();
    let nor: Vec<_> = m.entries().iter().filter(|e| e.store == Store::FileManager).collect();
    assert_eq!(nor, big.entries().iter().collect::<Vec<_>>());
    for e in nor {
        assert_eq!(m.read(e.id), big.read(e.id), "{}", e.path());
        assert_eq!(m.extents(e.id), big.extents(e.id), "{}", e.path());
    }
    let e = |path: &str| m.entries().iter().find(|e| e.path() == path).unwrap();
    let photo = e("/predefgallery/predefphotos/Image001.jpg");
    assert_eq!((photo.store, photo.kind.kind), (Store::Fat, Kind::Jpeg));
    assert_eq!(m.read(photo.id).unwrap(), JPEG);
    let long = e("/predefgallery/predefgraphics/big.bin");
    assert_eq!(m.read(long.id).unwrap(), [7; 3000].as_slice());
    let of_pieces: Vec<u8> = m
        .pieces(long.id)
        .iter()
        .flat_map(|p| &image[p.range.clone()])
        .copied()
        .collect();
    assert_eq!(of_pieces, [7; 3000]);
    let held: usize = m.extents(long.id).iter().map(ExactSizeIterator::len).sum();
    assert_eq!(held, (6 + 1) * 528, "six pages of bytes and one of its folder");
    let span = m.spans().iter().find(|s| s.end == image.len()).unwrap();
    assert_eq!(span.len(), nand.len());
    assert!(m.extents(long.id).iter().all(|r| span.start <= r.start));
    assert!(m.integrity().at_rest());
    // the NOR alone: what it holds, and no more
    let alone = Media::open(&image[..16 << 20]).unwrap();
    assert_eq!(alone.entries().len(), 6);
    // the files it came with are told by either image
    let set = PrebuiltSet::of(&m);
    assert!(m.entries().iter().all(|e| set.has(e)) && big.entries().iter().all(|e| set.has(e)));
}

/// A volume before a file was deleted and after: the file's entry marked and its first cluster taken out, its clusters free.
/// The sectors the volume changed or gave up, by number, and the file's own.
fn deleted_on(spec: &FatSpec, gone: &str) -> (Vec<u8>, Vec<u8>, Vec<usize>) {
    let before = volume(spec);
    let mut after_spec = spec.clone();
    let f = after_spec.files.iter_mut().find(|f| f.path == gone).unwrap();
    f.deleted = true;
    let mut after = volume(&after_spec);
    // the phone takes the first cluster out of the marked entry
    let v = ngfxe_fmt_fat::Volume::open(&before).unwrap();
    let limits = ngfxe_fmt_fat::Limits { entries: 100, depth: 8 };
    let file = v
        .files(&limits)
        .into_iter()
        .find(|f| format!("{}/{}", f.folder.join("/"), f.name) == gone)
        .unwrap();
    after[file.at + 26..file.at + 28].fill(0);
    let own: Vec<usize> = file
        .runs
        .iter()
        .flat_map(|r| (r.start..r.end).step_by(512))
        .map(|at| at / 512)
        .collect();
    (before, after, own)
}

const GONE: &str = "predefgallery/predefphotos/Gone.jpg";

fn kept_volume() -> FatSpec {
    FatSpec {
        sectors: 900,
        per_cluster: 1,
        files: vec![
            FatFile::new("predefgallery/predefphotos/Image001.jpg", JPEG),
            FatFile::new(GONE, &[JPEG, &[7; 1500]].concat()),
            FatFile::new("predefgallery/predefgraphics/big.bin", &[8; 700]),
        ],
        scattered: false,
    }
}

/// What a deleted file of a volume is told by: an older copy of its entry, of the table's sectors, and the copies its sectors
/// were given up with. Found the same in a NAND (the 6230's) and in the NOR's sector store (the 3220's); once the store has
/// cleaned up, the marked entry alone, with nothing of its bytes.
#[test]
fn a_volume_s_deleted_file_from_what_its_store_kept() {
    let (before, after, own) = deleted_on(&kept_volume(), GONE);
    let sectors = |v: &[u8]| v.chunks(512).map(<[u8]>::to_vec).collect::<Vec<_>>();
    let (was, is) = (sectors(&before), sectors(&after));
    let written = |s: &[u8]| s.iter().any(|b| *b != 0xFF);
    let want = [JPEG, &[7; 1500]].concat();
    let gone_of = |m: &Media<'_>| {
        let h = m.history();
        let found: Vec<(String, bool, bool, Option<Vec<u8>>)> = h
            .entries()
            .iter()
            .filter(|e| e.store == Store::Fat)
            .map(|e| {
                (
                    e.path(),
                    e.marks.has(Mark::Deleted),
                    e.marks.has(Mark::NoData),
                    h.read(e.id).map(<[u8]>::to_vec),
                )
            })
            .collect();
        found
    };

    // the 6230's NAND: each changed sector's older copy before its live one, the file's own given up
    let units = 120u32;
    let mut pages: Vec<Vec<nand::PageSpec>> = vec![Vec::new(); units as usize];
    for (n, (old, new)) in was.iter().zip(&is).enumerate() {
        let unit = &mut pages[n % units as usize];
        let sector = n as u32;
        if own.contains(&n) {
            unit.push(nand::PageSpec {
                state: nand::GIVEN_UP,
                ..nand::PageSpec::live(sector, old)
            });
        } else if old != new {
            unit.push(nand::PageSpec::live(sector, old));
            unit.push(nand::PageSpec::live(sector, new));
        } else if written(new) {
            unit.push(nand::PageSpec::live(sector, new));
        }
    }
    let mut chip = vec![0xFF; nand::BLOCK];
    for (p, k) in pages.iter().zip(0u32..) {
        chip.extend(nand::unit(k, 1, nand::LIVE, p));
    }
    chip.extend(vec![0xFF; nand::BLOCK]);
    let m = Media::open_nand(&chip).unwrap();
    assert_eq!(paths(&m).len(), 2, "the live files: {:?}", paths(&m));
    assert_eq!(gone_of(&m), [(format!("/{GONE}"), true, false, Some(want.clone()))]);
    let image = little::image(&spec(), &chip);
    let both = Media::open(&image).unwrap();
    let h = both.history();
    let e = h.entries().iter().find(|e| e.store == Store::Fat).unwrap();
    // its pieces are where its bytes are in the image
    let at: Vec<u8> = h
        .pieces(e.id)
        .iter()
        .flat_map(|p| &image[p.range.clone()])
        .copied()
        .collect();
    assert_eq!(at, want);

    // the 3220's: a dead copy before the live one, the file's own given up
    let mut slots = Vec::new();
    for (n, (old, new)) in was.iter().zip(&is).enumerate() {
        let sector = n as u32;
        if own.contains(&n) {
            slots.push(SlotSpec {
                status: cnt::GIVEN_UP,
                ..SlotSpec::live(sector, old)
            });
        } else if old != new {
            slots.push(SlotSpec {
                status: cnt::DEAD,
                ..SlotSpec::live(sector, old)
            });
            slots.push(SlotSpec::live(sector, new));
        } else if new.iter().any(|b| *b != 0) {
            slots.push(SlotSpec::live(sector, new));
        }
    }
    let die = |slots: &[SlotSpec]| {
        phone(&PhoneSpec {
            sectors: cnt::store(slots),
            ..spec()
        })
        .die
    };
    let d = die(&slots);
    let m = Media::open(&d).unwrap();
    assert_eq!(gone_of(&m), [(format!("/{GONE}"), true, false, Some(want))]);

    // cleaned up: no copy but the live ones
    let live: Vec<SlotSpec> = slots.into_iter().filter(|s| s.status == cnt::LIVE).collect();
    let d = die(&live);
    let m = Media::open(&d).unwrap();
    assert_eq!(gone_of(&m), [(format!("/{GONE}"), true, true, None)]);
}
