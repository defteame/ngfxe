// SPDX-License-Identifier: MPL-2.0

//! The lists of a person's in a made Series 60 phone's files, as the listing carries them.

use ngfxe_app_files::{About, Batch, Chosen, Head, Next, Reader};
use ngfxe_app_proto::protocol::{FileGroup, FilesState, PersonalData, PersonalKept, PersonalList, PersonalState};
use ngfxe_fw_media::is_series60;
use ngfxe_media::personal::{Keeper, NoSim};
use ngfxe_testkit::synth::lffs::Drive;
use ngfxe_testkit::synth::{phone, series60, sim, wd2};

const CONTACTS: &str = "System/Data/Contacts.cdb";
const NOT_READ: &str = "This list can't be read from the phone's memory.";

/// The image of a phone whose contacts' file is `file`.
fn image(file: &[u8]) -> Vec<u8> {
    let mut d = Drive::new(8);
    d.file_at(CONTACTS, file);
    d.list();
    wd2::phone(&wd2::core(7), &[], &d.bytes)
}

fn whole(running: bool) -> Head {
    Head {
        whole: true,
        followed: true,
        running,
        ..Head::default()
    }
}

fn contacts(r: &Reader) -> PersonalKept {
    let lists = r.view().personal;
    lists
        .into_iter()
        .find(|k| k.row.list == PersonalList::Contacts)
        .unwrap()
}

fn names(r: &Reader) -> Vec<String> {
    let found = contacts(r).found.unwrap().found.contacts.unwrap();
    found.into_iter().map(|c| c.name).collect()
}

const ANNA: series60::Fields<'_> = &[("First name", "Anna"), ("Mobile", "5550123")];
const BOB: series60::Fields<'_> = &[("First name", "Bob"), ("Mobile", "5550177")];

#[test]
fn a_phone_s_contacts_come_with_its_files() {
    for running in [false, true] {
        let mut r = Reader::new("k");
        r.flash(whole(running), image(&series60::contacts(&[ANNA, BOB])));
        let kept = contacts(&r);
        assert_eq!(
            (kept.row.state, kept.row.done, kept.row.total),
            (PersonalState::Ready, 2, 2)
        );
        let found = kept.found.as_ref().unwrap();
        // of its SIM card nothing was said yet, which is told
        assert_eq!((found.no_sim, found.lost), (Some(NoSim::Unread), 0));
        assert_eq!(names(&r), ["Anna", "Bob"]);
        assert!(!format!("{kept:?}").contains("Anna"), "no name in a log");
        // what it was is not another phone's
        r.dropped(FilesState::AfterRestart);
        assert!(r.view().personal.is_empty());
    }
}

#[test]
fn a_list_that_does_not_read_says_so_and_a_running_phone_s_stays() {
    let mut r = Reader::new("k");
    r.flash(whole(false), image(b"no database"));
    let kept = contacts(&r);
    assert_eq!(
        (kept.row.state, kept.row.why.as_deref()),
        (PersonalState::Failed, Some(NOT_READ))
    );
    assert!(kept.found.is_none() && r.view().state == FilesState::Ready);
    // the phone runs, and is writing the file as it is read
    r.flash(whole(true), image(&series60::contacts(&[ANNA])));
    r.flash(whole(true), image(b"half a database"));
    assert_eq!(names(&r), ["Anna"]);
    r.flash(whole(true), image(&series60::contacts(&[ANNA, BOB])));
    assert_eq!(names(&r), ["Anna", "Bob"]);
}

#[test]
fn its_calls_come_too_with_no_word_of_the_sim_card() {
    let mut d = Drive::new(8);
    let log = series60::calls(&[(1, "5550123", "Anna", 0), (3, "5550177", "", 9)]);
    d.file_at("System/Data/Logdbu.dat", &log);
    d.list();
    let mut r = Reader::new("k");
    r.flash(whole(true), wd2::phone(&wd2::core(7), &[], &d.bytes));
    let lists = r.view().personal;
    let calls = lists.iter().find(|k| k.row.list == PersonalList::Calls).unwrap();
    assert_eq!((calls.row.state, calls.row.total), (PersonalState::Ready, 2));
    let found = calls.found.as_ref().unwrap();
    assert_eq!((found.no_sim, found.lost), (None, 0));
    let numbers: Vec<&str> = found.found.calls.iter().flatten().map(|c| c.number.as_str()).collect();
    assert_eq!(numbers, ["5550177", "5550123"]);
    // a phone without the file of its contacts has none yet
    assert_eq!(contacts(&r).found.unwrap().found.contacts, Some(vec![]));
}

