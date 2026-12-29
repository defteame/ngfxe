// SPDX-License-Identifier: MPL-2.0

//! A made Series 60 phone's calendar, its to-do list and its notes, read from its files.

use ngfxe_fw_media::{Media, Refusal};
use ngfxe_media::personal::{Calendar, Event, EventKind, Note, Priority, Repeat, Todo, When};
use ngfxe_testkit::synth::lffs::Drive;
use ngfxe_testkit::synth::series60::{self, Again, Is, NEW_YEAR, Planned};
use ngfxe_testkit::synth::wd2;

const CALENDAR: &str = "System/Data/Calendar";
const NOTES: &str = "System/Data/Notepad.dat";
/// Where the phone says what city it is at home in.
const CLOCK: &str = "System/Bootdata/LocaleData.D01";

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

/// Meetings kept in universal time are read as the phone shows them, by the clocks of the city it is at home in, wherever
/// one was made \[C:run: a 9500 with these in London, Chicago, Sydney and Mumbai\].
#[test]
fn a_meeting_kept_in_universal_time_is_read_as_shown() {
    // 15 July 2004, 10 February and 5 October
    let (summer, winter, spring) = (NEW_YEAR + 196, NEW_YEAR + 40, NEW_YEAR + 278);
    let made = |zone, text, day, from: u16| Planned {
        zone: Some(zone),
        ..Planned::new(Is::Meeting([day, from, day, from + 60]), text)
    };
    let (london, chicago, sydney) = ([0, 60, 60], [-360, 60, -300], [600, 60, 600]);
    let entries = [
        made(london, "Boat", summer, 510),
        made([0, 60, 0], "Ice", winter, 1200),
        made(chicago, "Lake", summer, 870),
        made(sydney, "Tea", spring, 300),
    ];
    let calendar = series60::calendar(&[&entries]);
    let starts = |files: &[(&str, &[u8])]| {
        let (c, lost) = read(files).unwrap();
        assert_eq!(lost, 0);
        c.events.iter().map(|e| e.start).collect::<Vec<_>>()
    };
    let at_home = |clock: &[u8]| starts(&[(CALENDAR, &calendar), (CLOCK, clock)]);
    let shown = [at(7, 15, 9, 30), at(2, 10, 20, 0), at(7, 15, 15, 30), at(10, 5, 6, 0)];
    assert_eq!(at_home(&series60::home(0, false, 1)), shown, "London");
    // what is set of daylight saving is the clock's, not the calendar's
    assert_eq!(at_home(&series60::home(0, true, 1)), shown, "London, set on");
    assert_eq!(
        at_home(&series60::home(-360, false, 2)),
        [at(7, 15, 3, 30), at(2, 10, 14, 0), at(7, 15, 9, 30), at(10, 5, 0, 0)],
        "Chicago"
    );
    assert_eq!(
        at_home(&series60::home(600, false, 4)),
        [at(7, 15, 18, 30), at(2, 11, 7, 0), at(7, 16, 0, 30), at(10, 5, 15, 0)],
        "Sydney"
    );
    assert_eq!(
        at_home(&series60::home(330, false, 0)),
        [at(7, 15, 14, 0), at(2, 11, 1, 30), at(7, 15, 20, 0), at(10, 5, 10, 30)],
        "Mumbai"
    );
    // a phone that does not say where it is: as the entry was made
    assert_eq!(
        starts(&[(CALENDAR, &calendar)]),
        [at(7, 15, 9, 30), at(2, 10, 20, 0), at(7, 15, 9, 30), at(10, 5, 15, 0)]
    );
}

/// The days daylight saving begins and ends on, as the entries of a 9500 name them for 2004 and 2005.
#[test]
fn daylight_saving_begins_and_ends_on_a_sunday() {
    let noon = |day: u16| Planned {
        zone: Some([0, 60, 0]),
        ..Planned::new(Is::Meeting([day, 720, day, 780]), "Noon")
    };
    // the day before and the day itself: 28 March, 4 April, 31 October 2004; 27 March, 30 October 2005
    let days = [8852, 8853, 8859, 8860, 9069, 9070, 9216, 9217, 9433, 9434].map(noon);
    let calendar = series60::calendar(&[&days]);
    let hours = |clock: &[u8]| {
        let (c, _) = read(&[(CALENDAR, &calendar), (CLOCK, clock)]).unwrap();
        c.events.iter().map(|e| e.start.unwrap().hour).collect::<Vec<_>>()
    };
    let home = |minutes, zone| hours(&series60::home(minutes, false, zone));
    assert_eq!(home(0, 1), [12, 13, 13, 13, 13, 12, 12, 13, 13, 12]);
    assert_eq!(home(-360, 2), [6, 6, 6, 7, 7, 6, 6, 6, 7, 6]);
    assert_eq!(home(600, 4), [23, 22, 22, 22, 22, 23, 23, 22, 22, 23]);
    assert_eq!(home(330, 0), [17; 10]);
}

/// The days a meeting comes on and is left out of are the shown ones, and an entry of days alone is in no zone.
#[test]
fn days_are_the_shown_ones_in_every_zone() {
    // 5 June 2004, a Saturday
    let june = NEW_YEAR + 156;
    let days = |is, text| Planned {
        zone: Some([99; 3]),
        ..Planned::new(is, text)
    };
    let daily = Again {
        by: 1,
        days: [june, june + 9],
        every: 1,
        ever: false,
        on: 0,
        without: &[june + 4],
    };
    let train = Planned {
        zone: Some([0, 60, 60]),
        again: Some(daily),
        ..Planned::new(Is::Meeting([june - 1, 1395, june - 1, 1425]), "Night train")
    };
    let calendar = series60::calendar(&[
        &[days(Is::Memo([june, june + 1]), "Camp")],
        &[train],
        &[days(Is::Todo(u16::MAX, 2, None), "Some day")],
    ]);
    let (c, lost) = read(&[(CALENDAR, &calendar), (CLOCK, &series60::locale(0, false))]).unwrap();
    assert_eq!(lost, 0);
    let times: Vec<_> = c.events.iter().map(|e| (e.text.as_str(), e.start, e.end)).collect();
    assert_eq!(
        times,
        [
            ("Camp", at(6, 5, 0, 0), at(6, 6, 0, 0)),
            ("Night train", at(6, 5, 0, 15), at(6, 5, 0, 45)),
        ]
    );
    assert_eq!(c.events[1].until, at(6, 14, 0, 0));
    assert_eq!(c.events[1].without, [at(6, 9, 0, 15).unwrap()]);
    assert_eq!((c.todos[0].text.as_str(), c.todos[0].due), ("Some day", None));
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
