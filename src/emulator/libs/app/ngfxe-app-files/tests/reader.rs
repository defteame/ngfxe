// SPDX-License-Identifier: MPL-2.0

//! One phone's files, followed: the listing, the stability rule, what a file's bytes are asked by.

mod support;

use ngfxe_app_files::reader::{BEGUN_US, BLOCK, Head, MadeFrom, QUIET_US, Reader};
use ngfxe_app_proto::protocol::{AppKind, FileFrom, FileGroup, FileMark, FilesSource, FilesState, PhoneApp, PhoneFile};
use ngfxe_media::Kind;
use ngfxe_media::mms::{self as pdu, status};
use support::{PNG, amr, block_of_page, die, file, gif, jar, jpeg, mms};

fn at_rest() -> Head {
    Head {
        whole: true,
        followed: true,
        at: Some(5),
        ..Head::default()
    }
}

/// A running phone's flash whole, at `guest_us`, nothing seen to change before.
fn running(guest_us: u64) -> Head {
    Head {
        whole: true,
        running: true,
        followed: true,
        guest_us,
        ..Head::default()
    }
}

/// The `blocks` of `new`, seen to change at `guest_us`.
fn changed(new: &[u8], blocks: &[u32], guest_us: u64) -> (Head, Vec<u8>) {
    let bytes = blocks
        .iter()
        .flat_map(|b| new[*b as usize * BLOCK..(*b as usize + 1) * BLOCK].iter().copied())
        .collect();
    let head = Head {
        blocks: blocks.to_vec(),
        running: true,
        followed: true,
        guest_us,
        changed: blocks.iter().map(|b| (*b, guest_us)).collect(),
        ..Head::default()
    };
    (head, bytes)
}

fn one<'v>(files: &'v [PhoneFile], name: &str) -> &'v PhoneFile {
    files
        .iter()
        .find(|f| f.view.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("{name} is not listed"))
}

#[test]
fn a_phone_at_rest_is_listed_by_what_its_files_are() {
    let d = die(&[
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Tones", "Bell", 0x40002, &amr()),
        file("Gallery/Received files", "a\u{202E}fig.exe", 0x20005, &gif()),
        file("Messages/INBOX", "6F19+15551234", 1, b"\x8C\x84\x98x"),
        file("java/games/Snake", "Snake.jar", 0x0010_0001, b"not a jar"),
    ]);
    let mut r = Reader::new("phone:p1");
    assert_eq!(r.news().map(|v| v.state), Some(FilesState::Reading));
    r.flash(at_rest(), d);
    let v = r.news().expect("the listing");
    assert!(r.news().is_none(), "told once");
    assert_eq!(
        (v.state, v.at, v.source),
        (FilesState::Ready, Some(5), FilesSource::Kept)
    );
    assert_eq!(v.files.len(), 4, "the message store's file is no file here");
    assert!(!v.prebuilt);
    let photo = one(&v.files, "Image001.jpg");
    assert_eq!((photo.group, photo.from), (FileGroup::Photos, Some(FileFrom::Camera)));
    assert_eq!(photo.folder, ["Gallery", "Images"]);
    assert_eq!(
        photo.view.size,
        jpeg(1).len() as u64,
        "the data's length, where the phone records none"
    );
    assert!(photo.view.marks.is_empty());
    let tone = one(&v.files, "Bell");
    assert_eq!((tone.group, tone.view.kind), (FileGroup::Sounds, Kind::Amr));
    assert_eq!(tone.view.stored_as, Some(Kind::Midi));
    let got = one(&v.files, "afig.exe");
    assert_eq!((got.group, got.from), (FileGroup::Pictures, Some(FileFrom::Received)));
}

#[test]
fn a_multimedia_message_is_a_message_with_its_parts_and_never_its_files_name() {
    let t = 1_790_000_000;
    let d = die(&[
        file("Messages/INBOX", "6F19+15550100", 1, &mms("Later", t + 60)),
        file("Messages/INBOX", "6F1A+15550100", 1, &mms("Sunrise\u{202E}", t)),
        file("Messages/DRAFTS", "6F1B+15550111", 1, b"no message at all"),
    ]);
    let mut r = Reader::new("");
    // of a phone made from an image that holds them: they are still a person's
    r.prebuilt_of(&d, MadeFrom::Factory).expect("the image's files");
    r.flash(at_rest(), d);
    let v = r.view();
    assert!(v.files.is_empty() && v.messages.iter().all(|m| m.marks.is_empty()));
    let json = serde_json::to_string(&v).expect("a listing");
    assert!(!json.contains("6F19") && !json.contains("+15550111"), "{json}");
    let subjects: Vec<_> = v.messages.iter().map(|m| m.subject.as_deref()).collect();
    assert_eq!(subjects, [None, Some("Sunrise"), Some("Later")], "oldest first");
    let m = &v.messages[1];
    assert_eq!((m.folder.as_str(), m.from.as_deref()), ("Inbox", Some("+15550100")));
    assert_eq!(
        (m.to.as_slice(), m.at),
        (&["+15550199".to_owned()][..], Some(t * 1_000))
    );
    let parts: Vec<_> = m
        .parts
        .iter()
        .map(|p| (p.view.name.as_deref().unwrap_or_default(), p.view.kind))
        .collect();
    assert_eq!(
        parts,
        [
            ("sun.gif", Kind::Gif),
            ("words.txt", Kind::Text),
            ("Picture 3", Kind::Jpeg),
            ("layout.smil", Kind::Smil)
        ]
    );
    assert_eq!(m.parts[1].text.as_deref(), Some("Grüße"));
    assert_eq!(r.bytes(&m.parts[0].view.id, None), Ok((gif().into(), None)));
    assert_eq!(r.held(&m.parts[2].view.id).map(|h| h.kind), Some(Kind::Jpeg));
    // one that does not read is its file, whole
    let raw = &v.messages[0];
    assert_eq!((raw.folder.as_str(), raw.parts.len()), ("Drafts", 1));
    assert_eq!(raw.parts[0].view.name.as_deref(), Some("Message.mms"));
    assert_eq!(
        r.bytes(&raw.parts[0].view.id, None),
        Ok((b"no message at all".as_slice().into(), None))
    );
}

