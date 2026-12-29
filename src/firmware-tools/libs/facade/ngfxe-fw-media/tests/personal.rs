// SPDX-License-Identifier: MPL-2.0

//! A made Series 60 phone's contacts, calls and text messages, from the files on its C: drive.

use ngfxe_fw_media::{Kept, Media, Refusal};
use ngfxe_media::personal::{Bitmap, Call, CallList, Contact, MessageKind, Number, NumberKind, TextMessage, When};
use ngfxe_testkit::synth::lffs::Drive;
use ngfxe_testkit::synth::phone::PhoneSpec;
use ngfxe_testkit::synth::series60::{self, Mail, With};
use ngfxe_testkit::synth::wd2;

/// The image of a phone whose drive has `files`.
fn phone(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut d = Drive::new(8);
    d.file_at("Nokia/Images/Rose.jpg", b"\xFF\xD8\xFF\xE0");
    for (path, data) in files {
        d.file_at(path, data);
    }
    d.list();
    wd2::phone(&wd2::core(7), &[], &d.bytes)
}

fn contacts(file: &[u8]) -> Result<Kept<Contact>, Refusal> {
    Media::open(&phone(&[("System/Data/Contacts.cdb", file)]))
        .unwrap()
        .contacts()
}

fn calls(file: &[u8]) -> Result<Kept<Call>, Refusal> {
    Media::open(&phone(&[("System/Data/Logdbu.dat", file)]))
        .unwrap()
        .calls()
}

fn messages(files: &[(String, Vec<u8>)]) -> Result<Kept<TextMessage>, Refusal> {
    let files: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
    Media::open(&phone(&files)).unwrap().messages()
}

fn mail<'a>(folder: u32, from: &'a str, words: &'a str, seconds: i64) -> Mail<'a> {
    Mail {
        folder,
        with: With::From(from),
        words: Some(words),
        seconds,
        unread: false,
    }
}

fn number(kind: NumberKind, number: &str) -> Number {
    Number {
        kind,
        number: number.to_owned(),
    }
}

const ANNA: series60::Fields<'_> = &[
    ("First name", "Anna"),
    ("Last name", "Berg"),
    ("Company", "Acme"),
    ("Job title", "Baker"),
    ("Mobile", "+3585550123"),
    ("Telephone", "5550124"),
    ("Tel. (home)", "5550125"),
    ("Fax (home)", "5550126"),
    ("E-mail", "anna@example.com"),
    ("Web address", "example.com/anna"),
    ("City (home)", "Salo"),
    ("Street (home)", "Rose 1"),
    ("Note", "Likes roses\u{2029}and \u{20AC}"),
    ("Ringing tone", "C:\\Nokia\\Sounds\\Digital\\Ann.amr"),
];

#[test]
fn a_contact_has_every_field_the_phone_shows() {
    let kept = contacts(&series60::contacts(&[ANNA, &[("Last name", "\u{417}\u{43E}\u{44F}")]])).unwrap();
    assert_eq!(kept.lost, 0);
    let anna = Contact {
        location: 1,
        name: "Anna Berg".to_owned(),
        numbers: vec![
            number(NumberKind::Mobile, "+3585550123"),
            number(NumberKind::General, "5550124"),
            number(NumberKind::Home, "5550125"),
            number(NumberKind::Fax, "5550126"),
        ],
        emails: vec!["anna@example.com".to_owned()],
        addresses: vec!["Rose 1, Salo".to_owned()],
        urls: vec!["example.com/anna".to_owned()],
        notes: vec![
            "Company: Acme".to_owned(),
            "Job title: Baker".to_owned(),
            "Likes roses\nand \u{20AC}".to_owned(),
            "Ringing tone: Ann.amr".to_owned(),
        ],
        ..Contact::default()
    };
    let zoya = Contact {
        location: 2,
        name: "\u{417}\u{43E}\u{44F}".to_owned(),
        ..Contact::default()
    };
    assert_eq!(kept.records, [anna, zoya]);
}

