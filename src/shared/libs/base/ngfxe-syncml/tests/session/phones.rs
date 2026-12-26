// SPDX-License-Identifier: MPL-2.0

//! What each phone wrote back \[C:run\] of the same contacts and dates after its person had cancelled a session:
//! accents, a comma, one name alone, none, two numbers, a name and a text too long for it. Everything is compared then,
//! and each stays one, here and on the phone, however many sessions follow.

use ngfxe_media::personal::{EventKind, When, vcal, vcard};
use ngfxe_syncml::{Service, Told};

use super::{Cut, Phone};

/// The contacts the service has first, as it sends them. In these lists `|` ends a line, and what every entry has
/// (`BEGIN`, `VERSION`, `END`) is left out.
const CONTACTS: [&str; 12] = [
    "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:M=C3=BCller;J=C3=B6rg|TEL;HOME;VOICE:030 123-456",
    "N:Weber;Anna|TEL;CELL:+49 170 1234567|TEL;HOME;VOICE:+49 30 765432|EMAIL;INTERNET:anna@example.com",
    "N:Smith, Jr.;John|TEL;CELL:5550301",
    "N:Lastonly;|TEL;CELL:5550302",
    "N:;Firstonly|TEL;CELL:5550303",
    "TEL;CELL:5550304",
    "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5=D1=82=D1=80=D0=B5=D0=BD=D0=BA=D0=BE;\
     =D0=9E=D0=BA=D1=81=D0=B0=D0=BD=D0=B0|TEL;CELL:5550305",
    "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=C5=81u=C4=87;=C5=BBaneta Maria|TEL;WORK;VOICE:5550306|\
     NOTE:Company: Fabryka, Biuro",
    LONG,
    "N:Kowalski;Jan|TEL;CELL:5550308",
    "N:Kowalski;Jan|TEL;CELL:5550309",
    "N:Tester;Ba|TEL;CELL:5551000",
];

/// The name no phone keeps whole.
const LONG: &str = "N:Wolfeschlegelsteinhausenbergerdorff;Hubert Blaine Adolph|TEL;CELL:5550307";

/// Its calendar entries and to-dos.
const DATES: [&str; 5] = [
    "SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Zahn=C3=A4rztin|\
     LOCATION;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Hauptstra=C3=9Fe 5|DTSTART:20261228T090000|\
     DTEND:20261228T100000|CATEGORIES:MEETING|X-EPOCAGENDAENTRYTYPE:APPOINTMENT",
    "SUMMARY:Holiday|DTSTART:20261229T000000|DTEND:20261229T000000|CATEGORIES:MISCELLANEOUS|\
     X-EPOCAGENDAENTRYTYPE:EVENT",
    "SUMMARY:The meeting about the garden and the fence and who pays for the new gate in spring|\
     DTSTART:20261230T180000|DTEND:20261230T190000|CATEGORIES:MEETING|X-EPOCAGENDAENTRYTYPE:APPOINTMENT",
    "SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9A=D1=83=D0=BF=D0=B8=D1=82=D0=B8 =D1=85=D0=BB=D1=96=D0=B1|\
     PRIORITY:2|STATUS:NEEDS ACTION",
    "SUMMARY:Buy bread|DUE:20261229T120000|PRIORITY:1|STATUS:NEEDS ACTION",
];

/// A phone's words for the same, in the same order.
type Words = ([&'static str; 12], [&'static str; 5]);