/// Its multimedia messages are shown as those of a phone that keeps them whole, each part a file of its own; one that does
/// not read is counted with the texts.
#[test]
fn its_multimedia_messages_are_there_with_their_parts() {
    use ngfxe_app_proto::protocol::FileMark;
    let layout = b"<smil><body><par><img src=\"sea.gif\"/><text src=\"words.txt\"/></par></body></smil>";
    let came = series60::Multimedia {
        folder: series60::INBOX,
        from: "5550100",
        to: &[],
        cc: &[],
        subject: "The sea",
        sent: 1_102_500_000,
        seconds: 60,
        parts: &[
            ("words.txt", "text/plain", "", 106, b"It is green."),
            ("mms.smil", "application/smil", "", 106, layout),
            ("sea.gif", "image/gif", "", 0, b"GIF89a\x01\0\x01\0\0\0\0;"),
        ],
    };
    let gone = series60::Multimedia {
        parts: &[("gone.txt", "text/plain", "", 106, b"")],
        ..came
    };
    let image = |head| {
        let mut d = Drive::new(8);
        for (path, file) in series60::mailbox(&[], 2, &[came, gone]) {
            if !path.ends_with("gone.txt") {
                d.file_at(&path, &file);
            }
        }
        d.list();
        let mut r = Reader::new("k");
        r.flash(head, wd2::phone(&wd2::core(7), &[], &d.bytes));
        r
    };
    let r = image(whole(false));
    let view = r.view();
    let [m] = view.messages.as_slice() else {
        panic!("{} messages", view.messages.len())
    };
    assert_eq!(
        (m.from.as_deref(), m.subject.as_deref()),
        (Some("5550100"), Some("The sea"))
    );
    assert_eq!((m.folder.as_str(), m.at), ("Inbox", Some(1_102_500_000_000)));
    // in the order of its layout, which is last
    let parts: Vec<(Option<&str>, Option<&str>)> = m
        .parts
        .iter()
        .map(|p| (p.view.name.as_deref(), p.text.as_deref()))
        .collect();
    assert_eq!(
        parts,
        [
            (Some("sea.gif"), None),
            (Some("words.txt"), Some("It is green.")),
            (Some("mms.smil"), None),
        ]
    );
    assert_eq!(m.size, m.parts.iter().map(|p| p.view.size).sum::<u64>());
    let held = r.held(&m.parts[1].view.id).unwrap();
    assert_eq!((&held.data[..], held.settled), (&b"It is green."[..], true));
    // no file of the system's is among the person's
    assert!(view.files.is_empty() && m.marks.is_empty());
    let texts = view
        .personal
        .iter()
        .find(|k| k.row.list == PersonalList::Messages)
        .unwrap();
    assert_eq!(
        texts
            .found
            .as_ref()
            .map(|f| (f.lost, f.found.messages.as_ref().map(Vec::len))),
        Some((1, Some(0)))
    );
    // a running phone's whose flash changed there a moment ago
    let writing = Head {
        changed: (0..0x400).map(|b| (b, 1)).collect(),
        guest_us: 2,
        ..whole(true)
    };
    assert_eq!(image(writing).view().messages[0].marks, [FileMark::BeingWritten]);
}

/// What an export of the multimedia messages of `r` writes, and whether it is still waited for.
fn multimedia_exported(r: &Reader) -> (Vec<String>, bool) {
    let chosen = Chosen {
        groups: vec![FileGroup::Messages],
        prebuilt: false,
        drives: false,
        personal: None,
    };
    let mut b = Batch::export(r, "k", &chosen, &About::default());
    let mut files = Vec::new();
    loop {
        match b.next(r) {
            Next::File(i, _) => files.push(i.path),
            Next::Made(_) => {}
            Next::Waiting => return (files, true),
            Next::Done => return (files, false),
        }
    }
}