/// A phone whose database says no label calls a company and a job title what a business card does; what is neither is there
/// without one. A name has its title, and what is between its two.
#[test]
fn a_contact_is_whole_where_the_database_has_no_labels() {
    let fields: series60::Fields<'_> = &[
        ("Title", "Dr"),
        ("First name", "Anna"),
        ("Middle name", "Maria"),
        ("Last name", "Berg"),
        ("Company", "Acme"),
        ("Job title", "Baker"),
        ("Ringing tone", "C:\\Sounds\\Ann.amr"),
        ("Tel. (home)=Boat", "5550123"),
    ];
    let kept = contacts(&series60::contacts_unlabelled(&[fields, &[("Company", "Acme")]])).unwrap();
    assert_eq!((kept.records.len(), kept.lost), (2, 0));
    let anna = &kept.records[0];
    assert_eq!(anna.name, "Dr Anna Maria Berg");
    assert_eq!(anna.notes, ["Company: Acme", "Job title: Baker", "Ann.amr"]);
    assert_eq!(anna.numbers, [number(NumberKind::Home, "5550123")]);
    let acme = &kept.records[1];
    assert_eq!(
        (acme.name.as_str(), &acme.notes[..]),
        ("", &["Company: Acme".to_owned()][..])
    );
}

/// A number under a label of the person's own is of the kind it was, a field that is listed by its label has theirs, and a
/// birthday takes nothing else with it.
#[test]
fn a_contact_with_own_labels_and_a_birthday_is_whole() {
    let kept = contacts(&series60::contacts(&[&[
        ("First name", "Anna"),
        ("Tel. (home)=Boat", "5550123"),
        ("Birthday", ""),
        ("Job title=\u{420}\u{43E}\u{43B}\u{44C}", "Baker"),
        ("Note", "Likes roses"),
    ]]))
    .unwrap();
    assert_eq!((kept.records.len(), kept.lost), (1, 0));
    assert_eq!(kept.records[0].numbers, [number(NumberKind::Home, "5550123")]);
    assert_eq!(
        kept.records[0].notes,
        ["\u{420}\u{43E}\u{43B}\u{44C}: Baker", "Likes roses"]
    );
}

/// The numbers of a card that came, or of a synchronisation, say what they are themselves, and are read as those a person
/// typed.
#[test]
fn a_contact_from_a_card_is_whole() {
    let kept = contacts(&series60::contacts(&[
        &[
            ("First name", "Anna"),
            ("Last name", "Berg"),
            ("*Tel. (home)", "5550125"),
            ("Mobile", "+3585550123"),
            ("*Fax (home)=Attic", "5550126"),
            ("E-mail", "anna@example.com"),
        ],
        &[("*Job title", "Baker"), ("*City (home)", "Salo")],
    ]))
    .unwrap();
    assert_eq!((kept.records.len(), kept.lost), (2, 0));
    let anna = &kept.records[0];
    assert_eq!(anna.name, "Anna Berg");
    assert_eq!(
        anna.numbers,
        [
            number(NumberKind::Home, "5550125"),
            number(NumberKind::Mobile, "+3585550123"),
            number(NumberKind::Fax, "5550126"),
        ]
    );
    assert_eq!(anna.emails, ["anna@example.com"]);
    assert_eq!(kept.records[1].notes, ["Job title: Baker"]);
    assert_eq!(kept.records[1].addresses, ["Salo"]);
}

/// A contact's picture is as the phone keeps it, without the zeros it fills it up with; one that is not where the contact
/// says it is costs it nothing else.
#[test]
fn a_contact_has_its_picture() {
    let picture: String = "\u{FF}\u{D8}\u{FF}\u{E0}\0\u{10}JFIF".to_owned() + &"\u{7F}".repeat(900) + "\u{FF}\u{D9}";
    let filled = format!("{picture}\0\0\0");
    let anna = [("First name", "Anna"), ("Picture", &filled), ("Mobile", "5550123")];
    let mut file = series60::contacts(&[&anna]);
    let kept = contacts(&file).unwrap();
    assert_eq!((kept.records.len(), kept.lost), (1, 0));
    let bytes: Vec<u8> = picture.chars().map(|c| c as u8).collect();
    assert_eq!(kept.records[0].picture, bytes);
    assert_eq!(kept.records[0].numbers, [number(NumberKind::Mobile, "5550123")]);
    // its length, before the picture's first bytes
    let at = file.windows(4).position(|w| *w == bytes[..4]).unwrap();
    file[at - 3] ^= 1;
    let kept = contacts(&file).unwrap();
    assert_eq!((kept.records.len(), kept.lost), (1, 0));
    assert!(kept.records[0].picture.is_empty());
    assert_eq!(kept.records[0].name, "Anna");
}