/// A delivery report the phone keeps among its messages is known by its type, whatever its file is called, and is shown
/// as received from the number it is about, with what it says. Its file stays as the phone has it.
#[test]
fn a_delivery_report_is_shown_as_what_it_says() {
    let t = 1_790_000_000;
    let report = |status| pdu::delivery("m1@mmsc", "+15550100", t, status);
    let says = [
        (status::EXPIRED, "Delivery report: expired"),
        (status::RETRIEVED, "Delivery report: delivered"),
        (status::REJECTED, "Delivery report: rejected"),
        (status::DEFERRED, "Delivery report: deferred"),
        (status::UNRECOGNISED, "Delivery report: not recognised"),
        (status::INDETERMINATE, "Delivery report: result not known"),
        (status::FORWARDED, "Delivery report: forwarded"),
        (status::UNREACHABLE, "Delivery report: recipient not reachable"),
        // not the standard's: nothing is said of it
        (0x88, "Delivery report"),
    ];
    for (status, words) in says {
        let mut r = Reader::new("");
        let kept = report(status);
        r.flash(at_rest(), die(&[file("Messages/INBOX", "6F19", 1, &kept)]));
        let v = r.view();
        let [m] = v.messages.as_slice() else {
            panic!("{} messages", v.messages.len())
        };
        assert_eq!(
            (m.from.as_deref(), m.subject.as_deref()),
            (Some("+15550100"), Some(words)),
            "{status:#x}"
        );
        assert!(m.to.is_empty() && m.parts.is_empty(), "{status:#x}");
        assert_eq!((m.folder.as_str(), m.at), ("Inbox", Some(t * 1_000)));
        assert_eq!(m.size, kept.len() as u64);
        assert_eq!(r.bytes(&format!("{}.0", m.id), None), Ok((kept.into(), None)));
    }
    // beside it, one that came and one that was sent are what they were
    let words = pdu::Part {
        content_type: "text/plain".into(),
        name: "words.txt".into(),
        content_id: String::new(),
        data: b"Hello".to_vec(),
    };
    let sent = pdu::send_req("t", &["+15550100".to_owned()], "", &[words]);
    let mut r = Reader::new("");
    r.flash(
        at_rest(),
        die(&[
            file("Messages/INBOX", "6F19", 1, &report(status::RETRIEVED)),
            file("Messages/INBOX", "6F1A", 1, &mms("Sunrise", t + 30)),
            file("Messages/SENT", "6F1B", 1, &sent),
        ]),
    );
    let v = r.view();
    let shown: Vec<_> = v
        .messages
        .iter()
        .map(|m| (m.from.as_deref(), m.to.len(), m.subject.as_deref(), m.parts.len()))
        .collect();
    assert_eq!(
        shown,
        [
            (None, 1, None, 1),
            (Some("+15550100"), 0, Some("Delivery report: delivered"), 0),
            (Some("+15550100"), 1, Some("Sunrise"), 4),
        ]
    );
}

#[test]
fn a_file_cut_short_at_rest_is_marked_and_still_read() {
    let mut short = jpeg(1);
    short.truncate(40);
    let mut r = Reader::new("");
    r.flash(
        at_rest(),
        die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &short)]),
    );
    let v = r.view();
    let f = one(&v.files, "Image001.jpg");
    assert_eq!(f.view.marks, [FileMark::CutShort]);
    assert_eq!(r.bytes(&f.view.id, None), Ok(((&short).into(), None)));
    assert_eq!(r.bytes(&f.view.id, Some(4)), Ok(((&short[..4]).into(), Some(40))));
    assert!(r.bytes("ffff-00000000", None).is_err());
}

#[test]
fn a_running_phones_file_is_taken_once_nothing_of_it_changed_for_a_while() {
    let old = file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1));
    let before = die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]);
    let after = die(&[
        old,
        file("Gallery/Images", "Image002.jpg", 0x20001, &jpeg(2)).on_page(1),
    ]);
    let t = 60_000_000;
    let mut r = Reader::new("");
    r.flash(running(t), before);
    let v = r.view();
    assert!(
        one(&v.files, "Image001.jpg").view.marks.is_empty(),
        "nothing of it changed"
    );
    // a new photo: its records in a block that changed
    let (head, bytes) = changed(&after, &[block_of_page(1)], t + 1_000_000);
    r.flash(head, bytes);
    let v = r.view();
    assert!(one(&v.files, "Image001.jpg").view.marks.is_empty());
    let new = one(&v.files, "Image002.jpg");
    assert_eq!(new.view.marks, [FileMark::BeingWritten]);
    let id = new.view.id.clone();
    assert!(!r.row(&id).expect("its row").settled);
    // a later keep that changed nothing, too soon, then late enough
    let quiet = |r: &mut Reader, at: u64| {
        r.flash(
            Head {
                running: true,
                followed: true,
                guest_us: at,
                ..Head::default()
            },
            Vec::new(),
        );
        r.row(&id).expect("its row").settled
    };
    assert!(!quiet(&mut r, t + QUIET_US));
    assert!(quiet(&mut r, t + 1_000_000 + QUIET_US));
    assert!(one(&r.view().files, "Image002.jpg").view.marks.is_empty());
}

