// SPDX-License-Identifier: MPL-2.0

//! A made Series 60 phone's calendar, its to-do list and its notes, read from its files.

use ngfxe_fw_media::{Media, Refusal};
use ngfxe_media::personal::{Calendar, Event, EventKind, Note, Priority, Repeat, Todo, When};
use ngfxe_testkit::synth::lffs::Drive;
use ngfxe_testkit::synth::series60::{self, Again, Is, NEW_YEAR, Planned};
use ngfxe_testkit::synth::wd2;

const CALENDAR: &str = "System/Data/Calendar";
const NOTES: &str = "System/Data/Notepad.dat";

/// What is read of a phone with these files.
fn read(files: &[(&str, &[u8])]) -> Result<(Calendar, u32), Refusal> {
    let mut d = Drive::new(8);
    for (path, file) in files {
        d.file_at(path, file);
    }
    d.list();
    let image = wd2::phone(&wd2::core(7), &[], &d.bytes);
    Media::open(&image).unwrap().calendar()
}

fn planned(streams: &[&[Planned<'_>]]) -> (Calendar, u32) {
    read(&[(CALENDAR, &series60::calendar(streams))]).unwrap()
}

/// 2004, this month and day.
fn at(month: u8, day: u8, hour: u8, minute: u8) -> Option<When> {
    When::new(2004, month, day, hour, minute, 0)
}

#[test]
fn each_kind_of_entry_is_read_with_its_days() {
    let boat = Planned {
        place: "The pier \u{20AC}",
        alarm: Some(15),
        ..Planned::new(Is::Meeting([NEW_YEAR, 570, NEW_YEAR + 1, 0]), "Boat\u{2029}with Anna")
    };
    let yearly = Again {
        by: 5,
        days: [NEW_YEAR + 4, 44_194],
        every: 1,
        ever: true,
        on: 0,
        without: &[],
    };
    let wedding = Planned {
        again: Some(yearly),
        alarm: Some(-480),
        ..Planned::new(Is::Anniversary(NEW_YEAR + 4), "Wedding")
    };
    let (c, lost) = planned(&[
        &[
            boat,
            Planned::new(
                Is::Memo([NEW_YEAR, NEW_YEAR + 2]),
                "\u{41E}\u{437}\u{435}\u{440}\u{43E}",
            ),
        ],
        &[wedding],
        &[
            Planned::new(Is::Todo(NEW_YEAR + 4, 1, None), "Bread"),
            Planned::new(Is::Todo(NEW_YEAR + 59, 3, Some(NEW_YEAR)), "Tent"),
        ],
    ]);
    assert_eq!(lost, 0);
    let event = |location, kind, text: &str, start, end| Event {
        location,
        kind,
        text: text.to_owned(),
        start,
        end,
        ..Event::default()
    };
    assert_eq!(
        c.events,
        [
            Event {
                detail: "The pier \u{20AC}".to_owned(),
                alarm: Some(15),
                ..event(
                    2,
                    EventKind::Meeting,
                    "Boat\nwith Anna",
                    at(1, 1, 9, 30),
                    at(1, 2, 0, 0)
                )
            },
            event(
                3,
                EventKind::Memo,
                "\u{41E}\u{437}\u{435}\u{440}\u{43E}",
                at(1, 1, 0, 0),
                at(1, 3, 0, 0)
            ),
            // the phone calls at eight in the morning of the day
            Event {
                alarm: Some(-480),
                repeat: Some(Repeat::Yearly),
                ..event(4, EventKind::Anniversary, "Wedding", at(1, 5, 0, 0), None)
            },
        ]
    );
    let todo = |location, text: &str, due, priority, done| Todo {
        location,
        text: text.to_owned(),
        due,
        priority,
        done,
        alarm: None,
    };
    assert_eq!(
        c.todos,
        [
            todo(5, "Bread", at(1, 5, 0, 0), Priority::High, false),
            todo(6, "Tent", at(2, 29, 0, 0), Priority::Low, true),
        ]
    );
}

/// An entry from a PC can be filed under kinds, and say who is asked to come: it and those after it in its stream are read
/// as any other.
#[test]
fn an_entry_with_kinds_and_guests_is_read() {
    let lunch = Planned::new(Is::Meeting([NEW_YEAR, 720, NEW_YEAR, 780]), "Lunch");
    let long = "Garden ".repeat(20);
    let (c, lost) = planned(&[
        &[
            Planned {
                kinds: &[(4, "")],
                ..lunch
            },
            Planned {
                kinds: &[(12, &long)],
                ..lunch
            },
            Planned {
                kinds: &[(4, ""), (12, "Club")],
                place: "The pier",
                guests: &["Ann <ann@example.com>", "Bob"],
                ..lunch
            },
            lunch,
        ],
        &[Planned::new(Is::Todo(NEW_YEAR, 1, None), "Bread")],
    ]);
    assert_eq!((c.events.len(), c.todos.len(), lost), (4, 1, 0));
    let places: Vec<&str> = c.events.iter().map(|e| e.detail.as_str()).collect();
    assert_eq!(places, ["", "", "The pier", ""]);
    assert!(c.events.iter().all(|e| e.text == "Lunch" && e.end == at(1, 1, 13, 0)));
}

/// The phone gives the number of a deleted entry's stream to the next one, with a count in it: that one is read as any
/// other.
#[test]
fn an_entry_whose_streams_number_was_used_before_is_read() {
    let long = "Buy stamps ".repeat(20);
    let entries: [&[Planned<'_>]; 2] = [
        &[
            Planned::new(Is::Meeting([NEW_YEAR, 480, NEW_YEAR, 540]), "Boat"),
            Planned::new(Is::Memo([NEW_YEAR, NEW_YEAR]), "Market"),
        ],
        &[Planned::new(Is::Todo(NEW_YEAR, 2, None), &long)],
    ];
    let new = planned(&entries);
    assert_eq!((new.0.events.len(), new.0.todos.len(), new.1), (2, 1, 0));
    for times in [1, 15] {
        let file = series60::calendar_again(&entries, times);
        assert_eq!(read(&[(CALENDAR, &file)]).unwrap(), new);
    }
}

/// The ways the phone's own list has, their last day and the days taken out; another way is counted.
#[test]
fn an_entry_comes_again_as_the_phone_says() {
    let again = |by, every, on| Again {
        by,
        days: [NEW_YEAR, NEW_YEAR + 60],
        every,
        ever: false,
        on,
        without: &[],
    };
    let of = |again| Planned {
        again: Some(again),
        ..Planned::new(Is::Meeting([NEW_YEAR, 480, NEW_YEAR, 480]), "Rowing")
    };
    let known = [
        (again(1, 1, 0), Repeat::Hours(24)),
        // that Thursday
        (again(2, 1, 8), Repeat::Hours(168)),
        (again(2, 2, 8), Repeat::Hours(336)),
        (again(3, 1, 1), Repeat::Monthly),
        (again(5, 1, 0), Repeat::Yearly),
    ];
    for (again, every) in known {
        let (c, lost) = planned(&[&[of(again)]]);
        let e = &c.events[0];
        assert_eq!((e.repeat, e.until, lost), (Some(every), at(3, 1, 0, 0), 0));
        assert_eq!((e.times, e.without.len()), (0, 0));
    }
    let taken = Again {
        ever: true,
        without: &[NEW_YEAR + 2, NEW_YEAR + 4],
        ..again(1, 1, 0)
    };
    let e = &planned(&[&[of(taken)]]).0.events[0];
    // each at its hour
    assert_eq!(
        (e.until, &e.without[..]),
        (None, &[at(1, 3, 8, 0), at(1, 5, 8, 0)].map(Option::unwrap)[..])
    );
    // on two days of a week or on another, every other month, never: none of the phone's own ways, and the next one stays
    let others = [(2, 1, 9), (2, 1, 1), (3, 1, 2), (3, 2, 1), (5, 4, 0), (1, 0, 0)];
    for (by, every, on) in others {
        let again = again(by, every, on);
        let (c, lost) = planned(&[&[of(again), of(taken)]]);
        assert_eq!((c.events.len(), lost), (1, 1), "{again:?}");
    }
}

/// A text of more than 128 characters has a stream of its own. One that does not read is counted, and only it.
#[test]
fn a_long_text_is_read_from_its_own_stream() {
    let long = "The quick brown fox \u{41B}\u{438}\u{441} jumps. ".repeat(6);
    let within = &long[..long.char_indices().nth(128).unwrap().0];
    let apart = &long[..long.char_indices().nth(129).unwrap().0];
    let meeting = Is::Meeting([NEW_YEAR, 480, NEW_YEAR, 480]);
    let entries = [
        Planned::new(meeting, within),
        Planned::new(meeting, apart),
        Planned::new(Is::Todo(NEW_YEAR, 2, None), &long),
        Planned::new(meeting, "Boat"),
    ];
    let file = series60::calendar(&[&entries]);
    let (c, lost) = read(&[(CALENDAR, &file)]).unwrap();
    let texts: Vec<&str> = c.events.iter().map(|e| e.text.as_str()).collect();
    assert_eq!((texts, lost), (vec![within, apart, "Boat"], 0));
    assert_eq!(c.todos[0].text, long);
    // what a text with looks of its own would say
    let looks = file.windows(4).position(|w| w == [0x1F, 0x3A, 0, 0x10]).unwrap();
    let mut other = file;
    other[looks + 4] = 1;
    let (c, lost) = read(&[(CALENDAR, &other)]).unwrap();
    let texts: Vec<&str> = c.events.iter().map(|e| e.text.as_str()).collect();
    assert_eq!((texts, c.todos.len(), lost), (vec![within, "Boat"], 1, 1));
}

/// An entry of a kind there is none of, or that ends where it should not, takes those in its stream with it, each counted.
#[test]
fn what_is_not_understood_is_counted() {
    let boat = Planned::new(Is::Meeting([NEW_YEAR, 480, NEW_YEAR, 480]), "Boat");
    let file = series60::calendar(&[&[boat, boat, boat], &[boat]]);
    let first = file.windows(3).position(|w| w == [2, 3, 0]).unwrap();
    for (at, byte) in [(2, 7), (0, 9), (1, 2)] {
        let mut other = file.clone();
        other[first + at] = byte;
        let (c, lost) = read(&[(CALENDAR, &other)]).unwrap();
        let want = match at {
            2 => (1, 3),
            0 => (4, 0),
            _ => (1, 2),
        };
        assert_eq!((c.events.len(), lost), want, "byte {at}");
    }
    // the 25th hour
    let late = Planned::new(Is::Meeting([NEW_YEAR, 1440, NEW_YEAR, 1440]), "Late");
    let (c, lost) = planned(&[&[late, boat]]);
    assert_eq!((c.events.len(), lost), (1, 1));
}

/// A damaged calendar may give one stream's bytes under many numbers: no more is read than the file has.
#[test]
fn one_stream_under_many_numbers_is_not_read_for_each() {
    let meeting = Is::Meeting([NEW_YEAR, 480, NEW_YEAR, 540]);
    let place = "By the lake ".repeat(300);
    let long = Planned {
        place: &place,
        ..Planned::new(meeting, "Boat")
    };
    let (long, short) = ([long], [Planned::new(meeting, "Boat")]);
    let streams: Vec<&[Planned<'_>]> = (0..60).map(|n| if n == 0 { &long[..] } else { &short }).collect();
    let file = series60::calendar(&streams);
    let (c, lost) = read(&[(CALENDAR, &file)]).unwrap();
    assert_eq!((c.events.len(), lost), (60, 0));
    // the first entry's stream is the 15th
    let (c, lost) = read(&[(CALENDAR, &series60::all_at_one_place(file, 15))]).unwrap();
    assert_eq!((c.events.len(), lost), (2, 58));
}

#[test]
fn the_notes_come_with_it() {
    let notes = series60::notes(&["The key", "Two\u{2029}lines"]);
    let (c, lost) = read(&[(NOTES, &notes)]).unwrap();
    assert_eq!(lost, 0);
    let note = |location, text: &str| Note {
        location,
        text: text.to_owned(),
    };
    assert_eq!(c.notes, [note(0, "The key"), note(1, "Two\nlines")]);
    assert!(c.events.is_empty() && c.todos.is_empty());
}

/// A to-do due on no day is one, done or not, and so is what is beside it in its stream.
#[test]
fn a_to_do_due_on_no_day_is_read() {
    let (c, lost) = planned(&[&[
        Planned::new(Is::Todo(u16::MAX, 2, None), "Some day"),
        Planned::new(Is::Todo(u16::MAX, 1, Some(NEW_YEAR)), "Done"),
        Planned::new(Is::Todo(NEW_YEAR + 4, 3, None), "Bread"),
    ]]);
    assert_eq!(lost, 0);
    let todos: Vec<_> = c
        .todos
        .iter()
        .map(|t| (t.text.as_str(), t.due, t.priority, t.done))
        .collect();
    assert_eq!(
        todos,
        [
            ("Some day", None, Priority::Medium, false),
            ("Done", None, Priority::High, true),
            ("Bread", at(1, 5, 0, 0), Priority::Low, false),
        ]
    );
}

/// An alarm too far from its entry to be kept is none.
#[test]
fn an_alarm_that_was_not_kept_is_none() {
    // 1,440 is added to it as it is written, and one of a whole day taken off
    let lost_one = Planned {
        alarm: Some(i32::from(u16::MAX) - 1440),
        ..Planned::new(Is::Meeting([NEW_YEAR, 0, NEW_YEAR, 0]), "Birthday")
    };
    let (c, lost) = planned(&[&[lost_one]]);
    assert_eq!((lost, c.events[0].alarm), (0, None));
}

/// A phone may keep each note in a file of its own. One that does not read is counted, and what lies beside their folder is
/// none.
#[test]
fn notes_in_files_of_their_own_come_with_it() {
    let (short, long) = (
        series60::note("The key"),
        "Two\u{2029}lines \u{41E}\u{2029}".repeat(900),
    );
    let long = series60::note(&long);
    let (c, lost) = read(&[
        ("System/Apps/NOTE/notes/Note", &short),
        ("System/Apps/Note/Notes/Note(01)", &long),
        ("System/Apps/NOTE/notes/Note(02)", b"the phone's own"),
        ("System/Apps/NOTE/Note.ini", &short),
        ("System/Apps/NOTE/notes/More/Note", &short),
    ])
    .unwrap();
    assert_eq!(lost, 1);
    let texts: Vec<&str> = c.notes.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts, ["The key", "Two\nlines \u{41E}\n".repeat(900).trim_end()]);
    assert_ne!(c.notes[0].location, c.notes[1].location);
}

#[test]
fn one_that_does_not_read_is_no_empty_one() {
    assert_eq!(read(&[]), Ok((Calendar::default(), 0)));
    for path in [CALENDAR, NOTES] {
        assert_eq!(read(&[(path, b"the phone's own")]), Err(Refusal::NoList));
    }
}