/// A running phone's multimedia message waits as a file does, seven seconds of the phone's own time, and for all the files
/// it is in: one of them that still grows holds it back.
#[test]
fn a_running_phone_s_multimedia_message_waits_as_a_file_does() {
    use ngfxe_app_proto::protocol::FileMark;
    const S: u64 = 1_000_000;
    // the phone as it is at `at`, its memory last seen to change at `changed`, with so much of the message's picture
    let at = |r: &mut Reader, at: u64, changed: u64, picture: &[u8]| {
        let came = series60::Multimedia {
            folder: series60::INBOX,
            from: "5550100",
            to: &[],
            cc: &[],
            subject: "The sea",
            sent: 1_102_500_000,
            seconds: 60,
            parts: &[("sea.gif", "image/gif", "", 0, picture)],
        };
        let mut d = Drive::new(8);
        for (path, file) in series60::mailbox(&[], 2, &[came]) {
            d.file_at(&path, &file);
        }
        d.list();
        let head = Head {
            guest_us: at * S,
            changed: (0..0x400).map(|b| (b, changed * S)).collect(),
            ..whole(true)
        };
        r.flash(head, wd2::phone(&wd2::core(7), &[], &d.bytes));
        r.view().messages[0].marks == [FileMark::BeingWritten]
    };
    let whole_picture = b"GIF89a\x01\0\x01\0\0\0\0;";
    let path = |name: &str| format!("Messages/Multimedia/2004-12-08 1/{name}");
    let all = [path("message.txt"), path("sea.gif")];

    let mut r = Reader::new("k");
    assert!(at(&mut r, 200, 200, whole_picture));
    assert_eq!(multimedia_exported(&r), (Vec::new(), true));
    assert!(at(&mut r, 206, 200, whole_picture));
    assert!(!at(&mut r, 207, 200, whole_picture));
    assert_eq!(multimedia_exported(&r), (all.to_vec(), false));

    // the phone goes on writing beside it: the message is taken once its own files are as they were that long
    let mut r = Reader::new("k");
    assert!(at(&mut r, 200, 200, &whole_picture[..6]));
    assert!(at(&mut r, 206, 206, whole_picture));
    assert!(at(&mut r, 212, 212, whole_picture));
    assert_eq!(multimedia_exported(&r), (Vec::new(), true));
    assert!(!at(&mut r, 213, 213, whole_picture));
    assert_eq!(multimedia_exported(&r), (all.to_vec(), false));
}

/// Of two messages saved together, one still being written, the save has the other whole and names the one it missed: their
/// files have the same names. In an export nothing was asked for by its id.
#[test]
fn a_save_of_two_messages_names_the_one_it_missed() {
    const S: u64 = 1_000_000;
    let message = |subject: &'static str, seconds: i64| series60::Multimedia {
        folder: series60::INBOX,
        from: "5550100",
        to: &[],
        cc: &[],
        subject,
        sent: 1_102_500_000 + u32::try_from(seconds).unwrap(),
        seconds,
        parts: &[("words.txt", "text/plain", "", 106, b"It is green.")],
    };
    let mut r = Reader::new("k");
    let mut at = |at: u64, all: &[series60::Multimedia<'_>]| {
        let mut d = Drive::new(8);
        for (path, file) in series60::mailbox(&[], 2, all) {
            d.file_at(&path, &file);
        }
        d.list();
        let head = Head {
            guest_us: at * S,
            changed: (0..0x400).map(|b| (b, at * S)).collect(),
            ..whole(true)
        };
        r.flash(head, wd2::phone(&wd2::core(7), &[], &d.bytes));
    };
    at(200, &[message("First", 60)]);
    at(205, &[message("First", 60), message("Second", 65)]);
    at(208, &[message("First", 60), message("Second", 65)]);
    let view = r.view();
    let ids: Vec<String> = view.messages.iter().map(|m| m.id.clone()).collect();
    let subjects: Vec<_> = view.messages.iter().map(|m| m.subject.as_deref()).collect();
    assert_eq!(subjects, [Some("First"), Some("Second")]);
    let done = |mut b: Batch| {
        loop {
            match b.next(&r) {
                Next::Waiting => b.give_up(&r),
                Next::Done => return b.saved("x", None, false),
                _ => {}
            }
        }
    };
    let s = done(Batch::save(&r, "k", &ids, None, &About::default()));
    let left: Vec<&str> = s.left_out.iter().map(|l| l.name.as_str()).collect();
    assert_eq!((s.files, left), (2, vec!["message.txt", "words.txt"]));
    assert_eq!(s.missed, [ids[1].clone()]);
    // a part alone is asked for by its own id
    let part = [view.messages[1].parts[0].view.id.clone()];
    let s = done(Batch::save(&r, "k", &part, None, &About::default()));
    assert_eq!((s.files, s.missed), (0, part.to_vec()));
    let chosen = Chosen {
        groups: vec![FileGroup::Messages],
        ..Chosen::default()
    };
    let s = done(Batch::export(&r, "k", &chosen, &About::default()));
    assert_eq!((s.files, s.left_out.len(), s.missed.len()), (2, 2, 0));
}