#[test]
fn a_file_in_a_block_that_keeps_changing_is_taken_once_its_bytes_stay_the_same() {
    let files = |tail: &[u8]| {
        die(&[
            file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
            // another of the phone's files in the same block, written again and again
            file("Hidden", "log", 1, tail),
        ])
    };
    let mut r = Reader::new("");
    r.flash(running(0), files(b"0"));
    let b = block_of_page(0);
    for i in 1..=8_u64 {
        let d = files(format!("{i}").as_bytes());
        let (head, bytes) = changed(&d, &[b], i * 1_000_000);
        r.flash(head, bytes);
        let v = r.view();
        let settled = |name| r.row(&one(&v.files, name).view.id).expect("its row").settled;
        assert_eq!(settled("Image001.jpg"), i * 1_000_000 >= QUIET_US, "at {i} s");
        assert!(!settled("log"));
    }
}

#[test]
fn a_recording_is_not_taken_while_it_records() {
    // the phone makes the file, records for a minute, and writes it whole when it is stopped
    let with = |data: &[u8]| {
        die(&[
            file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
            file("Gallery/Recordings", "Record001.amr", 0x40005, data).on_page(1),
        ])
    };
    for begun in [&b""[..], b"#!AMR\n"] {
        let mut r = Reader::new("");
        r.flash(
            running(0),
            die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]),
        );
        let block = block_of_page(1);
        let mut t = 1_000_000;
        let (head, bytes) = changed(&with(begun), &[block], t);
        r.flash(head, bytes);
        let settled = |r: &Reader| {
            let v = r.view();
            let f = one(&v.files, "Record001.amr");
            let row = r.row(&f.view.id).expect("its row");
            assert_eq!(!row.settled, f.view.marks.contains(&FileMark::BeingWritten));
            row.settled
        };
        let wait = |r: &mut Reader, t: u64| {
            r.flash(
                Head {
                    running: true,
                    followed: true,
                    guest_us: t,
                    ..Head::default()
                },
                Vec::new(),
            );
        };
        while t < 60_000_000 {
            assert!(!settled(&r), "{begun:?} at {t}");
            t += 5_000_000;
            wait(&mut r, t);
        }
        let (head, bytes) = changed(&with(&amr()), &[block], t);
        r.flash(head, bytes);
        assert!(!settled(&r));
        wait(&mut r, t + QUIET_US);
        assert!(settled(&r));
        // one that never gets anything is what it is
        let (head, bytes) = changed(&with(begun), &[block], t);
        r.flash(head, bytes);
        wait(&mut r, t + BEGUN_US);
        assert!(settled(&r), "{begun:?}");
    }
}

#[test]
fn a_phone_that_keeps_nothing_shows_its_files_at_once_and_takes_them_a_little_later() {
    let mut r = Reader::new("");
    let d = die(&[
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Images", "Image002.jpg", 0x20001, &jpeg(2)[..30]),
    ]);
    let head = Head {
        source: FilesSource::Session,
        followed: false,
        ..running(50_000_000)
    };
    r.flash(head, d);
    let v = r.view();
    let (whole, cut) = (one(&v.files, "Image001.jpg"), one(&v.files, "Image002.jpg"));
    assert!(whole.view.marks.is_empty());
    assert_eq!(cut.view.marks, [FileMark::BeingWritten], "visibly unfinished");
    assert!(
        !r.row(&whole.view.id).expect("its row").settled,
        "nothing is known of it yet"
    );
    r.flash(
        Head {
            source: FilesSource::Session,
            running: true,
            guest_us: 50_000_000 + QUIET_US,
            ..Head::default()
        },
        Vec::new(),
    );
    assert!(r.row(&whole.view.id).expect("its row").settled);
    assert_eq!(one(&r.view().files, "Image002.jpg").view.marks, [FileMark::CutShort]);
}

#[test]
fn a_change_elsewhere_in_the_flash_is_news_of_the_time_alone() {
    let d = die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]);
    let mut r = Reader::new("");
    r.flash(running(0), d.clone());
    let v = r.news().expect("the listing");
    let (mut head, bytes) = changed(&d, &[0], 9_000_000);
    head.at = Some(77);
    r.flash(head, bytes);
    let w = r.news().expect("the time");
    assert_eq!(w.at, Some(77));
    assert_eq!(v.files, w.files);
}

#[test]
fn a_snapshot_drops_what_was_read_until_the_flash_comes_again() {
    let d = die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]);
    let mut r = Reader::new("");
    r.flash(running(0), d.clone());
    r.dropped(FilesState::AfterSnapshot);
    let v = r.news().expect("dropped");
    assert_eq!((v.state, v.files.len()), (FilesState::AfterSnapshot, 0));
    // blocks of a flash that was dropped are refused, the whole one taken
    let (head, bytes) = changed(&d, &[3], 1);
    r.flash(head, bytes);
    assert_eq!(r.state(), FilesState::Failed);
    r.flash(running(2), d);
    assert_eq!((r.state(), r.rows().len()), (FilesState::Ready, 1));
}

