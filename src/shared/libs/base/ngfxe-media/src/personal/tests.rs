// SPDX-License-Identifier: MPL-2.0

//! The records' own rules, and the invented phone every writer's test exports.

use alloc::string::ToString;
use alloc::vec;

use super::*;

/// A time from its text.
pub(crate) fn at(s: &str) -> When {
    When::parse(s).expect("a time")
}

/// A phone's data: invented people and numbers, with what a writer must not take at its word.
pub(crate) fn sample() -> Personal {
    let number = |kind, n: &str| Number {
        kind,
        number: n.to_string(),
    };
    let part = |n: u8, time: &str, text: &str| TextMessage {
        folder: "Inbox".to_string(),
        location: 2 + u16::from(n),
        time: Some(at(time)),
        number: "+15550177".to_string(),
        text: text.to_string(),
        part: Some(Part {
            reference: 7,
            number: n,
            of: 2,
        }),
        ..TextMessage::default()
    };
    Personal {
        contacts: Some(vec![
            Contact {
                location: 1,
                name: "Ada Example".to_string(),
                numbers: vec![
                    number(NumberKind::Mobile, "+15550123"),
                    number(NumberKind::Home, "+15550124"),
                ],
                emails: vec!["ada@example.com".to_string()],
                addresses: vec!["1 Test Street, Testville".to_string()],
                urls: vec!["http://example.com/".to_string()],
                notes: vec!["Met at the fair; likes tea".to_string()],
                group: "Family".to_string(),
                ..Contact::default()
            },
            Contact {
                keeper: Keeper::Sim,
                location: 1,
                name: "Bob Sample".to_string(),
                numbers: vec![number(NumberKind::General, "5550199")],
                ..Contact::default()
            },
        ]),
        messages: Some(vec![
            TextMessage {
                keeper: Keeper::Sim,
                folder: "Inbox".to_string(),
                location: 1,
                unread: true,
                time: Some(at("2026-12-07T10:32:00")),
                number: "+15550123".to_string(),
                text: "Hello <b>there</b>".to_string(),
                ..TextMessage::default()
            },
            part(2, "2026-12-07T10:33:05", " and the rest"),
            part(1, "2026-12-07T10:33:00", "=1+1"),
            TextMessage {
                folder: "Templates".to_string(),
                location: 1,
                kind: MessageKind::Draft,
                text: "See you soon".to_string(),
                template: true,
                prebuilt: true,
                ..TextMessage::default()
            },
        ]),
        calendar: Some(Calendar {
            events: vec![
                Event {
                    location: 14,
                    kind: EventKind::Meeting,
                    text: "Project meeting".to_string(),
                    detail: "Room 5".to_string(),
                    start: Some(at("2026-12-08T10:00:00")),
                    end: Some(at("2026-12-08T11:00:00")),
                    alarm: Some(15),
                    ..Event::default()
                },
                Event {
                    location: 16,
                    kind: EventKind::Birthday,
                    text: "Ada Example".to_string(),
                    start: Some(at("2026-05-17T00:00:00")),
                    end: Some(at("2026-05-17T00:00:00")),
                    repeat: Some(Repeat::Yearly),
                    born: Some(1990),
                    ..Event::default()
                },
            ],
            todos: vec![Todo {
                location: 19,
                text: "Buy stamps".to_string(),
                due: Some(at("2026-12-20T12:00:00")),
                priority: Priority::High,
                done: true,
                alarm: None,
            }],
            notes: vec![Note {
                location: 21,
                text: "Shopping: milk, eggs\nand bread".to_string(),
            }],
        }),
        calls: Some(vec![
            Call {
                list: CallList::Missed,
                location: 1,
                number: "5550199".to_string(),
                name: String::new(),
                time: Some(at("2026-12-07T10:32:43")),
            },
            Call {
                list: CallList::Dialled,
                location: 1,
                number: String::new(),
                name: String::new(),
                time: None,
            },
        ]),
    }
}