/// The calendar's entries, the to-do list and the notes are one list, as the phones read over their cable have them.
#[test]
fn its_calendar_its_to_do_list_and_its_notes_come_as_one() {
    use series60::{Is, NEW_YEAR, Planned};
    let entries = [
        Planned::new(Is::Meeting([NEW_YEAR, 600, NEW_YEAR, 660]), "Boat"),
        Planned::new(Is::Todo(NEW_YEAR + 4, 1, None), "Buy bread"),
        Planned::new(Is::Todo(NEW_YEAR + 4, 9, None), "Of no priority there is"),
    ];
    let mut d = Drive::new(8);
    d.file_at("System/Data/Calendar", &series60::calendar(&[&entries]));
    d.file_at("System/Data/Notepad.dat", &series60::notes(&["Under the stone"]));
    d.list();
    let mut r = Reader::new("k");
    r.flash(whole(false), wd2::phone(&wd2::core(7), &[], &d.bytes));
    let lists = r.view().personal;
    let kept = lists.iter().find(|k| k.row.list == PersonalList::Calendar).unwrap();
    assert_eq!((kept.row.state, kept.row.total), (PersonalState::Ready, 3));
    let found = kept.found.as_ref().unwrap();
    // the SIM card keeps none of it
    assert_eq!((found.no_sim, found.lost), (None, 1));
    let c = found.found.calendar.as_ref().unwrap();
    assert_eq!(c.events[0].text, "Boat");
    assert_eq!((c.todos.len(), c.todos[0].text.as_str()), (1, "Buy bread"));
    assert_eq!(c.notes[0].text, "Under the stone");
}

#[test]
fn its_texts_come_too_the_newest_first() {
    let mail = |from, words, seconds| series60::Mail {
        folder: series60::INBOX,
        with: series60::With::From(from),
        words: Some(words),
        seconds,
        unread: false,
    };
    let mut d = Drive::new(8);
    for (path, file) in series60::mail(&[mail("5550123", "Hello", 0), mail("5550177", "There", 9)], 2) {
        d.file_at(&path, &file);
    }
    d.list();
    let mut r = Reader::new("k");
    r.flash(whole(false), wd2::phone(&wd2::core(7), &[], &d.bytes));
    let lists = r.view().personal;
    let texts = lists.iter().find(|k| k.row.list == PersonalList::Messages).unwrap();
    assert_eq!((texts.row.state, texts.row.total), (PersonalState::Ready, 2));
    let found = texts.found.as_ref().unwrap();
    assert_eq!((found.no_sim, found.lost), (Some(NoSim::Unread), 0));
    let words: Vec<&str> = found.found.messages.iter().flatten().map(|m| m.text.as_str()).collect();
    assert_eq!(words, ["There", "Hello"]);
    assert!(!format!("{texts:?}").contains("Hello"), "no words in a log");
}

/// A picture message that came late in the evening is that day's in the list and in what is saved of it, on a phone east of
/// universal time.
#[test]
fn a_picture_message_has_the_phone_s_time_when_it_is_saved_too() {
    let picture = series60::Mail {
        folder: series60::INBOX,
        with: series60::With::From("5550177"),
        words: None,
        seconds: 14 * 3600 + 1800,
        unread: false,
    };
    let mut d = Drive::new(8);
    for (path, file) in series60::mail(&[picture], 2) {
        d.file_at(&path, &file);
    }
    d.file_at("System/Bootdata/LocaleData.D01", &series60::locale(120, false));
    d.list();
    let mut r = Reader::new("k");
    r.flash(whole(false), wd2::phone(&wd2::core(7), &[], &d.bytes));
    let lists = r.view().personal;
    let texts = lists.iter().find(|k| k.row.list == PersonalList::Messages).unwrap();
    let found = texts.found.as_ref().unwrap();
    let time = found.found.messages.as_ref().unwrap()[0].time.unwrap();
    assert_eq!(time.spaced(), "2004-01-01 23:30:00");
    let data = PersonalData {
        found: found.found.clone(),
        ..PersonalData::default()
    };
    let mut b = Batch::save(&r, "k", &[], Some(&data), &About::default());
    let mut table = None;
    while let Next::Made(f) = b.next(&r) {
        if f.path.ends_with("Messages.csv") {
            table = Some(String::from_utf8(f.bytes).unwrap());
        }
    }
    let table = table.unwrap();
    assert!(table.contains("2004-01-01 23:30:00"), "{table}");
}