/// The 6220, 06.34.
const P6220: Words = (
    [
        "N;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:M=FCller;J=F6rg|TEL;PREF;HOME;VOICE:030123456",
        "N:Weber;Anna|TEL;PREF;CELL;VOICE:+491701234567|TEL;HOME;VOICE:+4930765432|EMAIL:anna@example.com",
        "N:Smith, Jr.;John|TEL;PREF;CELL;VOICE:5550301",
        "N:Lastonly|TEL;PREF;CELL;VOICE:5550302",
        "N:Firstonly|TEL;PREF;CELL;VOICE:5550303",
        "N:|TEL;PREF;CELL;VOICE:5550304",
        "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5=D1=82=D1=80=D0=B5=D0=|\
         =BD=D0=BA=D0=BE;=D0=9E=D0=BA=D1=81=D0=B0=D0=BD=D0=B0|TEL;PREF;CELL;VOICE:5550305",
        "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Maria =C5=81u=C4=87;=C5=BBaneta|TEL;PREF;WORK;VOICE:5550306|\
         NOTE:Company: Fabryka, Biuro",
        "N:Blaine  Wolfeschlegelsteinhausenbergerdorff;Hubert|TEL;PREF;CELL;VOICE:5550307",
        "N:Kowalski;Jan|TEL;PREF;CELL;VOICE:5550308",
        "N:Kowalski;Jan|TEL;PREF;CELL;VOICE:5550309",
        "N:Tester;Ba|TEL;PREF;CELL;VOICE:5551000",
    ],
    [
        "DTSTART:20261228T090000|DTEND:20261228T100000|CATEGORIES:MEETING|\
         SUMMARY;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:Zahn=E4rztin|\
         LOCATION;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:Hauptstra=DFe 5",
        "DTSTART:20261229T000000|DTEND:20261229T000000|CATEGORIES:MISCELLANEOUS|SUMMARY:Holiday",
        "DTSTART:20261230T180000|DTEND:20261230T190000|CATEGORIES:MEETING|\
         SUMMARY;ENCODING=QUOTED-PRINTABLE:The meeting about the garden and the fenc=|\
         e and who pays for the new gate in spring",
        "DUE:19800101T000000|DTEND:19800101T000000|PRIORITY:2|STATUS:NEEDS ACTION|\
         SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9A=D1=83=D0=BF=D0=B8=D1=|\
         =82=D0=B8 =D1=85=D0=BB=D1=96=D0=B1",
        "DUE:20261229T120000|DTEND:20261229T120000|PRIORITY:1|STATUS:NEEDS ACTION|SUMMARY:Buy bread",
    ],
);

/// The 6220, 04.08: nothing in place of letters it can't write.
const P6220_0408: Words = (
    [
        "N;CHARSET=ISO-8859-1:M\u{fc}ller;J\u{f6}rg|X-IRMC-LUID:2|TEL;PREF;HOME;VOICE:030123456",
        "N:Weber;Anna|X-IRMC-LUID:3|TEL;PREF;CELL;VOICE:+491701234567|TEL;HOME;VOICE:+4930765432|\
         EMAIL:anna@example.com",
        "N:Smith, Jr.;John|X-IRMC-LUID:8|TEL;PREF;CELL;VOICE:5550301",
        "N:Lastonly|X-IRMC-LUID:7|TEL;PREF;CELL;VOICE:5550302",
        "N:Firstonly|X-IRMC-LUID:6|TEL;PREF;CELL;VOICE:5550303",
        "X-IRMC-LUID:5|TEL;PREF;CELL;VOICE:5550304",
        "N|X-IRMC-LUID:13|TEL;PREF;CELL;VOICE:5550305",
        "N;CHARSET=UTF-8:Maria \u{141}u\u{107};\u{17b}aneta|X-IRMC-LUID:12|TEL;PREF;WORK;VOICE:5550306|\
         NOTE:Company: Fabryka, Biuro",
        "N:Blaine  Wolfeschlegelsteinhausenbergerdorff;Hubert|X-IRMC-LUID:11|TEL;PREF;CELL;VOICE:5550307",
        "N:Kowalski;Jan|X-IRMC-LUID:10|TEL;PREF;CELL;VOICE:5550308",
        "N:Kowalski;Jan|X-IRMC-LUID:9|TEL;PREF;CELL;VOICE:5550309",
        "N:Tester;Ba|X-IRMC-LUID:31|TEL;PREF;CELL;VOICE:5551000",
    ],
    [
        "DTSTART:20261228T090000|DTEND:20261228T100000|SUMMARY;CHARSET=ISO-8859-1:Zahn\u{e4}rztin|DESCRIPTION:|\
         CATEGORIES:MEETING|LOCATION;CHARSET=ISO-8859-1:Hauptstra\u{df}e 5",
        "DTSTART:20261229T000000|DTEND:20261229T000000|SUMMARY:Holiday|DESCRIPTION:|CATEGORIES:MISCELLANEOUS",
        "DTSTART:20261230T180000|DTEND:20261230T190000|\
         SUMMARY:The meeting about the garden and the fence and who pays for the new gate in spring|DESCRIPTION:|\
         CATEGORIES:MEETING",
        "DUE:20020101T252500|PRIORITY:2|STATUS:ACTION|SUMMARY|DESCRIPTION:",
        "DUE:20261229T120000|PRIORITY:1|STATUS:ACTION|SUMMARY:Buy bread|DESCRIPTION:",
    ],
);