/// Four hundred contacts take the file past its first marks, in many clusters.
#[test]
fn every_contact_is_there() {
    let names: Vec<String> = (0..400).map(|n| format!("Name {n}")).collect();
    let fields: Vec<[(&str, &str); 1]> = names.iter().map(|n| [("First name", n.as_str())]).collect();
    let people: Vec<series60::Fields<'_>> = fields.iter().map(|f| &f[..]).collect();
    let kept = contacts(&series60::contacts(&people)).unwrap();
    assert_eq!(kept.lost, 0);
    assert!(kept.records.iter().map(|c| &c.name).eq(&names));
}

/// A byte of a contact's field changed: it is left out and counted, the others stay.
#[test]
fn a_contact_that_is_not_understood_is_counted() {
    let mut file = series60::contacts(&[ANNA, &[("Mobile", "5550177")], &[("Mobile", "5550188")]]);
    // the field's own kind, which no contact on the phones has
    let field = 0x07C0_0214u32.to_le_bytes();
    let at: Vec<usize> = (0..file.len() - 4).filter(|i| file[*i..*i + 4] == field).collect();
    assert_eq!(at.len(), 3);
    file[at[1] + 5] = 1;
    let kept = contacts(&file).unwrap();
    assert_eq!(kept.lost, 1);
    let left: Vec<u16> = kept.records.iter().map(|c| c.location).collect();
    assert_eq!(left, [1, 3]);
}

/// The log has the messages and the calls of cleared lists too; each list counts its own from its newest, and has a number
/// once.
#[test]
fn the_calls_in_the_phone_s_lists_are_there_the_newest_first() {
    let file = series60::calls(&[
        (2, "5550188", "", 30),
        (3, "5550123", "Berg Anna", 10),
        (0, "5550199", "", 40),
        (2, "+3585550123", "Berg Anna", 60),
        (1, "", "", 50),
        (2, "5550188", "", 5),
    ]);
    let call = |list, location, number: &str, name: &str, second: u8| Call {
        list,
        location,
        number: number.to_owned(),
        name: name.to_owned(),
        time: When::new(2004, 1, 1, 9, second / 60, second % 60),
    };
    let kept = calls(&file).unwrap();
    assert_eq!(kept.lost, 0);
    assert_eq!(
        kept.records,
        [
            call(CallList::Dialled, 1, "+3585550123", "Berg Anna", 60),
            // its number was withheld
            call(CallList::Received, 1, "", "", 50),
            call(CallList::Dialled, 2, "5550188", "", 30),
            call(CallList::Missed, 1, "5550123", "Berg Anna", 10),
        ]
    );
}

#[test]
fn a_call_in_a_list_that_is_not_known_is_counted() {
    let kept = calls(&series60::calls(&[(1, "5550123", "", 0), (4, "5550188", "", 1)])).unwrap();
    assert_eq!((kept.records.len(), kept.lost), (1, 1));
}

#[test]
fn the_texts_that_came_are_there_by_folder_the_newest_first() {
    let long = "A long one. ".repeat(60);
    let files = series60::mail(
        &[
            mail(series60::INBOX, "+3585550123", "Hello \u{20AC}\u{2029}there", 10),
            Mail {
                unread: true,
                ..mail(
                    series60::INBOX,
                    "5550177",
                    "\u{41F}\u{440}\u{438}\u{432}\u{456}\u{442}",
                    20,
                )
            },
            mail(series60::OWN, "INFO", &long, 5),
            Mail {
                words: None,
                ..mail(series60::INBOX, "Service provider", "", 0)
            },
            mail(series60::DELETED, "5550188", "gone", 30),
        ],
        2,
    );
    let kept = messages(&files).unwrap();
    assert_eq!(kept.lost, 0);
    let text = |folder: &str, location, number: &str, text: &str, second| TextMessage {
        folder: folder.to_owned(),
        location,
        kind: MessageKind::Received,
        // their service centre's, two hours on
        time: When::new(2004, 1, 1, 11, 0, second),
        number: number.to_owned(),
        text: text.to_owned(),
        ..TextMessage::default()
    };
    let unread = TextMessage {
        unread: true,
        ..text("Inbox", 1, "5550177", "\u{41F}\u{440}\u{438}\u{432}\u{456}\u{442}", 20)
    };
    let data = TextMessage {
        data: true,
        time: When::new(2004, 1, 1, 9, 0, 0),
        ..text("Inbox", 3, "Service provider", "", 0)
    };
    let hello = text("Inbox", 2, "+3585550123", "Hello \u{20AC}\nthere", 10);
    assert_eq!(kept.records, [unread, hello, data, text("Trips", 1, "INFO", &long, 5)]);
}