/// The contacts and the texts on the SIM card come after the phone's own, whenever the card's file comes, and go with it.
#[test]
fn what_is_on_the_sim_card_joins_the_phone_s_lists() {
    let card = sim::card(
        &[sim::contact("Cy Card", "5550199")],
        &[
            sim::came("5550188", "On the card", true),
            sim::came("5550188", "", false),
        ],
    );
    let mut r = Reader::new("k");
    r.sim(Some(&card));
    r.flash(whole(true), image(&series60::contacts(&[ANNA])));
    let kept = contacts(&r);
    assert_eq!((kept.row.done, kept.row.total), (2, 2));
    let found = kept.found.unwrap();
    assert_eq!((found.no_sim, found.lost), (None, 0));
    let both: Vec<_> = found.found.contacts.unwrap();
    let both: Vec<_> = both.iter().map(|c| (c.keeper, c.name.as_str(), c.location)).collect();
    assert_eq!(both, [(Keeper::Phone, "Anna", 1), (Keeper::Sim, "Cy Card", 1)]);
    let lists = r.view().personal;
    let found = |list| {
        lists
            .iter()
            .find(|k| k.row.list == list)
            .unwrap()
            .found
            .as_ref()
            .unwrap()
    };
    let texts = found(PersonalList::Messages).found.messages.as_ref().unwrap();
    assert_eq!(texts.len(), 2);
    assert_eq!((texts[0].keeper, texts[0].unread), (Keeper::Sim, true));
    assert_eq!(
        (texts[0].folder.as_str(), texts[0].text.as_str()),
        ("SIM messages", "On the card")
    );
    assert_eq!(found(PersonalList::Calls).no_sim, None);
    // taken out while the phone runs, then a file that holds no card
    assert!(r.news().is_some());
    r.sim(Some(&card));
    assert!(r.news().is_none(), "the same card is no news");
    for (file, why) in [(None, NoSim::Out), (Some(&card[..9]), NoSim::Unread)] {
        r.sim(file);
        let kept = r.news().unwrap().personal.remove(0);
        let found = kept.found.unwrap();
        assert_eq!((kept.row.total, found.no_sim), (1, Some(why)));
    }
}

/// A message on the card that is cut short is left out and counted.
#[test]
fn what_does_not_read_on_the_sim_card_is_counted() {
    let mut text = sim::came("5550188", "On the card", false);
    text[7] = 2;
    let mut r = Reader::new("k");
    r.flash(whole(false), image(&series60::contacts(&[ANNA])));
    r.sim(Some(&sim::card(&[], &[text, sim::came("5550188", "Whole", false)])));
    let lists = r.view().personal;
    let texts = lists.iter().find(|k| k.row.list == PersonalList::Messages).unwrap();
    let found = texts.found.as_ref().unwrap();
    assert_eq!((texts.row.total, found.lost, found.no_sim), (1, 1, None));
    assert_eq!(contacts(&r).found.unwrap().lost, 0);
}

/// Where the listing failed there is no list for the card to join: the failure is not told again.
#[test]
fn a_sim_card_is_no_news_after_a_listing_that_failed() {
    let card = sim::card(&[sim::contact("Cy Card", "5550199")], &[]);
    let mut r = Reader::new("k");
    r.failed("The storage did not answer.");
    assert!(r.news().is_some());
    r.sim(Some(&card));
    assert!(r.news().is_none(), "the failure was told");
    r.flash(whole(false), image(&series60::contacts(&[ANNA])));
    assert_eq!(names(&r), ["Anna", "Cy Card"]);
}

#[test]
fn another_kind_of_phone_has_none_in_its_files() {
    let die = phone::phone(&phone::PhoneSpec::default()).die;
    assert!(!is_series60(&die));
    let mut r = Reader::new("k");
    r.flash(whole(false), die);
    assert!(r.view().state == FilesState::Ready && r.view().personal.is_empty());
}
