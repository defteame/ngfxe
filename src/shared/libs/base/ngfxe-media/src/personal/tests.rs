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
