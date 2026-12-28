// SPDX-License-Identifier: MPL-2.0

//! What a save and an export take, the names they give, and what is said of it.

mod support;

use std::collections::BTreeSet;

use ngfxe_app_files::card::{Given, SECTORS_32_MB, new_card};
use ngfxe_app_files::reader::{Head, MadeFrom, QUIET_US, Reader};
use ngfxe_app_files::{About, Batch, Chosen, Next, PhoneTime};
use ngfxe_app_proto::protocol::{FileGroup, FilesState, PersonalData, PersonalList};
use ngfxe_media::personal::{Calendar, Call, CallList, Contact, NoSim, Note, Number, Personal, TextMessage};
use support::{File, block_of_page, die, file, gif, jar, jpeg, mms};

const ALL: [FileGroup; 8] = [
    FileGroup::Photos,
    FileGroup::Pictures,
    FileGroup::Sounds,
    FileGroup::Music,
    FileGroup::Apps,
    FileGroup::Themes,
    FileGroup::Messages,
    FileGroup::Other,
];

fn about() -> About {
    About {
        name: "My 6220".into(),
        model: "Nokia 6220 (RH-20)".into(),
        firmware: "V 06.34".into(),
        today: "2026-12-07".into(),
    }
}

fn read(files: &[File]) -> Reader {
    let mut r = Reader::new("k");
    r.flash(
        Head {
            whole: true,
            followed: true,
            ..Head::default()
        },
        die(files),
    );
    r
}

/// An export of the kinds `groups` of `r`, and of its drives where it has any.
fn export(r: &Reader, groups: &[FileGroup], prebuilt: bool, personal: Option<&PersonalData>) -> Batch {
    let chosen = Chosen {
        groups: groups.to_vec(),
        prebuilt,
        drives: true,
        personal: personal.cloned().map(Box::new),
    };
    Batch::export(r, "k", &chosen, &about())
}

/// The ids of the files `names`, in that order.
fn ids(r: &Reader, names: &[&str]) -> Vec<String> {
    let id = |n: &&str| r.rows().iter().find(|r| r.entry.name == **n).map(|r| r.id.clone());
    names.iter().map(|n| id(n).expect("a file of that name")).collect()
}

/// Every file the batch gives now, by path, and what it ended in.
fn take(b: &mut Batch, r: &Reader) -> (Vec<(String, Vec<u8>)>, &'static str) {
    let mut out = Vec::new();
    loop {
        match b.next(r) {
            Next::File(i, d) => out.push((i.path, d.to_vec())),
            Next::Made(f) => out.push((f.path, f.bytes)),
            Next::Waiting => return (out, "waiting"),
            Next::Done => return (out, "done"),
        }
    }
}

fn paths(files: &[(String, Vec<u8>)]) -> Vec<&str> {
    files.iter().map(|(p, _)| p.as_str()).collect()
}

#[test]
fn one_file_goes_by_its_own_name_and_several_by_names_free_of_each_other() {
    let r = read(&[
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Graphics", "IMAGE001.JPG", 0x20001, &jpeg(2)),
        file("Gallery/Graphics", "con .jpg", 0x20001, &jpeg(3)),
        file("Gallery/Graphics", "COM\u{B9}.jpg", 0x20001, &jpeg(4)),
        file("Gallery/Graphics", "a\u{202E}gpj.exe", 0x20001, &jpeg(5)),
    ]);
    let all = ids(
        &r,
        &[
            "Image001.jpg",
            "IMAGE001.JPG",
            "con .jpg",
            "COM\u{B9}.jpg",
            "a\u{202E}gpj.exe",
        ],
    );
    let mut b = Batch::save(&r, "k", &all[..1], None, &about());
    assert_eq!((b.name.as_str(), b.of()), ("Image001.jpg", 1));
    assert_eq!(b.only().map(|i| i.path.as_str()), Some("Image001.jpg"));
    let (got, end) = take(&mut b, &r);
    assert_eq!((got.len(), end), (1, "done"));
    assert_eq!(got[0].1, jpeg(1));

    let mut b = Batch::save(&r, "k", &all, None, &about());
    assert_eq!(b.name, "6220 photos and videos 2026-12-07");
    assert!(b.only().is_none());
    let (got, _) = take(&mut b, &r);
    let names = paths(&got);
    assert_eq!(names.len(), 5);
    assert_eq!(names[0], "Image001.jpg");
    assert_eq!(names[1], "IMAGE001 (2).JPG");
    for n in &names {
        assert!(!ngfxe_media::names::reserved(n), "{n}");
        assert!(n.to_lowercase().ends_with(".jpg"), "{n}");
    }
    let s = b.saved("x.zip", None, false);
    assert_eq!((s.files, s.bytes, s.left_out.len()), (5, 5 * jpeg(1).len() as u64, 0));
}