/// The 5140, 03.17.
const P5140: Words = (
    [
        "N;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:M=FCller;J=F6rg|X-IRMC-LUID:2|\
         TEL;PREF;HOME;VOICE:030123456",
        "N:Weber;Anna|X-IRMC-LUID:39|TEL;PREF;CELL;VOICE:+491701234567|TEL;HOME;VOICE:+4930765432|\
         EMAIL:anna@example.com",
        "N:Smith, Jr.;John|X-IRMC-LUID:13|TEL;PREF;CELL;VOICE:5550301",
        "N:Lastonly|X-IRMC-LUID:12|TEL;PREF;CELL;VOICE:5550302",
        "N:Firstonly|X-IRMC-LUID:11|TEL;PREF;CELL;VOICE:5550303",
        "N:|X-IRMC-LUID:10|TEL;PREF;CELL;VOICE:5550304",
        "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5=D1=82=D1=80=D0=B5=D0=|\
         =BD=D0=BA=D0=BE;=D0=9E=D0=BA=D1=81=D0=B0=D0=BD=D0=B0|X-IRMC-LUID:9|TEL;PREF;CELL;VOICE:5550305",
        "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Maria =C5=81u=C4=87;=C5=BBaneta|X-IRMC-LUID:8|\
         TEL;PREF;WORK;VOICE:5550306|NOTE:Company: Fabryka, Biuro",
        "N:Blaine  Wolfeschlegelsteinhausenbergerdorff;Hubert|X-IRMC-LUID:7|TEL;PREF;CELL;VOICE:5550307",
        "N:Kowalski;Jan|X-IRMC-LUID:6|TEL;PREF;CELL;VOICE:5550308",
        "N:Kowalski;Jan|X-IRMC-LUID:5|TEL;PREF;CELL;VOICE:5550309",
        "N:Tester;Ba|X-IRMC-LUID:38|TEL;PREF;CELL;VOICE:5551000",
    ],
    [
        "DTSTART:20261228T090000|DTEND:20261228T100000|CATEGORIES:MEETING|\
         SUMMARY;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:Zahn=E4rztin|\
         LOCATION;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:Hauptstra=DFe 5",
        "DTSTART:20261229T000000|DTEND:20261229T000000|CATEGORIES:MISCELLANEOUS|SUMMARY:Holiday",
        "DTSTART:20261230T180000|DTEND:20261230T190000|CATEGORIES:MEETING|\
         SUMMARY;ENCODING=QUOTED-PRINTABLE:The meeting about the garden and the fenc=|\
         e and who pays for the new gate in spring",
        "DUE:20020101T000000|DTEND:20020101T000000|PRIORITY:2|STATUS:NEEDS ACTION|\
         SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9A=D1=83=D0=BF=D0=B8=D1=|\
         =82=D0=B8 =D1=85=D0=BB=D1=96=D0=B1",
        "DUE:20261229T120000|DTEND:20261229T120000|PRIORITY:1|STATUS:NEEDS ACTION|SUMMARY:Buy bread",
    ],
);