/// A phone without a file system: its listing is ready with nothing in it, what came with it as a file is known (nothing),
/// and so again after a restart.
#[test]
fn a_phone_without_a_file_system_has_an_empty_listing() {
    let mut r = Reader::new("");
    r.dropped(FilesState::Ready);
    let v = r.news().expect("the listing");
    assert_eq!((v.state, v.prebuilt, v.error), (FilesState::Ready, true, None));
    assert!(v.files.is_empty() && v.messages.is_empty() && v.apps.is_empty() && v.folders.is_empty());
    r.dropped(FilesState::AfterRestart);
    assert_eq!(r.news().map(|v| v.state), Some(FilesState::AfterRestart));
    r.dropped(FilesState::Ready);
    assert_eq!(r.news().map(|v| v.state), Some(FilesState::Ready));
}

#[test]
fn a_flash_that_is_none_fails_in_words() {
    for bytes in [Vec::new(), vec![0xFF; 1 << 20], vec![0; 12]] {
        let mut r = Reader::new("");
        r.flash(at_rest(), bytes);
        let v = r.view();
        assert_eq!((v.state, v.files.len()), (FilesState::Failed, 0));
        assert!(v.error.is_some_and(|e| !e.is_empty()));
    }
}

#[test]
fn the_files_a_phone_came_with_are_marked_while_they_are_as_they_were() {
    let image = die(&[
        file("Gallery/Graphics", "Sky.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Graphics", "Sea.jpg", 0x20001, &jpeg(2)),
    ]);
    let now = die(&[
        file("Gallery/Graphics", "Sky.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Graphics", "Sea.jpg", 0x20001, &jpeg(3)),
    ]);
    let mut r = Reader::new("");
    r.flash(at_rest(), now.clone());
    let tsv = r.prebuilt_of(&image, MadeFrom::Factory).expect("the image's files");
    let marked = |r: &Reader| {
        let v = r.view();
        assert!(v.prebuilt);
        v.files
            .iter()
            .map(|f| f.view.marks.contains(&FileMark::Prebuilt))
            .collect::<Vec<bool>>()
    };
    assert_eq!(marked(&r), [false, true], "a file changed since is the person's");
    // kept as text, and read back
    let mut again = Reader::new("");
    again.prebuilt(&tsv);
    again.flash(at_rest(), now.clone());
    assert_eq!(marked(&again), [false, true]);
    // on a phone that writes round them: the factory's bytes are whole, the changed file waits
    let (head, bytes) = changed(&now, &[block_of_page(0)], 1_000_000);
    again.flash(running(0), now);
    again.flash(head, bytes);
    let settled: Vec<bool> = again.rows().iter().map(|r| r.settled).collect();
    assert_eq!(settled, [false, true]);
}

/// What a change names a file and a folder by: the Gallery's alone, and a file only once it is settled.
#[test]
fn the_gallery_s_files_and_folders_can_be_named_to_the_phone() {
    let d = die(&[
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Images", "Image002.jpg", 0x20001, &[]),
        file("Gallery/Images/Holiday", "Sea.jpg", 0x20001, &jpeg(2)),
        file("java/games/a", "a.jar", 0x0010_0001, b"PK"),
        file("Gallery", "User Content Package", 1, b"x"),
    ]);
    let mut r = Reader::new("");
    r.flash(at_rest(), d.clone());
    let v = r.view();
    let of = |name: &str| one(&v.files, name).clone();
    let (first, empty) = (of("Image001.jpg"), of("Image002.jpg"));
    let held = first.held.clone().expect("a file of the Gallery");
    assert!(held.id.is_some());
    assert_eq!(
        (held.folder.join("/"), held.name.as_str(), held.store_type, held.crc),
        (
            "Gallery/Images".to_owned(),
            "Image001.jpg",
            Some(0x20001),
            Some(first.crc)
        )
    );
    // what an interrupted write leaves: marked, and as easily deleted
    assert_eq!(empty.view.marks, [FileMark::CutShort]);
    assert_eq!(empty.held.map(|h| h.crc), Some(None));
    assert!(of("a.jar").held.is_none() && of("User Content Package").held.is_none());
    let folders: Vec<_> = v.folders.iter().map(|f| (f.held.words.as_str(), f.stays)).collect();
    // the phone's own stays, a person's can be deleted
    assert_eq!(
        folders,
        [("Gallery › Images", true), ("Gallery › Images › Holiday", false)]
    );
    assert_eq!(v.folders[0].folder, first.folder);
    assert!(v.folders.iter().all(|f| f.held.id.is_some()));
    // a file the phone is writing cannot be named
    let mut r = Reader::new("");
    let mut head = running(1_000_000);
    head.changed = (0..256).map(|b| (b, 1_000_000)).collect();
    r.flash(head, d);
    assert!(r.view().files.iter().all(|f| f.held.is_none()));
}