#[test]
fn a_message_goes_into_a_folder_of_its_own_by_its_day() {
    let t = 1_790_000_000;
    let r = read(&[
        file("Messages/INBOX", "19+15550100", 1, &mms("Sunrise", t)),
        file("Messages/INBOX", "1A+15550100", 1, &mms("Again", t + 60)),
    ]);
    let ids: Vec<String> = r.messages().iter().map(|m| m.row.id.clone()).collect();
    let mut b = Batch::save(&r, "k", &ids[1..], None, &about());
    assert_eq!((b.name.as_str(), b.of()), ("6220 messages 2026-12-07", 5));
    assert!(b.only().is_none());
    let (got, end) = take(&mut b, &r);
    assert_eq!(end, "done");
    assert_eq!(
        paths(&got),
        [
            "Message 2026-09-21 2/message.txt",
            "Message 2026-09-21 2/sun.gif",
            "Message 2026-09-21 2/words.txt",
            "Message 2026-09-21 2/Picture 3.jpg",
            "Message 2026-09-21 2/layout.smil",
        ]
    );
    assert_eq!(
        String::from_utf8_lossy(&got[0].1),
        "From: +15550100\r\nTo: +15550199\r\nDate: 2026-09-21 14:14:20 UTC\r\nSubject: Again\r\nFolder: Inbox\r\n"
    );
    // a part alone is a file by its own name
    let part = r.messages()[0].parts[0].id.clone();
    let mut b = Batch::save(&r, "k", &[part], None, &about());
    assert_eq!(b.name, "sun.gif");
    let (got, _) = take(&mut b, &r);
    assert_eq!(got, [("sun.gif".to_owned(), gif())]);
    // an export has them all, and its README says whose names it holds; without them it says how many there are
    let mut b = export(&r, &ALL, true, None);
    let (got, _) = take(&mut b, &r);
    assert_eq!(got[1].0, "Messages/Multimedia/2026-09-21 1/sun.gif");
    let readme = String::from_utf8_lossy(&got.last().expect("a README").1).into_owned();
    assert!(
        readme.contains("This holds other people's names and numbers."),
        "{readme}"
    );
    assert!(
        readme.contains("  Messages/ - the phone's multimedia messages, each in its own folder: 10 files, "),
        "{readme}"
    );
    assert!(!readme.contains("+1555"), "{readme}");
    let mut b = export(&r, &[FileGroup::Photos], true, None);
    let (got, _) = take(&mut b, &r);
    let readme = String::from_utf8_lossy(&got[0].1).into_owned();
    assert!(readme.contains("  Multimedia messages: 2, not chosen."), "{readme}");
    assert!(!readme.contains("other people"), "{readme}");
}

/// A delivery report is saved as any message of the phone: its facts, and its file as the phone has it.
#[test]
fn a_delivery_report_is_saved_as_the_phone_keeps_it() {
    use ngfxe_media::mms::{delivery, status};
    let kept = delivery("m1@mmsc", "+15550100", 1_790_000_000, status::RETRIEVED);
    let r = read(&[file("Messages/INBOX", "19", 1, &kept)]);
    let ids = [r.messages()[0].row.id.clone()];
    let facts = b"To: +15550100\r\nDate: 2026-09-21 14:13:20 UTC\r\nFolder: Inbox\r\n";
    let (got, end) = take(&mut Batch::save(&r, "k", &ids, None, &about()), &r);
    assert_eq!(end, "done");
    assert_eq!(
        got,
        [
            ("Message 2026-09-21 1/message.txt".to_owned(), facts.to_vec()),
            ("Message 2026-09-21 1/Message.mms".to_owned(), kept),
        ]
    );
}