/// The 3220, 06.22, and the 6020, 05.22: a line goes on after a space of theirs.
const P3220: Words = (
    [
        "N;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:M=FCller;J=F6rg|TEL;PREF;HOME;VOICE:030123456",
        "N:Weber;Anna|TEL;PREF;CELL;VOICE:+491701234567|TEL;HOME;VOICE:+4930765432|EMAIL:anna@example.com",
        "N:Smith, Jr.;John|TEL;PREF;CELL;VOICE:5550301",
        "N:Lastonly|TEL;PREF;CELL;VOICE:5550302",
        "N:Firstonly|TEL;PREF;CELL;VOICE:5550303",
        "N:|TEL;PREF;CELL;VOICE:5550304",
        "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5=D1=82=D1=80=D0=B5=D0=|\
         \x20=BD=D0=BA=D0=BE;=D0=9E=D0=BA=D1=81=D0=B0=D0=BD=D0=B0|TEL;PREF;CELL;VOICE:5550305",
        "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Maria =C5=81u=C4=87;=C5=BBaneta|TEL;PREF;WORK;VOICE:5550306|\
         NOTE:Company: Fabryka, Biuro",
        "N:Blaine  Wolfeschlegelsteinhausenbergerdorff;Hubert|TEL;PREF;CELL;VOICE:5550307",
        "N:Kowalski;Jan|TEL;PREF;CELL;VOICE:5550308",
        "N:Kowalski;Jan|TEL;PREF;CELL;VOICE:5550309",
        "N:Tester;Ba|TEL;PREF;CELL;VOICE:5551000",
    ],
    [
        "DTSTART:20261228T090000|DTEND:20261228T100000|CATEGORIES:MEETING|\
         SUMMARY;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:Zahn=E4rztin|\
         LOCATION;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:Hauptstra=DFe 5",
        "DTSTART:20261229T000000|DTEND:20261229T000000|CATEGORIES:MISCELLANEOUS|SUMMARY:Holiday",
        "DTSTART:20261230T180000|DTEND:20261230T190000|CATEGORIES:MEETING|\
         SUMMARY;ENCODING=QUOTED-PRINTABLE:The meeting about the garden and the fenc=|\
         \x20e and who pays for the new gate in spring",
        "PRIORITY:2|STATUS:NEEDS ACTION|\
         SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9A=D1=83=D0=BF=D0=B8=D1=|\
         \x20=82=D0=B8 =D1=85=D0=BB=D1=96=D0=B1",
        "DUE:20261229T120000|DTEND:20261229T120000|PRIORITY:1|STATUS:NEEDS ACTION|SUMMARY:Buy bread",
    ],
);

/// The 6610i, 04.40, and the 7250i, 05.41.
const P6610I: Words = (
    [
        "N;CHARSET=ISO-8859-1:M\u{fc}ller;J\u{f6}rg|X-IRMC-LUID:12|TEL;PREF;HOME;VOICE:030123456",
        "N:Weber;Anna|X-IRMC-LUID:11|TEL;PREF;CELL;VOICE:+491701234567|TEL;HOME;VOICE:+4930765432|\
         EMAIL:anna@example.com",
        "N:Smith, Jr.;John|X-IRMC-LUID:10|TEL;PREF;CELL;VOICE:5550301",
        "N:Lastonly|X-IRMC-LUID:9|TEL;PREF;CELL;VOICE:5550302",
        "N:Firstonly|X-IRMC-LUID:8|TEL;PREF;CELL;VOICE:5550303",
        "X-IRMC-LUID:7|TEL;PREF;CELL;VOICE:5550304",
        "N;CHARSET=ISO-8859-5:\u{bf}\u{d5}\u{e2}\u{e0}\u{d5}\u{dd}\u{da}\u{de};\u{be}\u{da}\u{e1}\u{d0}\u{dd}\u{d0}|\
         X-IRMC-LUID:6|TEL;PREF;CELL;VOICE:5550305",
        "N;CHARSET=UTF-8:Maria \u{141}u\u{107};\u{17b}aneta|X-IRMC-LUID:5|TEL;PREF;WORK;VOICE:5550306|\
         NOTE:Company: Fabryka, Biuro",
        "N:Blaine  Wolfeschlegelsteinhausenbergerdorff;Hubert|X-IRMC-LUID:4|TEL;PREF;CELL;VOICE:5550307",
        "N:Kowalski;Jan|X-IRMC-LUID:3|TEL;PREF;CELL;VOICE:5550308",
        "N:Kowalski;Jan|X-IRMC-LUID:2|TEL;PREF;CELL;VOICE:5550309",
        "N:Tester;Ba|X-IRMC-LUID:39|TEL;PREF;CELL;VOICE:5551000",
    ],
    [
        "DTSTART:20261228T090000|DTEND:20261228T100000|SUMMARY;CHARSET=ISO-8859-1:Zahn\u{e4}rztin|DESCRIPTION:|\
         CATEGORIES:MEETING|LOCATION;CHARSET=ISO-8859-1:Hauptstra\u{df}e 5",
        "DTSTART:20261229T000000|DTEND:20261229T000000|SUMMARY:Holiday|DESCRIPTION:|CATEGORIES:MISCELLANEOUS",
        "DTSTART:20261230T180000|DTEND:20261230T190000|\
         SUMMARY:The meeting about the garden and the fence and who pays for the new gate in spring|DESCRIPTION:|\
         CATEGORIES:MEETING",
        "DUE:20020101T252500|PRIORITY:2|STATUS:ACTION|\
         SUMMARY;CHARSET=ISO-8859-5:\u{ba}\u{e3}\u{df}\u{d8}\u{e2}\u{d8} \u{e5}\u{db}\u{f6}\u{d1}|DESCRIPTION:",
        "DUE:20261229T120000|PRIORITY:1|STATUS:ACTION|SUMMARY:Buy bread|DESCRIPTION:",
    ],
);