/// Whom a text went to is in its file; one to two people is in the conversation with each. Both phones' forms.
#[test]
fn the_texts_the_phone_sends_are_there_with_whom_they_are_to() {
    let to = |folder, to, words, seconds| Mail {
        with: With::To(to),
        ..mail(folder, "", words, seconds)
    };
    for form in [1, 2] {
        let all = [
            to(series60::SENT, &["5550123"][..], "Hello", 1),
            to(series60::SENT, &["5550177", "5550188", "5550177"], "To you both", 2),
            to(series60::DRAFTS, &["5550199"], "Later", 3),
            to(series60::DRAFTS, &[], "Nobody", 4),
        ];
        let kept = messages(&series60::mail(&all, form)).unwrap();
        assert_eq!(kept.lost, 0);
        let said: Vec<_> = kept
            .records
            .iter()
            .map(|m| {
                (
                    m.kind,
                    m.folder.as_str(),
                    m.location,
                    m.number.as_str(),
                    m.text.as_str(),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                (MessageKind::Draft, "Drafts", 1, "", "Nobody"),
                (MessageKind::Draft, "Drafts", 2, "5550199", "Later"),
                (MessageKind::Sent, "Sent", 1, "5550177", "To you both"),
                (MessageKind::Sent, "Sent", 1, "5550188", "To you both"),
                (MessageKind::Sent, "Sent", 2, "5550123", "Hello"),
            ]
        );
    }
}

/// A text whose file is gone, one with a style in its words, and one in a form of its own: each is counted, and the others
/// stay.
#[test]
fn a_text_that_is_not_understood_is_counted() {
    let all: Vec<Mail<'_>> = (0..4).map(|n| mail(series60::INBOX, "5550123", "Words", n)).collect();
    let mut files = series60::mail(&all, 1);
    files[0].1.clear();
    let styled = &mut files[1].1;
    let plain = styled
        .windows(4)
        .position(|w| w == 0x1000_3A1Fu32.to_le_bytes())
        .unwrap();
    styled[plain + 4] = 2;
    let sent = &mut files[2].1;
    let octet = sent.windows(2).rposition(|w| w == [4, 0x81]).unwrap();
    sent[octet] = 0x11;
    let kept = messages(&files).unwrap();
    assert_eq!((kept.records.len(), kept.lost), (1, 3));
    // without the index there is nothing to say what the files are
    files.last_mut().unwrap().1.clear();
    assert_eq!(messages(&files), Err(Refusal::NoList));
}

/// A damaged index may give one entry's bytes under many numbers: no more is read than the file has.
#[test]
fn one_entry_under_many_numbers_is_not_read_for_each() {
    let from = "5550123 ".repeat(1000);
    let texts: Vec<Mail<'_>> = (0..60)
        .map(|n| {
            mail(
                series60::INBOX,
                if n == 0 { from.as_str() } else { "5550177" },
                "See you",
                n,
            )
        })
        .collect();
    let mut files = series60::mail(&texts, 2);
    let k = messages(&files).unwrap();
    assert_eq!((k.records.len(), k.lost), (60, 0));
    // the index is the last file, and the first text's entry its 11th stream, after those of seven folders
    let index = files.last_mut().unwrap();
    index.1 = series60::all_at_one_place(std::mem::take(&mut index.1), 11);
    let k = messages(&files).unwrap();
    assert_eq!((k.records.len(), k.lost), (1, 58));
}

/// A text has no more words than the network carries: one with more, to many people, would take the memory of the page.
#[test]
fn a_text_that_no_network_carries_is_damaged() {
    let words = "word ".repeat(0x1_0000 / 5 + 1);
    let k = messages(&series60::mail(&[mail(series60::INBOX, "5550123", &words, 0)], 2)).unwrap();
    assert_eq!((k.records.len(), k.lost), (0, 1));
}

/// The phone keeps its calls in universal time: what it shows goes by its clock's setting. One whose setting does not read
/// tells no time. A message has its time of day as it was, whatever the setting: a text that came its service centre's, any
/// other the phone's.
#[test]
fn a_time_is_the_one_the_phone_shows() {
    let came = mail(series60::INBOX, "5550123", "Hello", 10);
    let sent = Mail {
        folder: series60::SENT,
        with: With::To(&["5550123"]),
        ..came
    };
    let text = series60::mail(&[came, sent], 1);
    let log = series60::calls(&[(1, "5550123", "", 10)]);
    let at = |clock: &[u8]| {
        let mut files: Vec<(&str, &[u8])> = text.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
        files.extend([
            ("System/Data/Logdbu.dat", &log[..]),
            ("System/Bootdata/LocaleData.D01", clock),
        ]);
        let image = phone(&files);
        let m = Media::open(&image).unwrap();
        let texts = m.messages().unwrap().records;
        assert_eq!(texts[0].time, When::new(2004, 1, 1, 11, 0, 10));
        assert_eq!(texts[1].time, When::new(2004, 1, 1, 9, 0, 10));
        m.calls().unwrap().records[0].time
    };
    let day = |day, hour, minute| When::new(2004, 1, day, hour, minute, 10);
    for (minutes, saving, shown) in [
        (0, false, day(1, 9, 0)),
        (0, true, day(1, 10, 0)),
        (-180, false, day(1, 6, 0)),
        (330, false, day(1, 14, 30)),
        (720, true, day(1, 22, 0)),
        (-660, false, When::new(2003, 12, 31, 22, 0, 10)),
    ] {
        assert_eq!(at(&series60::locale(minutes, saving)), shown, "{minutes} {saving}");
    }
    let mut other = series60::locale(60, false);
    other[0] = 3;
    assert_eq!(at(&other), None);
}

/// A card and a picture that the phone sent, or keeps to send, are data as one that came is: their bytes are no words.
#[test]
fn a_card_and_a_picture_the_phone_sends_are_no_texts() {
    let with = |folder, with, words, seconds| Mail {
        with,
        ..mail(folder, "", words, seconds)
    };
    let card = "BEGIN:VCARD\r\nN:Berg;Anna\r\nEND:VCARD\r\n";
    let picture = "0\0\0\u{2}Hi\u{2}\u{1}\0\0H\u{1C}\u{1}\u{FF}\u{7F}";
    for form in [1, 2] {
        let all = [
            with(series60::SENT, With::Data(&["5550123"]), card, 1),
            with(series60::SENT, With::Data(&["5550123", "5550177"]), picture, 2),
            // the same words, written as a text
            with(series60::SENT, With::To(&["5550123"]), card, 3),
            with(series60::DRAFTS, With::Data(&["5550199"]), picture, 4),
        ];
        let kept = messages(&series60::mail(&all, form)).unwrap();
        assert_eq!(kept.lost, 0);
        let said: Vec<_> = kept
            .records
            .iter()
            .map(|m| (m.kind, m.number.as_str(), m.data, m.text.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                (MessageKind::Draft, "5550199", true, ""),
                (MessageKind::Sent, "5550123", false, card),
                (MessageKind::Sent, "5550123", true, ""),
                (MessageKind::Sent, "5550177", true, ""),
                (MessageKind::Sent, "5550123", true, ""),
            ]
        );
    }
}

/// An operator's settings stand among the texts of the index, and only their file says that they are none.
#[test]
fn settings_that_came_among_the_texts_are_data() {
    let settings = Mail {
        with: With::SettingsFrom("1515"),
        ..mail(series60::INBOX, "", "\u{1}\u{6}\u{3}\u{E9}", 1)
    };
    let hello = mail(series60::INBOX, "5550123", "Hello", 2);
    for form in [1, 2] {
        let kept = messages(&series60::mail(&[settings, hello], form)).unwrap();
        assert_eq!(kept.lost, 0);
        let said: Vec<_> = kept
            .records
            .iter()
            .map(|m| (m.number.as_str(), m.data, m.text.as_str()))
            .collect();
        assert_eq!(said, [("5550123", false, "Hello"), ("1515", true, "")]);
    }
}

/// A picture message has its words and its picture, whether it came or went. What is not whole, or has anything else in it,
/// stays data.
#[test]
fn a_picture_message_has_its_words_and_its_picture() {
    // a picture of 9 by 2 dots, each row of whole bytes, after the words and before them
    let after = "0\0\0\u{3}Hi\u{E9}\u{2}\0\u{8}\0\u{9}\u{2}\u{1}\u{FF}\u{80}\0\u{80}";
    let before = "0\u{2}\0\u{8}\0\u{9}\u{2}\u{1}\u{FF}\u{80}\0\u{80}\0\0\u{3}Hi\u{E9}";
    let alone = &before[..before.len() - "\0\0\u{3}Hi\u{E9}".len()];
    let short = &alone[..alone.len() - "\u{80}".len()];
    let shown = |with: With<'_>, words: &str| {
        let folder = if matches!(with, With::DataFrom(_)) {
            series60::INBOX
        } else {
            series60::SENT
        };
        let m = Mail {
            with,
            ..mail(folder, "", words, 1)
        };
        let kept = messages(&series60::mail(&[m], 2)).unwrap();
        assert_eq!((kept.records.len(), kept.lost), (1, 0));
        let m = kept.records.into_iter().next().unwrap();
        assert_eq!(m.number, "5550123");
        (m.text, m.picture, m.data)
    };
    let picture = Bitmap {
        width: 9,
        height: 2,
        rows: [0xFF, 0x80, 0, 0x80].into(),
    };
    for with in [With::DataFrom("5550123"), With::Data(&["5550123"])] {
        for words in [after, before] {
            let whole = ("Hi\u{E9}".to_owned(), Some(picture.clone()), false);
            assert_eq!(shown(with, words), whole, "{words:?}");
        }
        assert_eq!(shown(with, alone), (String::new(), Some(picture.clone()), false));
        let twice = format!("{alone}{}", &alone[1..]);
        let more = format!("{alone}\u{3}\0\u{1}x");
        for words in [
            short,
            &twice,
            &more,
            "0",
            "BEGIN:VCARD",
            &alone[1..],
            &format!("{alone}\0"),
        ] {
            assert_eq!(shown(with, words), (String::new(), None, true), "{words:?}");
        }
    }
    // the same bytes written as a text are one
    assert_eq!(shown(With::To(&["5550123"]), after), (after.to_owned(), None, false));
}