#[test]
fn a_time_is_one_a_calendar_has() {
    assert_eq!(at("2026-12-07T10:30:00").spaced(), "2026-12-07 10:30:00");
    for bad in [
        (1900, 1, 1, 0, 0, 0),
        (2026, 0, 1, 0, 0, 0),
        (2026, 13, 1, 0, 0, 0),
        (2026, 2, 29, 0, 0, 0),
        (2026, 1, 1, 24, 0, 0),
        (2026, 1, 1, 0, 60, 0),
        (0xFFFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF),
    ] {
        assert_eq!(When::new(bad.0, bad.1, bad.2, bad.3, bad.4, bad.5), None, "{bad:?}");
    }
    for bad in [
        "",
        "2026-12-07",
        "2026-1-7T10:30:00",
        "2026-12-07T10:30:00Z",
        "+026-12-07T10:30:00",
    ] {
        assert_eq!(When::parse(bad), None, "{bad}");
    }
    for (day, next) in [
        ("2026-12-07T10:30:00", "2026-12-08T10:30:00"),
        ("2026-12-31T00:00:00", "2027-01-01T00:00:00"),
        ("2024-02-28T00:00:00", "2024-02-29T00:00:00"),
        ("2026-02-28T00:00:00", "2026-03-01T00:00:00"),
    ] {
        assert_eq!(at(day).next_day(), at(next));
    }
}

#[test]
fn a_number_is_known_however_it_is_written() {
    let names = Names::of(sample().contacts.as_deref().unwrap());
    for n in ["+15550123", "0015550123", "15550123", "5550123"] {
        assert_eq!(names.name(n), "Ada Example", "{n}");
    }
    assert_eq!(
        names.name("+4915550199"),
        "Bob Sample",
        "his number without its country"
    );
    for n in ["", "123", "0123", "Operator", "5550100"] {
        assert_eq!(names.name(n), "", "{n}");
    }
}

/// The parts of a longer text are one message, in the first one's place; a part that is missing is said.
#[test]
fn parts_are_put_together() {
    let all = sample().messages.unwrap();
    let got = joined(&all);
    assert_eq!(got.len(), 3);
    assert_eq!(got[1].text, "=1+1 and the rest");
    assert_eq!(got[1].time, Some(at("2026-12-07T10:33:00")));
    assert_eq!(got[1].part, None);
    let got = joined(&all[1..2]);
    assert_eq!(got[0].text, "[…] and the rest");
    // numbers that make no longer text leave a message as it is
    let mut odd = all[1].clone();
    odd.part = Some(Part {
        reference: 7,
        number: 3,
        of: 2,
    });
    assert_eq!(joined(core::slice::from_ref(&odd)), [odd]);
}

#[test]
fn what_was_read_is_added_to() {
    let mut p = Personal {
        calls: Some(Vec::new()),
        ..Personal::default()
    };
    p.take(Personal {
        contacts: sample().contacts,
        ..Personal::default()
    });
    assert!(p.calls.is_some() && p.contacts.is_some() && p.messages.is_none());
}