#[test]
fn an_export_keeps_the_phones_folders_and_says_what_is_not_in_it() {
    let jad = b"MIDlet-Name: Snake EX\r\nMIDlet-Version: 1.0\r\nMIDlet-Vendor: N\r\nMIDlet-Jar-URL: s.jar\r\nMIDlet-Jar-Size: 9\r\n";
    let r = read(&[
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Graphics", "Dot.gif", 0x20005, &gif()),
        file("java/games/sn_en_de", "sn.jad", 0x10005, jad),
        file("PBookImg", "face.jpg", 0x20001, &jpeg(2)),
    ]);
    let mut b = export(&r, &ALL, true, None);
    assert_eq!(b.name, "6220 export 2026-12-07");
    let (got, end) = take(&mut b, &r);
    assert_eq!(end, "done");
    assert_eq!(
        paths(&got),
        [
            "Gallery/Graphics/Dot.gif",
            "Gallery/Images/Image001.jpg",
            "Other files/PBookImg/face.jpg",
            "Apps and games/Snake EX/sn.jad",
            "README.txt",
        ]
    );
    let readme = String::from_utf8(got[4].1.clone()).expect("text");
    for words in [
        "Nokia 6220 (RH-20), firmware V 06.34",
        "The files of \"My 6220\", taken 2026-12-07.",
        "Gallery/ - the phone's Gallery, in the phone's own folders: 2 files",
        "Contacts, text messages, calendar, to-do list, notes and calls: not included.",
        "voice tags",
    ] {
        assert!(readme.contains(words), "{words}\n{readme}");
    }
    assert!(!readme.contains("other people"), "{readme}");

    // some kinds only, without what came with the phone
    let mut r = r;
    r.prebuilt_of(
        &die(&[file("Gallery/Graphics", "Dot.gif", 0x20005, &gif())]),
        MadeFrom::Factory,
    )
    .expect("the image's files");
    let mut b = export(&r, &[FileGroup::Photos, FileGroup::Pictures], false, None);
    let (got, _) = take(&mut b, &r);
    assert_eq!(
        paths(&got),
        [
            "Gallery/Images/Image001.jpg",
            "Other files/PBookImg/face.jpg",
            "README.txt"
        ]
    );
    let readme = String::from_utf8(got[2].1.clone()).expect("text");
    assert!(readme.contains("Apps and games: 1 file, not chosen."), "{readme}");
    assert!(
        readme.contains("Pre-built content: 1 file that came with the phone, not chosen."),
        "{readme}"
    );
}

/// A list of personal data saved by itself, or a conversation with its multimedia messages: in the forms a computer opens,
/// without a README, the contacts beside messages there for the names alone; a list that is one file is that file.
#[test]
fn a_save_holds_the_personal_data_given_beside_its_files() {
    let ada = Contact {
        name: "Ada Example".into(),
        numbers: vec![Number {
            number: "+15550100".into(),
            ..Number::default()
        }],
        ..Contact::default()
    };
    let text = TextMessage {
        number: "+15550100".into(),
        text: "I'm late.".into(),
        ..TextMessage::default()
    };
    let data = |found: Personal| PersonalData {
        found,
        ..PersonalData::default()
    };
    let contacts = || Some(vec![ada.clone()]);
    let r = read(&[file("Messages/INBOX", "19+15550100", 1, &mms("Sunrise", 1_790_000_000))]);

    let all = data(Personal {
        contacts: contacts(),
        ..Personal::default()
    });
    let mut b = Batch::save(&r, "k", &[], Some(&all), &about());
    assert_eq!((b.name.as_str(), b.of()), ("6220 contacts 2026-12-07", 2));
    let (got, end) = take(&mut b, &r);
    assert_eq!((paths(&got), end), (vec!["Contacts.vcf", "Contacts.csv"], "done"));

    let talk = data(Personal {
        contacts: contacts(),
        messages: Some(vec![text]),
        ..Personal::default()
    });
    let ids = [r.messages()[0].row.id.clone()];
    let mut b = Batch::save(&r, "k", &ids, Some(&talk), &about());
    assert_eq!((b.name.as_str(), b.of()), ("6220 messages 2026-12-07", 7));
    let (got, _) = take(&mut b, &r);
    assert_eq!(
        paths(&got)[..3],
        [
            "Messages/Conversations.html",
            "Messages/Messages.csv",
            "Message 2026-09-21 1/message.txt"
        ]
    );
    let page = String::from_utf8_lossy(&got[0].1).into_owned();
    assert!(page.contains("Ada Example"), "{page}");

    let calls = data(Personal {
        calls: Some(vec![Call {
            list: CallList::Missed,
            location: 1,
            number: "+15550100".into(),
            name: String::new(),
            time: None,
        }]),
        contacts: contacts(),
        ..Personal::default()
    });
    let mut b = Batch::save(&r, "k", &[], Some(&calls), &about());
    assert_eq!(b.only().map(|i| i.path.as_str()), Some("Calls.csv"));
    let (got, _) = take(&mut b, &r);
    assert!(String::from_utf8_lossy(&got[0].1).contains("Ada Example"));
}