/// The 6230, 05.50.
const P6230: Words = (
    [
        "N;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:M=FCller;J=F6rg|TEL;PREF;HOME;VOICE:030123456",
        "N:Weber;Anna|TEL;PREF;CELL;VOICE:+491701234567|TEL;HOME;VOICE:+4930765432|EMAIL:anna@example.com",
        "N:Smith, Jr.;John|TEL;PREF;CELL;VOICE:5550301",
        "N:Lastonly|TEL;PREF;CELL;VOICE:5550302",
        "N:Firstonly|TEL;PREF;CELL;VOICE:5550303",
        "N:|TEL;PREF;CELL;VOICE:5550304",
        "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5=D1=82=D1=80=D0=B5=D0=|\
         =BD=D0=BA=D0=BE;=D0=9E=D0=BA=D1=81=D0=B0=D0=BD=D0=B0|TEL;PREF;CELL;VOICE:5550305",
        "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Maria =C5=81u=C4=87;=C5=BBaneta|TEL;PREF;WORK;VOICE:5550306|\
         NOTE:Company: Fabryka, Biuro",
        "N:Blaine  Wolfeschlegelsteinhausenbergerdorff;Hubert|TEL;PREF;CELL;VOICE:5550307",
        "N:Kowalski;Jan|TEL;PREF;CELL;VOICE:5550308",
        "N:Kowalski;Jan|TEL;PREF;CELL;VOICE:5550309",
        "N:Tester;Ba|TEL;PREF;CELL;VOICE:5551000",
    ],
    [
        "DTSTART:20261228T090000|DTEND:20261228T100000|CATEGORIES:MEETING|\
         SUMMARY;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:Zahn=E4rztin|\
         LOCATION;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:Hauptstra=DFe 5",
        "DTSTART:20261229T000000|DTEND:20261229T000000|CATEGORIES:MISCELLANEOUS|SUMMARY:Holiday",
        "DTSTART:20261230T180000|DTEND:20261230T190000|CATEGORIES:MEETING|\
         SUMMARY;ENCODING=QUOTED-PRINTABLE:The meeting about the garden and the fenc=|\
         e and who pays for the new gate in spring",
        "PRIORITY:2|STATUS:NEEDS ACTION|\
         SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9A=D1=83=D0=BF=D0=B8=D1=|\
         =82=D0=B8 =D1=85=D0=BB=D1=96=D0=B1",
        "DUE:20261229T120000|DTEND:20261229T120000|PRIORITY:1|STATUS:NEEDS ACTION|SUMMARY:Buy bread",
    ],
);

/// A list's entries as the phone or the service writes them: an octet above ASCII of the older character sets is the
/// character of its number here.
fn entries(list: &[&str]) -> Vec<Vec<u8>> {
    let line = |l: &str| -> Vec<u8> {
        let old = l.contains("CHARSET=ISO-8859");
        let octets = |c: char| c.encode_utf8(&mut [0; 4]).as_bytes().to_vec();
        let all = l
            .chars()
            .flat_map(|c| if old { vec![u8::try_from(c).unwrap()] } else { octets(c) });
        all.chain(*b"\r\n").collect()
    };
    let whole = |one: &&str| {
        let (head, end) = if one.contains("TEL;") {
            ("BEGIN:VCARD|VERSION:2.1", "END:VCARD")
        } else if one.contains("DTSTART:") {
            ("BEGIN:VCALENDAR|VERSION:1.0|BEGIN:VEVENT", "END:VEVENT|END:VCALENDAR")
        } else {
            ("BEGIN:VCALENDAR|VERSION:1.0|BEGIN:VTODO", "END:VTODO|END:VCALENDAR")
        };
        [head, *one, end]
            .into_iter()
            .flat_map(|p| p.split('|').flat_map(&line))
            .collect()
    };
    list.iter().map(whole).collect()
}