/// A Cyrillic name and a to-do without a day in Cyrillic, a long text and a memo, in each phone's own words \[C:run\]:
/// what somebody saved here and synchronised, as the phone gives it back. The 6220's older software has nothing in
/// place of letters it can't write.
#[test]
fn what_each_phone_writes_is_read_whole() {
    let phones: [(&str, bool, [&[u8]; 4]); 6] = [
        // the 6220's 06.34
        (
            "quoted, its clock's first day",
            true,
            [
                b"N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5=D1=82=D1=80=D0=B5=D0=\r\n\
              =BD=D0=BA=D0=BE;=D0=9E=D0=BA=D1=81=D0=B0=D0=BD=D0=B0\r\n",
                b"DUE:19800101T000000\r\nDTEND:19800101T000000\r\nPRIORITY:2\r\nSTATUS:NEEDS ACTION\r\n\
              SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9A=D1=83=D0=BF=D0=B8=D1=\r\n\
              =82=D0=B8 =D1=85=D0=BB=D1=96=D0=B1\r\n",
                b"DTSTART:20261230T180000\r\nDTEND:20261230T190000\r\nCATEGORIES:MEETING\r\n\
              SUMMARY;ENCODING=QUOTED-PRINTABLE:The meeting about the garden and the fenc=\r\n\
              e and who pays for the new gate in spring\r\n",
                b"DTSTART:20261229T000000\r\nDTEND:20261229T000000\r\nCATEGORIES:MISCELLANEOUS\r\nSUMMARY:Holiday\r\n",
            ],
        ),
        // the 6220's 04.08
        (
            "without the letters it can't write",
            false,
            [
                b"N\r\n",
                b"DUE:20020101T252500\r\nPRIORITY:2\r\nSTATUS:ACTION\r\nSUMMARY\r\nDESCRIPTION:\r\n",
                b"DTSTART:20261230T180000\r\nDTEND:20261230T190000\r\n\
              SUMMARY:The meeting about the garden and the fence and who pays for the new gate in spring\r\n\
              DESCRIPTION:\r\nCATEGORIES:MEETING\r\n",
                b"DTSTART:20261229T000000\r\nDTEND:20261229T000000\r\nSUMMARY:Holiday\r\nDESCRIPTION:\r\n\
              CATEGORIES:MISCELLANEOUS\r\n",
            ],
        ),
        // the 5140's 03.17
        (
            "quoted, a later first day",
            true,
            [
                b"N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5=D1=82=D1=80=D0=B5=D0=\r\n\
              =BD=D0=BA=D0=BE;=D0=9E=D0=BA=D1=81=D0=B0=D0=BD=D0=B0\r\n",
                b"DUE:20020101T000000\r\nDTEND:20020101T000000\r\nPRIORITY:2\r\nSTATUS:NEEDS ACTION\r\n\
              SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9A=D1=83=D0=BF=D0=B8=D1=\r\n\
              =82=D0=B8 =D1=85=D0=BB=D1=96=D0=B1\r\n",
                b"DTSTART:20261230T180000\r\nDTEND:20261230T190000\r\nCATEGORIES:MEETING\r\n\
              SUMMARY;ENCODING=QUOTED-PRINTABLE:The meeting about the garden and the fenc=\r\n\
              e and who pays for the new gate in spring\r\n",
                b"DTSTART:20261229T000000\r\nDTEND:20261229T000000\r\nCATEGORIES:MISCELLANEOUS\r\nSUMMARY:Holiday\r\n",
            ],
        ),
        // the 3220's 06.22 and the 6020's 05.22
        (
            "quoted, a space before a line's rest",
            true,
            [
                b"N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5=D1=82=D1=80=D0=B5=D0=\r\n\
              \x20=BD=D0=BA=D0=BE;=D0=9E=D0=BA=D1=81=D0=B0=D0=BD=D0=B0\r\n",
                b"PRIORITY:2\r\nSTATUS:NEEDS ACTION\r\n\
              SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9A=D1=83=D0=BF=D0=B8=D1=\r\n\
              \x20=82=D0=B8 =D1=85=D0=BB=D1=96=D0=B1\r\n",
                b"DTSTART:20261230T180000\r\nDTEND:20261230T190000\r\nCATEGORIES:MEETING\r\n\
              SUMMARY;ENCODING=QUOTED-PRINTABLE:The meeting about the garden and the fenc=\r\n\
              \x20e and who pays for the new gate in spring\r\n",
                b"DTSTART:20261229T000000\r\nDTEND:20261229T000000\r\nCATEGORIES:MISCELLANEOUS\r\nSUMMARY:Holiday\r\n",
            ],
        ),
        // the 6610i's 04.40 and the 7250i's 05.41
        (
            "ISO 8859-5",
            true,
            [
                b"N;CHARSET=ISO-8859-5:\xbf\xd5\xe2\xe0\xd5\xdd\xda\xde;\xbe\xda\xe1\xd0\xdd\xd0\r\n",
                b"DUE:20020101T252500\r\nPRIORITY:2\r\nSTATUS:ACTION\r\n\
              SUMMARY;CHARSET=ISO-8859-5:\xba\xe3\xdf\xd8\xe2\xd8 \xe5\xdb\xf6\xd1\r\nDESCRIPTION:\r\n",
                b"DTSTART:20261230T180000\r\nDTEND:20261230T190000\r\n\
              SUMMARY:The meeting about the garden and the fence and who pays for the new gate in spring\r\n\
              DESCRIPTION:\r\nCATEGORIES:MEETING\r\n",
                b"DTSTART:20261229T000000\r\nDTEND:20261229T000000\r\nSUMMARY:Holiday\r\nDESCRIPTION:\r\n\
              CATEGORIES:MISCELLANEOUS\r\n",
            ],
        ),
        // the 6230's 05.50
        (
            "quoted, a to-do without a day",
            true,
            [
                b"N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5=D1=82=D1=80=D0=B5=D0=\r\n\
              =BD=D0=BA=D0=BE;=D0=9E=D0=BA=D1=81=D0=B0=D0=BD=D0=B0\r\n",
                b"PRIORITY:2\r\nSTATUS:NEEDS ACTION\r\n\
              SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9A=D1=83=D0=BF=D0=B8=D1=\r\n\
              =82=D0=B8 =D1=85=D0=BB=D1=96=D0=B1\r\n",
                b"DTSTART:20261230T180000\r\nDTEND:20261230T190000\r\nCATEGORIES:MEETING\r\n\
              SUMMARY;ENCODING=QUOTED-PRINTABLE:The meeting about the garden and the fenc=\r\n\
              e and who pays for the new gate in spring\r\n",
                b"DTSTART:20261229T000000\r\nDTEND:20261229T000000\r\nCATEGORIES:MISCELLANEOUS\r\nSUMMARY:Holiday\r\n",
            ],
        ),
    ];
    for (phone, cyrillic, [name, to_do, long, memo]) in phones {
        let card = [&b"BEGIN:VCARD\r\nVERSION:2.1\r\n"[..], name, b"TEL:1\r\nEND:VCARD\r\n"].concat();
        let c = vcard::read(&card).remove(0).contact;
        let (person, task) = if cyrillic {
            (
                "\u{41e}\u{43a}\u{441}\u{430}\u{43d}\u{430} \u{41f}\u{435}\u{442}\u{440}\u{435}\u{43d}\u{43a}\u{43e}",
                "\u{41a}\u{443}\u{43f}\u{438}\u{442}\u{438} \u{445}\u{43b}\u{456}\u{431}",
            )
        } else {
            ("", "")
        };
        assert_eq!((c.name.as_str(), c.numbers.len()), (person, 1), "{phone}");
        let calendar = |what: &str, of: &[u8]| {
            let head = alloc::format!("BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:{what}\r\n");
            let end = alloc::format!("END:{what}\r\nEND:VCALENDAR\r\n");
            vcal::read(&[head.as_bytes(), of, end.as_bytes()].concat())
        };
        let c = calendar("VTODO", to_do).todos.remove(0);
        assert_eq!((c.text.as_str(), c.due), (task, None), "{phone}");
        let c = calendar("VEVENT", long).events.remove(0);
        assert_eq!(
            c.text, "The meeting about the garden and the fence and who pays for the new gate in spring",
            "{phone}"
        );
        assert_eq!(
            (c.kind, c.start),
            (EventKind::Meeting, Some(at("2026-12-30T18:00:00"))),
            "{phone}"
        );
        let c = calendar("VEVENT", memo).events.remove(0);
        assert_eq!((c.kind, c.text.as_str()), (EventKind::Memo, "Holiday"), "{phone}");
        assert_eq!(c.start, Some(at("2026-12-29T00:00:00")), "{phone}");
    }
}