/// The personal data the page read goes first, in the forms a computer opens, and the README says what it is, whose it
/// is and what is missing of it.
#[test]
fn an_export_holds_the_personal_data_the_page_read() {
    let note = |text: &str| Note {
        location: 1,
        text: text.into(),
    };
    let data = PersonalData {
        found: Personal {
            contacts: Some(vec![Contact {
                name: "Ada Example".into(),
                ..Contact::default()
            }]),
            messages: Some(vec![TextMessage {
                text: "I'm late.".into(),
                template: true,
                prebuilt: true,
                ..TextMessage::default()
            }]),
            calendar: Some(Calendar {
                notes: vec![note("Milk"), note("Eggs")],
                ..Calendar::default()
            }),
            calls: None,
        },
        no_sim: Some(NoSim::Unread),
        lost: 2,
        unread: Vec::new(),
    };
    let r = read(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]);
    let mut b = export(&r, &ALL, false, Some(&data));
    assert_eq!(b.of(), 5);
    let (got, end) = take(&mut b, &r);
    assert_eq!(end, "done");
    assert_eq!(
        paths(&got),
        [
            "Contacts.vcf",
            "Contacts.csv",
            "Notes/Milk.txt",
            "Notes/Eggs.txt",
            "Gallery/Images/Image001.jpg",
            "README.txt",
        ]
    );
    let readme = String::from_utf8(got[5].1.clone()).expect("text");
    for words in [
        "This holds other people's names and numbers.",
        "  Contacts.vcf - the contacts, for an address book\r\n",
        "  Notes/ - the notes, each a text: 2 files\r\n",
        "  Calls: not included.\r\n",
        "  Text messages, calendar and to-do list: the phone has none.\r\n",
        "  Templates that came with the phone: 1, not chosen.\r\n",
        "  What the SIM card keeps: it could not be read.\r\n",
        "  Entries that could not be read: 2.\r\n",
    ] {
        assert!(readme.contains(words), "{words}\n{readme}");
    }
    let bytes: usize = got[..5].iter().map(|(_, d)| d.len()).sum();
    let s = b.saved("x.zip", None, false);
    assert_eq!((s.files, s.bytes), (5, bytes as u64));

    // the templates are named apart from the messages
    let mut with = data.clone();
    for (message, words) in [
        (false, "the templates, to read"),
        (true, "the text messages and the templates, to read"),
    ] {
        let texts = with.found.messages.as_mut().expect("read");
        texts.extend(message.then(TextMessage::default));
        let (got, _) = take(&mut export(&r, &[], true, Some(&with)), &r);
        let readme = String::from_utf8(got.last().expect("the README").1.clone()).expect("text");
        let line = format!("  Messages/Conversations.html - {words}\r\n");
        assert!(
            readme.contains(&line) && !readme.contains("Templates that came"),
            "{readme}"
        );
        assert_eq!(readme.contains("Text messages, calendar"), !message, "{readme}");
    }

    // why what the card keeps is not there
    for (why, words) in [
        (NoSim::Out, "there is no card in the phone"),
        (NoSim::Pin, "its PIN has not been given"),
        (NoSim::NotGiven, "the phone doesn't share it with a computer"),
    ] {
        let short = PersonalData {
            no_sim: Some(why),
            ..data.clone()
        };
        let (got, _) = take(&mut export(&r, &[], false, Some(&short)), &r);
        let readme = String::from_utf8(got.last().expect("the README").1.clone()).expect("text");
        assert!(
            readme.contains(&format!("  What the SIM card keeps: {words}.\r\n")),
            "{readme}"
        );
    }

    // one that could not be written is said, and not counted
    let mut b = export(&r, &[], false, Some(&data));
    let Next::Made(f) = b.next(&r) else {
        panic!("the contacts")
    };
    assert!(!format!("{f:?}").contains("Ada"));
    b.not_made(&f, "the disk is full");
    let s = b.saved("x.zip", None, false);
    assert_eq!((s.files, s.bytes, s.left_out[0].name.as_str()), (0, 0, "Contacts.vcf"));
}