/// A phone made from the factory's die came with every file of it, at its path with its bytes, a person's own folder's
/// too (the 3100's factory pictures are in Gallery › Images); a file replaced at its path is the person's. From an image
/// brought in, the same folder's files are not.
#[test]
fn a_factory_die_s_files_came_with_the_phone_wherever_they_are() {
    let made = die(&[
        file("Gallery/Images", "Build.gif", 0x20005, &gif()),
        file("Gallery/Images", "Control.jpg", 0x20001, &jpeg(1)),
    ]);
    let replaced = die(&[
        file("Gallery/Images", "Build.gif", 0x20005, &gif()),
        file("Gallery/Images", "Control.jpg", 0x20001, &jpeg(2)),
    ]);
    for (from, now, want) in [
        (MadeFrom::Factory, made.clone(), [true, true]),
        (MadeFrom::Factory, replaced, [true, false]),
        (MadeFrom::Elsewhere, made.clone(), [false, false]),
    ] {
        let mut r = Reader::new("");
        r.prebuilt_of(&made, from).expect("the image's files");
        r.flash(at_rest(), now);
        let v = r.view();
        let pre = ["Build.gif", "Control.jpg"].map(|n| one(&v.files, n).view.marks.contains(&FileMark::Prebuilt));
        assert_eq!(pre, want, "{from:?}");
    }
}

#[test]
fn a_photo_in_an_image_brought_in_is_its_user_s() {
    let image = die(&[
        file("Gallery/Graphics", "Sky.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(2)),
    ]);
    let mut r = Reader::new("");
    r.prebuilt_of(&image, MadeFrom::Elsewhere).expect("the image's files");
    r.flash(at_rest(), image);
    let v = r.view();
    assert_eq!(one(&v.files, "Sky.jpg").view.marks, [FileMark::Prebuilt]);
    assert!(one(&v.files, "Image001.jpg").view.marks.is_empty());
}

/// An app's files as their names, its JAR first.
fn files_of(files: &[PhoneFile], a: &PhoneApp) -> Vec<String> {
    let name = |id: &String| {
        let f = files.iter().find(|f| f.view.id == *id).expect("a file of the listing");
        f.view.name.clone().unwrap_or_default()
    };
    a.files.iter().map(name).collect()
}

/// The apps the files make: each file of the kind in one, by the suite's name where one reads, else by a file's.
#[test]
fn a_java_app_is_one_by_its_name_with_its_files_and_its_icon() {
    const SNAKE: &str =
        "MIDlet-Name: Snake EX\nMIDlet-Vendor: V\u{202E}n\nMIDlet-Version: 1.2\nMIDlet-1: S, /icon.png, a.M\n";
    // a descriptor made from a manifest, which begins as one, with a setting the phone wrote into it
    const BACK: &str =
        "Manifest-Version: 1.0\nMIDlet-Name: Back\nMIDlet-1: B, icon.png, a.M\nMIDlet-Jar-URL: b.jar\nsound: on\n";
    let d = die(&[
        file("java/games/sn", "sn.jar", 0x0010_0001, &jar(SNAKE)),
        file(
            "java/games/sn",
            "sn.jad",
            0x1_0005,
            b"MIDlet-Name: Snake EX\nMIDlet-Jar-URL: sn.jar\n",
        ),
        file("java/games/sn", "rms", 1, b"midp-rms\0\x01"),
        file("java/games/bk", "b.jad", 0x1_0005, BACK.as_bytes()),
        file(
            "java/applications/Mail",
            "mail.jar",
            0x0010_0001,
            &jar("MIDlet-1: Mail, , a.M\n"),
        ),
        file("java/games/broken", "broken.jar", 0x0010_0001, b"PK\x03\x04 cut"),
        // two beside each other, each with its own, and what neither can be told to have saved
        file(
            "Gallery/Received files",
            "One.JAR",
            0x0010_0001,
            &jar("MIDlet-Name: One\n"),
        ),
        file(
            "Gallery/Received files",
            "one.jad",
            0x1_0005,
            b"MIDlet-Name: One\nMIDlet-Jar-URL: x\n",
        ),
        file(
            "Gallery/Received files",
            "two.jad",
            0x1_0005,
            b"MIDlet-Name: Two\nMIDlet-Jar-URL: x\n",
        ),
        file("Gallery/Received files", "saved", 1, b"midp-rms\0\x02"),
        file("Gallery/Received files", "notes.txt", 1, b"MIDlet notes"),
    ]);
    let mut r = Reader::new("");
    r.flash(at_rest(), d);
    let v = r.view();
    let seen: Vec<(&str, Option<AppKind>, Vec<String>, bool)> = v
        .apps
        .iter()
        .map(|a| (a.name.as_str(), a.kind, files_of(&v.files, a), a.icon.is_some()))
        .collect();
    let names = |n: &[&str]| n.iter().map(|s| (*s).to_owned()).collect::<Vec<String>>();
    let (game, app) = (Some(AppKind::Game), Some(AppKind::App));
    assert_eq!(
        seen,
        [
            ("Back", game, names(&["b.jad"]), false),
            ("broken.jar", game, names(&["broken.jar"]), false),
            ("Mail", app, names(&["mail.jar"]), false),
            ("One", None, names(&["One.JAR", "one.jad"]), false),
            ("saved", None, names(&["saved"]), false),
            ("Snake EX", game, names(&["sn.jar", "sn.jad", "rms"]), true),
            ("Two", None, names(&["two.jad"]), false),
        ]
    );
    let mut in_apps: Vec<&String> = v.apps.iter().flat_map(|a| &a.files).collect();
    let mut grouped: Vec<&String> = v
        .files
        .iter()
        .filter(|f| f.group == FileGroup::Apps)
        .map(|f| &f.view.id)
        .collect();
    in_apps.sort();
    grouped.sort();
    assert_eq!(in_apps, grouped, "each file in one app");
    assert!(
        v.files
            .iter()
            .any(|f| f.view.kind == Kind::Text && f.group == FileGroup::Other)
    );
    let snake = &v.apps[5];
    let jar = one(&v.files, "sn.jar");
    assert_eq!(
        (snake.vendor.as_deref(), snake.version.as_deref()),
        (Some("Vn"), Some("1.2")),
        "as it may be shown"
    );
    assert_eq!(
        (&snake.id, snake.jar.as_ref(), snake.crc),
        (&jar.view.id, Some(&jar.view.id), jar.crc)
    );
    assert_eq!(snake.jad, Some(one(&v.files, "sn.jad").view.id.clone()));
    let all: u64 = snake
        .files
        .iter()
        .map(|id| r.row(id).expect("a file").data.len() as u64)
        .sum();
    assert_eq!(snake.size, all);
    // its icon is a picture of its own, in no list
    let icon = snake.icon.as_ref().expect("an icon");
    assert_eq!(
        (icon.kind, icon.name.as_deref(), icon.size),
        (Kind::Png, Some("icon.png"), PNG.len() as u64)
    );
    assert_eq!(r.bytes(&icon.id, None), Ok((PNG.into(), None)));
    assert!(v.files.iter().all(|f| f.view.id != icon.id));
    assert!(r.bytes("no.icon", None).is_err());
    r.dropped(FilesState::AfterRestart);
    assert!(r.view().apps.is_empty() && r.bytes(&icon.id, None).is_err());
}

/// What a delete names an app by: its folder and all that is in it, its descriptor first and its JAR last. Only one among
/// the phone's games and applications is named so, alone in its folder and at rest, and none on a phone that keeps a list of
/// its apps.
#[test]
fn an_app_is_held_by_its_folder_with_all_that_is_in_it() {
    let game = |folder: &'static str| {
        vec![
            file(folder, "g.jar", 0x0010_0001, &jar("MIDlet-Name: Golf\n")),
            file(folder, "g.jad", 0x1_0005, b"MIDlet-Name: Golf\nMIDlet-Jar-URL: g.jar\n"),
            // saved data without a mark of its own is the app's by its name; a file of any other kind goes too
            file(folder, "RMS.rms", 0x20_0001, &[0, 1, 2, 3]),
            file(folder, "odd", 1, &[4, 5]),
        ]
    };
    let read = |files: &[support::File]| {
        let mut r = Reader::new("");
        r.flash(at_rest(), die(files));
        r
    };
    let held = |files: &[support::File]| {
        read(files)
            .view()
            .apps
            .iter()
            .map(|a| a.held.clone())
            .collect::<Vec<_>>()
    };
    let v = read(&game("java/games/Golf")).view();
    let a = &v.apps[0];
    assert_eq!(files_of(&v.files, a), ["g.jar", "g.jad", "RMS.rms"]);
    let h = a.held.as_ref().expect("a delete may take it");
    assert_eq!((h.folder.join("/"), h.name.as_str()), ("java/games".into(), "Golf"));
    let app = h.app.as_ref().expect("the app");
    let inside: Vec<&str> = app.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        (app.name.as_str(), inside),
        ("Golf", vec!["g.jad", "RMS.rms", "odd", "g.jar"])
    );
    assert!(
        app.files
            .iter()
            .all(|f| f.id.is_some() && f.id != h.id && f.crc.is_some())
    );
    assert!(
        v.files.iter().all(|f| f.held.is_none()),
        "its files are not deleted one by one"
    );
    assert!(held(&game("java/applications/Golf"))[0].is_some());
    for folder in [
        "java/email/Golf",
        "java/games",
        "Gallery/Received files",
        "java/games/a/b",
    ] {
        assert_eq!(held(&game(folder)), [None], "{folder}");
    }
    let mut two = game("java/games/Golf");
    two.push(file("java/games/Golf", "h.jar", 0x0010_0001, &jar("MIDlet-Name: H\n")));
    assert!(held(&two).iter().all(Option::is_none), "two in a folder");
    let mut listed = game("java/games/Golf");
    let register = "\u{C2}\u{C2}java\u{C2}midlet\u{C2}reg\u{C2}suite\u{C2}list\u{C2}file\u{C2}\u{C2}";
    listed.push(file("Hidden", register, 0x1_0001, &[0; 74]));
    assert_eq!(held(&listed), [None], "a phone with a list of its apps");
    // one that is being played is waited for
    let now = die(&game("java/games/Golf"));
    let (head, bytes) = changed(&now, &[block_of_page(0)], 1_000_000);
    let mut r = Reader::new("");
    r.flash(running(0), now);
    r.flash(head, bytes);
    assert!(r.view().apps[0].held.is_none());
}