/// A picture and a setting that came late in the evening, and a text that went then, are that day's on a phone east of
/// universal time, and stand in their folders by the time they show.
#[test]
fn a_message_of_the_late_evening_is_that_day_s() {
    // 23:30, by a clock at +2:00
    let evening = 14 * 3600 + 1800;
    let data = |from, seconds| Mail {
        words: None,
        ..mail(series60::INBOX, from, "", seconds)
    };
    let to = |folder, seconds| Mail {
        with: With::To(&["5550188"]),
        ..mail(folder, "", "Later", seconds)
    };
    let mut files = series60::mail(
        &[
            data("Service provider", evening - 60),
            data("5550177", evening + 60),
            data("5550199", evening),
            to(series60::SENT, evening + 120),
            to(series60::DRAFTS, evening + 180),
        ],
        2,
    );
    files.push((
        "System/Bootdata/LocaleData.D01".to_owned(),
        series60::locale(120, false),
    ));
    let kept = messages(&files).unwrap();
    let shown: Vec<_> = kept.records.iter().map(|m| (m.number.as_str(), m.time)).collect();
    let at = |minute| When::new(2004, 1, 1, 23, minute, 0);
    assert_eq!(
        shown,
        [
            ("5550177", at(31)),
            ("5550199", at(30)),
            ("Service provider", at(29)),
            ("5550188", at(33)),
            ("5550188", at(32)),
        ]
    );
}