/// A list that could not be read is named so, and that the phone has none only of one that was read whole.
#[test]
fn an_export_says_which_lists_could_not_be_read() {
    let r = read(&[]);
    let said = |data: &PersonalData| {
        let (got, _) = take(&mut export(&r, &[], true, Some(data)), &r);
        let readme = String::from_utf8(got.last().expect("the README").1.clone()).expect("text");
        let (_, absent) = readme.split_once("What is not here\r\n").expect("what is not here");
        absent.lines().take(4).map(|l| l.trim().to_owned()).collect::<Vec<_>>()
    };
    // the contacts failed; an entry of the calendar's is lost, and there is nothing else in it; the phone has no
    // message; the calls were not asked for
    let mut data = PersonalData {
        found: Personal {
            messages: Some(Vec::new()),
            calendar: Some(Calendar::default()),
            ..Personal::default()
        },
        lost: 1,
        unread: vec![PersonalList::Contacts, PersonalList::Calendar],
        ..PersonalData::default()
    };
    assert_eq!(
        said(&data),
        [
            "Calls: not included.",
            "Contacts: could not be read.",
            "Text messages: the phone has none.",
            "Calendar, to-do list and notes: none that could be read.",
        ]
    );
    // a list with entries is in the export, whatever else of it was lost
    data.found.contacts = Some(vec![Contact::default()]);
    assert_eq!(said(&data)[1], "Text messages: the phone has none.");
}

/// A phone without a file system is saved and exported by its lists.
#[test]
fn a_phone_without_files_is_exported_by_its_lists() {
    let data = PersonalData {
        found: Personal {
            contacts: Some(vec![Contact {
                name: "Ada Example".into(),
                ..Contact::default()
            }]),
            ..Personal::default()
        },
        ..PersonalData::default()
    };
    let mut r = Reader::new("k");
    r.dropped(FilesState::Ready);
    let (got, end) = take(&mut Batch::save(&r, "k", &[], Some(&data), &about()), &r);
    assert_eq!((paths(&got), end), (vec!["Contacts.vcf", "Contacts.csv"], "done"));
    let (got, end) = take(&mut export(&r, &ALL, true, Some(&data)), &r);
    assert_eq!(
        (paths(&got), end),
        (vec!["Contacts.vcf", "Contacts.csv", "README.txt"], "done")
    );
}

/// Of a phone whose own memory can't be read an export has its card's files, and the README says why it has no others.
#[test]
fn an_export_of_the_card_s_files_alone_says_why() {
    let now = PhoneTime::new(2004, [6, 1, 12, 0, 0]).unwrap();
    let picture = Given {
        path: "Images/a.gif".to_owned(),
        data: Some(gif()),
        time: None,
    };
    let card = new_card(SECTORS_32_MB, now, &[picture]).unwrap().to_file();
    for (why, said) in [
        ("it is damaged", "The phone's own files: it is damaged.\n"),
        (
            "It is damaged. A start may help.",
            "The phone's own files: It is damaged. A start may help.\n",
        ),
    ] {
        let mut r = Reader::new("k");
        r.card(Some(&card), 0);
        r.failed(why);
        let (got, end) = take(&mut export(&r, &ALL, true, None), &r);
        assert_eq!(
            (paths(&got), end),
            (vec!["Memory card/Images/a.gif", "README.txt"], "done")
        );
        let readme = String::from_utf8(got[1].1.clone()).expect("text").replace("\r\n", "\n");
        assert!(readme.contains(said), "{readme}");
    }
}