/// The phone writes a descriptor again when its app is used: the app came with the phone still, and its descriptor with it.
/// What it saved is the person's.
#[test]
fn an_app_that_came_with_the_phone_still_did_after_it_was_played() {
    let manifest = "MIDlet-Name: G\nMIDlet-1: G, icon.png, a.M\n";
    let jad = |more: &str| format!("MIDlet-Name: G\nMIDlet-Jar-URL: g.jar\n{more}").into_bytes();
    let game = |jar_of: &str, more: &str| {
        vec![
            file("java/games/g", "g.jar", 0x0010_0001, &jar(jar_of)),
            file("java/games/g", "g.jad", 0x1_0005, &jad(more)),
        ]
    };
    let image = die(&game(manifest, ""));
    let mut played = game(manifest, "Used: yes\n");
    played.push(file("java/games/g", "rms", 1, b"midp-rms\0\x01"));
    let mut r = Reader::new("");
    r.prebuilt_of(&image, MadeFrom::Factory).expect("the image's files");
    r.flash(at_rest(), die(&played));
    let marked = |r: &Reader| {
        let v = r.view();
        let has = |m: &[FileMark]| m.contains(&FileMark::Prebuilt);
        let files: Vec<bool> = ["g.jar", "g.jad"].map(|n| has(&one(&v.files, n).view.marks)).to_vec();
        (
            has(&v.apps[0].marks),
            files,
            v.files.iter().filter(|f| has(&f.view.marks)).count(),
        )
    };
    assert_eq!(marked(&r), (true, vec![true, true], 2));
    // another JAR under its name is another app, whatever its descriptor says
    r.flash(at_rest(), die(&game("MIDlet-Name: H\n", "")));
    assert_eq!(marked(&r), (false, vec![false, false], 0));
    // a descriptor the phone is writing is waited for, though its app came with the phone
    let now = die(&played);
    let (head, bytes) = changed(&now, &[block_of_page(0)], 1_000_000);
    r.flash(running(0), now);
    r.flash(head, bytes);
    let v = r.view();
    let settled = |n: &str| r.row(&one(&v.files, n).view.id).expect("a file").settled;
    assert_eq!((settled("g.jar"), settled("g.jad")), (true, false));
    assert_eq!(v.apps[0].marks, [FileMark::Prebuilt, FileMark::BeingWritten]);
}