/// What the window shows of an entry: its name and numbers, or its words, what it is, when it begins and is due.
fn shown(i: usize, data: &[u8]) -> (String, Vec<String>, Option<EventKind>, [Option<When>; 2]) {
    if i == 0 {
        let c = vcard::read(data).remove(0).contact;
        // the phones move a second given name to the family's: its words in the alphabet's order
        let mut name: Vec<&str> = c.name.split_whitespace().collect();
        name.sort_unstable();
        let digits = |n: &str| n.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
        let numbers = c.numbers.iter().map(|n| digits(&n.number)).collect();
        return (name.join(" "), numbers, None, [None; 2]);
    }
    let c = vcal::read(data);
    match (c.events.first(), c.todos.first()) {
        (Some(e), _) => (e.text.clone(), vec![e.detail.clone()], Some(e.kind), [e.start, None]),
        (_, Some(t)) => (t.text.clone(), Vec::new(), None, [None, t.due]),
        _ => panic!("no entry"),
    }
}

/// One list, all but its last entry on both sides, the last sent in the session that is cut off; then the phone's words
/// for all of them, that session again, three more, and one that compares everything once more.
fn stays_one(i: usize, sent: &[&str], words: &[&str]) {
    let (ours, words) = (entries(sent), entries(words));
    let kind = ["text/x-vcard", "text/x-vcalendar"][i];
    let (mut s, mut p) = (Service::default(), Phone::default());
    p.keeps = i;
    let (last, first) = ours.split_last().unwrap();
    let all: Vec<(&str, &[u8])> = first.iter().map(|e| (kind, e.as_slice())).collect();
    assert_eq!(s.put(&all).ok(), u32::try_from(all.len()).ok());
    p.sync(&mut s, 200, 10);
    assert_eq!(s.put(&[(kind, last)]), Ok(1));
    p.cut = Some(Cut::Ours(9));
    p.sync(&mut s, 200, 10);
    p.cut = None;
    assert_eq!(p.entries.len(), ours.len());
    s.take_told();
    // the phone numbered them as they came
    for (id, word) in (1..).zip(&words) {
        p.entries.insert(id, word.clone());
    }
    let before = p.entries.clone();
    for (n, how) in [201, 200, 200, 200, 201].into_iter().enumerate() {
        if n == 4 {
            p.last.clear();
        }
        assert_eq!(p.sync(&mut s, 200, 10).0, how, "session {n}");
        assert_eq!(p.entries, before, "session {n}: the phone's");
        let told = s.take_told();
        let none = |t: &Told| [t.added, t.changed, t.deleted, t.sent, t.refused] == [0; 5];
        assert!(told.iter().all(none), "session {n}: {told:?}");
        let kept: Vec<&[u8]> = s.stores[i]
            .entries
            .iter()
            .filter(|e| !e.gone)
            .map(|e| e.data.as_slice())
            .collect();
        assert_eq!(kept.len(), ours.len(), "session {n}: the service's");
        for (a, b) in ours.iter().zip(kept) {
            let (a, b) = (shown(i, a), shown(i, b));
            if a.0.contains("Wolfeschlegel") {
                assert_eq!(
                    (b.0.as_str(), a.1),
                    ("Blaine Hubert Wolfeschlegelsteinhausenbergerdorff", b.1)
                );
            } else {
                assert_eq!(a, b, "session {n}");
            }
        }
    }
}

fn phone(words: Words) {
    stays_one(0, &CONTACTS, &words.0);
    stays_one(1, &DATES, &words.1);
}

#[test]
fn a_6220_doubles_nothing() {
    phone(P6220);
}

#[test]
fn an_older_6220_doubles_nothing() {
    phone(P6220_0408);
}

#[test]
fn a_5140_doubles_nothing() {
    phone(P5140);
}

#[test]
fn a_3220_doubles_nothing() {
    phone(P3220);
}

#[test]
fn a_6020_doubles_nothing() {
    phone(P3220);
}

#[test]
fn a_6610i_doubles_nothing() {
    phone(P6610I);
}

#[test]
fn a_7250i_doubles_nothing() {
    phone(P6610I);
}

#[test]
fn a_6230_doubles_nothing() {
    phone(P6230);
}