#[test]
fn a_jar_from_outside_the_apps_is_not_one_a_computer_runs() {
    let jar = ngfxe_zip::write(
        &[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\n".as_slice())],
        ngfxe_zip::Options {
            method: ngfxe_zip::Method::Stored,
            utf8: false,
        },
        ngfxe_zip::DosTime::EARLIEST,
    )
    .expect("an archive");
    let r = read(&[
        file("Gallery/Received files", "a.jar", 0x0010_0001, &jar),
        file("java/games/a", "a.jar", 0x0010_0001, &jar),
    ]);
    let mut b = export(&r, &ALL, true, None);
    let (got, _) = take(&mut b, &r);
    assert_eq!(
        paths(&got)[..2],
        ["Gallery/Received files/a.zip", "Apps and games/a/a.jar"]
    );
}

#[test]
fn a_file_the_phone_is_writing_is_waited_for_then_taken_or_left_out() {
    let d = die(&[
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Images", "Image002.jpg", 0x20001, &jpeg(2)).on_page(1),
    ]);
    let mut r = Reader::new("k");
    r.flash(
        Head {
            whole: true,
            running: true,
            followed: true,
            guest_us: 1_000_000,
            changed: vec![(block_of_page(1), 1_000_000)],
            ..Head::default()
        },
        d,
    );
    let all = ids(&r, &["Image001.jpg", "Image002.jpg"]);
    let mut b = Batch::save(&r, "k", &[all[1].clone(), all[0].clone()], None, &about());
    let (got, end) = take(&mut b, &r);
    assert_eq!((paths(&got), end), (vec!["Image001.jpg"], "waiting"));
    assert_eq!(b.progress().waiting, ["Image002.jpg"]);
    let mut gave_up = b.clone();
    gave_up.give_up(&r);
    assert_eq!(take(&mut gave_up, &r).1, "done");
    let s = gave_up.saved("x", None, false);
    assert_eq!((s.files, s.left_out[0].name.as_str()), (1, "Image002.jpg"));
    assert_eq!(s.missed, [all[1].clone()]);
    // the phone's time goes on and nothing of it changes
    r.flash(
        Head {
            running: true,
            followed: true,
            guest_us: 1_000_000 + QUIET_US,
            ..Head::default()
        },
        Vec::new(),
    );
    let (got, end) = take(&mut b, &r);
    assert_eq!((got, end), (vec![("Image002.jpg".to_owned(), jpeg(2))], "done"));
    let s = b.saved("x", None, false);
    assert!(s.left_out.is_empty() && s.missed.is_empty());
}

/// A save says which of what it was asked for is not there whole, by its id: two files may have one name.
#[test]
fn a_save_names_what_it_missed_by_its_id() {
    let r = read(&[
        file("Gallery/Images", "One.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Graphics", "One.jpg", 0x20001, &jpeg(2)),
    ]);
    let all: Vec<String> = r.view().files.iter().map(|f| f.view.id.clone()).collect();
    let mut b = Batch::save(
        &r,
        "k",
        &[all[0].clone(), all[1].clone(), "gone".to_owned()],
        None,
        &about(),
    );
    let Next::File(first, _) = b.next(&r) else {
        panic!("a file")
    };
    b.failed(&first, 1, "the disk is full");
    assert_eq!(take(&mut b, &r).1, "done");
    let s = b.saved("x", None, false);
    assert_eq!((s.files, s.left_out.len()), (1, 2));
    assert_eq!(
        s.missed,
        BTreeSet::from([all[0].clone(), "gone".to_owned()])
            .into_iter()
            .collect::<Vec<_>>()
    );
}

/// Each app has a folder by the name the list gives it, from the manifest where the descriptor is no help, and two of one
/// name one each.
#[test]
fn an_export_s_app_folders_are_the_apps_names() {
    let r = read(&[
        file("java/games/bk_en", "bk.jad", 0x1_0005, b"no descriptor"),
        file(
            "java/games/bk_en",
            "bk.jar",
            0x0010_0001,
            &jar("MIDlet-Name: Back\nMIDlet-1: B, , a.M\n"),
        ),
        file("java/games/bk_en", "rms", 1, b"midp-rms\0\x01"),
        file("java/games/bk_old", "bk.jar", 0x0010_0001, &jar("MIDlet-Name: back\n")),
        file("java/games/none", "none.jar", 0x0010_0001, b"PK\x03\x04 cut"),
    ]);
    let mut b = export(&r, &[FileGroup::Apps], true, None);
    let (got, _) = take(&mut b, &r);
    let mut at = paths(&got);
    at.sort_unstable();
    assert_eq!(
        at,
        [
            "Apps and games/Back/bk.jar",
            "Apps and games/Back/bk.txt",
            "Apps and games/Back/rms.rms",
            "Apps and games/back (2)/bk.jar",
            "Apps and games/none/none.zip",
            "README.txt",
        ]
    );
    // a save of one goes by its name, and of several each has a folder; a JAR that does not read has no name
    let of = |apps: &[&str]| -> Vec<String> {
        let in_them =
            |r: &&ngfxe_app_files::reader::Row| r.entry.folder.last().is_some_and(|f| apps.contains(&f.as_str()));
        r.rows().iter().filter(in_them).map(|r| r.id.clone()).collect()
    };
    for (apps, name, want) in [
        (&["bk_en"][..], "Back", vec!["bk.jar", "bk.txt", "rms.rms"]),
        (
            &["bk_en", "bk_old"][..],
            "6220 apps and games 2026-12-07",
            vec!["Back/bk.jar", "Back/bk.txt", "Back/rms.rms", "back (2)/bk.jar"],
        ),
        (&["none"][..], "none.zip", vec!["none.zip"]),
    ] {
        let mut b = Batch::save(&r, "k", &of(apps), None, &about());
        assert_eq!(b.name, name);
        let (got, _) = take(&mut b, &r);
        let mut at = paths(&got);
        at.sort_unstable();
        assert_eq!(at, want);
    }
}

/// A phone without drives: an export of every kind has each file *All files* shows, the memory card's under its name, and
/// beside them the multimedia messages alone.
#[test]
fn an_export_has_every_file_of_a_phone_without_drives() {
    let mut r = read(&[
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Tones", "Mine.amr", 0x40006, &support::amr()),
        file(
            "java/games/sn_en_de",
            "sn.jar",
            0x10005,
            &jar("MIDlet-Name: Snake EX\r\n"),
        ),
        file("PBookImg", "face.jpg", 0x20001, &jpeg(2)),
        file("Messages/INBOX", "19", 1, &mms("At the lake", 1_790_000_000)),
    ]);
    let now = PhoneTime::new(2004, [6, 1, 12, 0, 0]).expect("a time");
    let paths = [
        "Music/Song.mp3",
        "Images/Trip/a.gif",
        "b.gif",
        "Notes.txt",
        "Other/Thing.xyz",
    ];
    let given: Vec<Given> = (paths.iter())
        .map(|p| Given {
            path: (*p).to_owned(),
            data: Some(gif()),
            time: None,
        })
        .collect();
    r.card(
        Some(&new_card(SECTORS_32_MB, now, &given).expect("a card").to_file()),
        0,
    );
    let v = r.view();
    assert!(v.drives.is_empty());
    let shown: BTreeSet<String> = v.files.iter().map(|f| f.view.id.clone()).collect();
    assert_eq!(
        v.files.iter().filter(|f| f.folder[0] == "Memory card").count(),
        paths.len()
    );
    let parts: BTreeSet<String> = (r.messages().iter())
        .flat_map(|m| [&m.facts].into_iter().chain(&m.parts))
        .map(|p| p.id.clone())
        .collect();
    let mut b = export(&r, &ALL, true, None);
    let (mut got, mut on_card) = (BTreeSet::new(), 0);
    loop {
        match b.next(&r) {
            Next::File(i, _) => {
                on_card += usize::from(i.path.starts_with("Memory card/"));
                assert!(got.insert(i.id), "once");
            }
            Next::Made(f) => {
                let readme = String::from_utf8(f.bytes).expect("text");
                assert!(!readme.contains("File system"), "{readme}");
            }
            Next::Waiting => panic!("nothing is being written"),
            Next::Done => break,
        }
    }
    assert_eq!(on_card, paths.len());
    assert!(!parts.is_empty() && got.is_superset(&parts));
    assert_eq!(&got - &parts, shown);
}