/// A memory card's files: under a folder of their own beside the flash's or alone, taken once the phone has left them alone for
/// long enough, and gone with the card; each named for a delete by its path on the card, the card's folders listed for files
/// to go into, and how full the card is.
#[test]
fn a_memory_card_is_one_more_place() {
    use ngfxe_app_files::card::{Given, SECTORS_32_MB, new_card};
    use ngfxe_app_files::places::Place;

    let now = ngfxe_app_files::PhoneTime::new(2004, [6, 1, 12, 0, 0]).unwrap();
    let with = |paths: &[&str]| {
        let files: Vec<Given> = paths
            .iter()
            .map(|p| Given {
                path: (*p).to_owned(),
                data: Some(b"GIF89a\x01\x00\x01\x00\x00\x00\x00;".to_vec()),
                time: None,
            })
            .collect();
        new_card(SECTORS_32_MB, now, &files).unwrap().to_file()
    };
    // alone: what `ngfxe files` lists of a card's file
    let mut r = Reader::new("k");
    r.card_alone(&with(&["Images/a.gif"]));
    let view = r.view();
    assert_eq!(view.state, FilesState::Ready);
    assert_eq!(view.files.len(), 1);
    assert_eq!(view.files[0].folder, ["Memory card", "Images"]);
    let held = view.files[0].held.as_ref().expect("named for a delete");
    assert_eq!(
        (held.card, held.id, held.folder.as_slice(), held.name.as_str()),
        (true, None, &["Images".to_owned()][..], "a.gif"),
        "by its path from the card's top"
    );
    let folders: Vec<(Vec<String>, Vec<String>, bool, String)> = view
        .folders
        .iter()
        .map(|f| (f.folder.clone(), f.held.path.clone(), f.held.card, f.held.words.clone()))
        .collect();
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<String>>();
    assert_eq!(
        folders,
        [
            (s(&["Memory card"]), s(&[]), true, "Memory card".to_owned()),
            (
                s(&["Memory card", "Images"]),
                s(&["Images"]),
                true,
                "Memory card › Images".to_owned()
            ),
        ]
    );
    // a cluster of 2 KiB for the folder and one for the file
    assert_eq!(
        view.card,
        Some(ngfxe_app_proto::protocol::Space {
            used: 2 * 2048,
            size: 32_030_720
        })
    );
    assert_eq!(view.memory, None, "no flash: the phone's memory is not known");
    assert_eq!((r.rows()[0].place, r.rows()[0].settled), (Place::Card, true));

    // a running phone writes a second: both wait until the card was left alone
    let flash = die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]);
    r.flash(running(1_000_000), flash.clone());
    let beside = r.rows().iter().filter(|r| r.place != Place::Card).count();
    r.card(Some(&with(&["Images/a.gif", "b.gif"])), 20_000_000);
    let settled = |r: &Reader| -> Vec<(String, bool)> {
        let on = r.rows().iter().filter(|r| r.place == Place::Card);
        on.map(|r| (r.entry.name.clone(), r.settled)).collect()
    };
    assert_eq!(r.rows().len(), beside + 2, "the flash's stay");
    assert_eq!(
        settled(&r),
        [("a.gif".to_owned(), true), ("b.gif".to_owned(), false)],
        "the first one's bytes have been the same long enough"
    );
    r.flash(running(20_000_000 + QUIET_US), flash);
    assert!(settled(&r).iter().all(|(_, s)| *s));
    // not formatted yet, then taken out
    r.card(
        Some(&ngfxe_app_files::card::Image::blank(SECTORS_32_MB).unwrap().to_file()),
        0,
    );
    assert!(settled(&r).is_empty());
    r.card(None, 0);
    assert_eq!(r.rows().len(), beside);
}