/// The files' times are universal ones.
#[test]
fn a_file_s_time_is_the_one_the_phone_shows() {
    let clock = series60::locale(60, false);
    let image = phone(&[]);
    let set = phone(&[("System/Bootdata/LocaleData.D01", &clock)]);
    let time = |image: &[u8]| {
        let m = Media::open(image).unwrap();
        let rose = m.entries().iter().find(|e| e.name == "Rose.jpg").unwrap();
        rose.time.unwrap()
    };
    let (kept, shown) = (time(&image), time(&set));
    assert_eq!((kept.hour + 1, kept.minute), (shown.hour, shown.minute));
}

#[test]
fn a_list_that_does_not_read_is_no_empty_one() {
    assert_eq!(contacts(b"the phone's own"), Err(Refusal::NoList));
    assert_eq!(calls(b"the phone's own"), Err(Refusal::NoList));
    // a log without its kinds of events is not one
    assert_eq!(calls(&series60::contacts(&[])), Err(Refusal::NoList));
    // a phone that has not made it yet has none
    let image = phone(&[]);
    let m = Media::open(&image).unwrap();
    assert_eq!(m.contacts().unwrap().records, []);
    assert_eq!(m.calls().unwrap().records, []);
    assert_eq!(m.messages().unwrap().records, []);
    // nor does another kind of phone have it in a file
    let nokia = ngfxe_testkit::synth::phone::phone(&PhoneSpec::default());
    assert_eq!(Media::open(&nokia.die).unwrap().contacts(), Err(Refusal::NoList));
}