/// A phone's card is read before its own memory: nothing is listed, and the listing is not ready, until the memory is read
/// too, whether the files are opened, or read again after a snapshot or a restart.
#[test]
fn a_card_waits_for_the_phone_s_own_memory() {
    use ngfxe_app_files::card::{Given, SECTORS_32_MB, new_card};
    use ngfxe_app_files::places::Place;

    let now = ngfxe_app_files::PhoneTime::new(2004, [6, 1, 12, 0, 0]).unwrap();
    let picture = Given {
        path: "Images/a.gif".to_owned(),
        data: Some(gif()),
        time: None,
    };
    let card = new_card(SECTORS_32_MB, now, &[picture]).unwrap().to_file();
    let phone = die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]);
    let listed = |r: &Reader| {
        let v = r.view();
        (v.state, v.files.len(), v.folders.len(), v.card.is_some())
    };
    let places = |r: &Reader| r.rows().iter().map(|r| r.place).collect::<Vec<_>>();

    let mut r = Reader::new("k");
    r.card(Some(&card), 0);
    assert_eq!(
        listed(&r),
        (FilesState::Reading, 0, 0, false),
        "the card alone is not the phone's files"
    );
    r.flash(at_rest(), phone.clone());
    let v = r.view();
    assert_eq!(
        (v.state, places(&r)),
        (FilesState::Ready, vec![Place::Gallery, Place::Card])
    );
    assert!(v.card.is_some() && v.folders.iter().any(|f| f.held.card));
    for state in [FilesState::AfterSnapshot, FilesState::AfterRestart] {
        r.dropped(state);
        r.card(Some(&card), 0);
        assert_eq!(listed(&r), (state, 0, 0, false));
        r.flash(running(2 * QUIET_US), phone.clone());
        assert_eq!(
            (r.state(), places(&r)),
            (FilesState::Ready, vec![Place::Gallery, Place::Card])
        );
        assert!(r.rows().iter().all(|r| r.settled), "neither was seen to change");
    }
    // a phone that keeps nothing: its memory is looked at from now on, the card was not seen to change
    let mut r = Reader::new("k");
    r.card(Some(&card), 0);
    let head = Head {
        followed: false,
        ..running(2 * QUIET_US)
    };
    r.flash(head, phone.clone());
    let settled: Vec<(Place, bool)> = r.rows().iter().map(|r| (r.place, r.settled)).collect();
    assert_eq!(settled, [(Place::Gallery, false), (Place::Card, true)]);
}

/// Where the phone's own memory can't be read (it is damaged, or not to be had at all), its card's files are listed, with why
/// the phone's are not, whichever of the two comes first; without a card the reason stands alone.
#[test]
fn a_card_is_listed_where_the_phone_s_own_memory_can_t_be_read() {
    use ngfxe_app_files::card::{Given, SECTORS_32_MB, new_card};
    use ngfxe_app_files::places::Place;

    let now = ngfxe_app_files::PhoneTime::new(2004, [6, 1, 12, 0, 0]).unwrap();
    let picture = Given {
        path: "Images/a.gif".to_owned(),
        data: Some(gif()),
        time: None,
    };
    let card = new_card(SECTORS_32_MB, now, &[picture]).unwrap().to_file();
    let empty = new_card(SECTORS_32_MB, now, &[]).unwrap().to_file();
    let phone = die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]);
    let listed = |r: &Reader| {
        let v = r.view();
        (v.state, v.files.len(), v.folders.len(), v.card.is_some(), v.error)
    };
    let damaged = |head: fn() -> Head| move |r: &mut Reader| r.flash(head(), vec![0xFF; 1 << 20]);
    let at_rest_damaged = damaged(at_rest);
    let running_damaged = damaged(|| running(2 * QUIET_US));
    let none = |r: &mut Reader| r.failed("This phone has no memory of its own");
    let ways: [&dyn Fn(&mut Reader); 3] = [&at_rest_damaged, &running_damaged, &none];
    for unread in ways {
        let mut r = Reader::new("k");
        unread(&mut r);
        let why = r.error().expect("why").to_owned();
        assert_eq!(listed(&r), (FilesState::Failed, 0, 0, false, Some(why.clone())));
        // the reason first, the card later; then taken out, and an empty one put in
        let with_card = (FilesState::Ready, 1, 2, true, Some(why.clone()));
        let _ = r.news();
        r.card(Some(&card), 0);
        assert_eq!(listed(&r), with_card);
        assert!(r.news().is_some(), "told");
        r.card(None, 0);
        assert_eq!(listed(&r), (FilesState::Failed, 0, 0, false, Some(why.clone())));
        r.card(Some(&empty), 0);
        assert_eq!(listed(&r), (FilesState::Ready, 0, 1, true, Some(why.clone())));

        // the card first, the reason later, and again; then the memory reads
        let mut r = Reader::new("k");
        r.card(Some(&card), 0);
        for _ in 0..2 {
            unread(&mut r);
            assert_eq!(listed(&r), with_card);
            assert!(r.rows()[0].settled, "its file can be saved");
        }
        r.flash(at_rest(), phone.clone());
        let places: Vec<Place> = r.rows().iter().map(|r| r.place).collect();
        assert_eq!(places, [Place::Gallery, Place::Card]);
        assert_eq!((r.state(), r.error()), (FilesState::Ready, None));

        // a memory that was read, and then can't be
        unread(&mut r);
        if r.error().is_some() {
            assert_eq!(listed(&r), with_card);
            assert_eq!(r.view().memory, None);
        }
        // read again after a restart: held again, and no reason yet
        r.dropped(FilesState::AfterRestart);
        r.card(Some(&card), 0);
        assert_eq!(listed(&r), (FilesState::AfterRestart, 0, 0, false, None));
    }
}
