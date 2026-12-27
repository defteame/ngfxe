// SPDX-License-Identifier: MPL-2.0

//! Whether two entries of a store are the same contact, appointment, to-do or note, as a synchronisation that compares
//! everything asks. A phone gives an entry back in its own words: a name's parts in other places and a long one cut, a
//! letter with or without quoted-printable, a number without its spaces, a to-do with an end it hadn't, and a text in
//! letters it can't write as a property without a value \[C:run\]: `tests/session/phones.rs` has each one's.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_media::personal::versit::{Property, properties, readable};

use crate::service::NOTES;

/// The letters from which on a phone's shorter text or name is taken for a longer one it cut \[S\]. The phones keep 50
/// signs of a name \[C:run\].
const CUT: usize = 30;

/// What two entries of one store are to each other.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Alike {
    /// Nothing.
    No,
    /// They have a name or a number, or words or a beginning in common: the same entry if the phone's id says so too.
    Kin,
    /// The same.
    Same,
}

/// What the entries `a` and `b` of the store `i` are to each other. Two contacts are the same with the same name and a
/// number in common, or without any; two appointments with the same words and beginning, and the same end
/// where both have one; two to-dos with the same words, and the same due time where both have one; two notes with the
/// same text.
pub(crate) fn alike(i: usize, a: &[u8], b: &[u8]) -> Alike {
    let (same, kin) = if a == b {
        (true, true)
    } else if i == NOTES {
        (a.trim_ascii_end() == b.trim_ascii_end(), false)
    } else {
        match (Entry::of(a), Entry::of(b)) {
            (Entry::Contact(a), Entry::Contact(b)) => contacts(&a, &b),
            (Entry::Event(a), Entry::Event(b)) => dates(&a, &b, true),
            (Entry::ToDo(a), Entry::ToDo(b)) => dates(&a, &b, false),
            _ => (false, false),
        }
    };
    match (same, kin) {
        (true, _) => Alike::Same,
        (false, true) => Alike::Kin,
        (false, false) => Alike::No,
    }
}

/// Whether the phone's to-do `theirs` may be `ours`, of which it has kept no more of the due time than the day.
pub(crate) fn same_day(i: usize, ours: &[u8], theirs: &[u8]) -> bool {
    match (Entry::of(ours), Entry::of(theirs)) {
        _ if i == NOTES => false,
        (Entry::ToDo(a), Entry::ToDo(b)) => {
            let day = |a: &str, b: &str| !b.contains('T') && a.split_once('T').is_some_and(|(day, _)| day == b);
            let due = a.ends.as_deref().zip(b.ends.as_deref());
            a.said() && texts(a.words.as_deref(), b.words.as_deref()) && due.is_some_and(|(a, b)| day(a, b))
        }
        _ => false,
    }
}

/// Whether the entries `a` and `b` of the store `i` have the same name, or the same words.
pub(crate) fn called(i: usize, a: &[u8], b: &[u8]) -> bool {
    match (Entry::of(a), Entry::of(b)) {
        _ if i == NOTES => false,
        (Entry::Contact(a), Entry::Contact(b)) => a.said() && b.said() && names(a.name.as_deref(), b.name.as_deref()),
        (Entry::Event(a), Entry::Event(b)) | (Entry::ToDo(a), Entry::ToDo(b)) => {
            a.said() && b.said() && texts(a.words.as_deref(), b.words.as_deref())
        }
        _ => false,
    }
}

/// What of an entry is compared.
enum Entry {
    Contact(Contact),
    Event(Date),
    ToDo(Date),
}

struct Contact {
    /// The name's words in the alphabet's order, whichever part each is in; `None` where the phone can't write them.
    name: Option<Vec<String>>,
    /// The numbers' digits and signs.
    numbers: Vec<String>,
}

struct Date {
    /// The letters in their order; `None` where the phone can't write them.
    words: Option<Vec<char>>,
    begins: Option<String>,
    ends: Option<String>,
}

impl Contact {
    /// Whether it has a name.
    fn said(&self) -> bool {
        self.name.as_ref().is_some_and(|n| !n.is_empty())
    }
}

impl Date {
    /// Whether it has words.
    fn said(&self) -> bool {
        self.words.as_ref().is_some_and(|w| !w.is_empty())
    }
}

impl Entry {
    fn of(data: &[u8]) -> Entry {
        let data = readable(data);
        let all = properties(&data);
        let first = |name: &str| values(&all, name).into_iter().next();
        // the 6220's older software writes `N` and `SUMMARY` alone where they have letters it can't write [C:run]
        let unsaid = |n: &&str| data.lines().any(|l| l.trim_end().eq_ignore_ascii_case(n));
        let begins = |what: &str| values(&all, "BEGIN").iter().any(|v| v.eq_ignore_ascii_case(what));
        let between = |c: char| c.is_whitespace() || c == ';' || c == ',';
        // the words of the first of `names` that has any
        let words = |names: [&str; 2]| -> Option<Vec<String>> {
            let each =
                |t: String| -> Vec<String> { t.split(between).filter(|w| !w.is_empty()).map(String::from).collect() };
            let mut text = names.iter().filter_map(|n| first(n)).map(each);
            text.find(|t| !t.is_empty())
                .or_else(|| (!names.iter().any(unsaid)).then(Vec::new))
        };
        if begins("VCARD") {
            let mut name = words(["N", "FN"]);
            name.iter_mut().for_each(|n| n.sort_unstable());
            let numbers = values(&all, "TEL").iter().map(|n| digits(n)).collect();
            return Entry::Contact(Contact { name, numbers });
        }
        // without the spaces: a phone moves them about
        let words = words(["SUMMARY", "DESCRIPTION"]).map(|w| w.concat().chars().collect());
        // midnight is the day alone
        let time = |name: &str| {
            let t = first(name)?;
            let t = t.trim().trim_end_matches('Z');
            Some(String::from(t.strip_suffix("T000000").unwrap_or(t)))
        };
        if begins("VTODO") {
            Entry::ToDo(Date {
                words,
                begins: None,
                ends: time("DUE"),
            })
        } else {
            Entry::Event(Date {
                words,
                begins: time("DTSTART"),
                ends: time("DTEND"),
            })
        }
    }
}

/// A number's digits and signs.
fn digits(n: &str) -> String {
    n.chars()
        .filter(|c| c.is_alphanumeric() || "+*#".contains(*c))
        .collect()
}

/// Whether the phone can't write a text with these letters.
fn foreign(mut letters: impl Iterator<Item = char>) -> bool {
    letters.any(|c| c > '\u{FF}')
}

/// Whether two texts are the same: with the same letters, or the one the phone's cut of the other, or one in letters that
/// the phone can't write.
fn texts(a: Option<&[char]>, b: Option<&[char]>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let (long, short) = if a.len() < b.len() { (b, a) } else { (a, b) };
            a == b || (short.len() >= CUT && long.starts_with(short))
        }
        (Some(t), None) | (None, Some(t)) => foreign(t.iter().copied()),
        (None, None) => true,
    }
}

/// The same of two names: with the same words, or each word of the shorter, long enough to be cut, one of the longer's or
/// its beginning.
fn names(a: Option<&[String]>, b: Option<&[String]>) -> bool {
    let letters = |n: &[String]| n.iter().fold(0usize, |n, w| n.saturating_add(w.chars().count()));
    match (a, b) {
        (Some(a), Some(b)) => {
            let (long, short) = if letters(a) < letters(b) { (b, a) } else { (a, b) };
            let cut = || short.iter().all(|s| long.iter().any(|l| l.starts_with(s.as_str())));
            a == b || (letters(short) >= CUT && cut())
        }
        (Some(t), None) | (None, Some(t)) => foreign(t.iter().flat_map(|w| w.chars())),
        (None, None) => true,
    }
}

/// Whether two contacts are the same, and whether they have a name or a number in common.
fn contacts(a: &Contact, b: &Contact) -> (bool, bool) {
    let name = names(a.name.as_deref(), b.name.as_deref());
    let shared = a.numbers.iter().any(|n| b.numbers.contains(n));
    let named = name && a.said() && b.said();
    let alone = named && a.numbers.is_empty() && b.numbers.is_empty();
    ((name && shared) || alone, named || shared)
}

/// The phone's contact, appointment or to-do `theirs` with the service's own text, of `ours`, where the phone can't
/// write it. `None` where it writes all.
pub(crate) fn said(ours: &[u8], theirs: &[u8]) -> Option<Vec<u8>> {
    let silent = |p: &&[u8]| !name_of(p).is_empty() && p.trim_ascii_end() == name_of(p);
    let own = |p: &[u8]| blocks(ours).find(|o| !silent(o) && name_of(o).eq_ignore_ascii_case(name_of(p)));
    let all = blocks(theirs).flat_map(|p| Some(p).filter(silent).and_then(own).unwrap_or(p));
    blocks(theirs).any(|p| silent(&p)).then(|| all.copied().collect())
}

/// The phone's contact `theirs` with what the service's `ours`, the same one, has besides: numbers, e-mail addresses,
/// and what else the phone's has nothing of. `None` where there is nothing.
pub(crate) fn joined(ours: &[u8], theirs: &[u8]) -> Option<Vec<u8>> {
    let had = properties(&readable(theirs));
    let lacks = |p: &&[u8]| {
        let Some(p) = properties(&readable(p)).pop() else {
            return false;
        };
        let (v, has) = (p.text(), values(&had, &p.name));
        match p.name.as_str() {
            "BEGIN" | "VERSION" | "END" | "N" | "FN" | "UID" | "REV" | "PRODID" => false,
            "TEL" => !digits(&v).is_empty() && !has.iter().any(|h| digits(h) == digits(&v)),
            "EMAIL" => !v.trim().is_empty() && !has.iter().any(|h| h.trim().eq_ignore_ascii_case(v.trim())),
            n => !v.trim().is_empty() && !n.starts_with("X-") && has.is_empty(),
        }
    };
    let more: Vec<u8> = blocks(ours).filter(lacks).flatten().copied().collect();
    let end = |p: &&[u8]| name_of(p).eq_ignore_ascii_case(b"END");
    let card = blocks(theirs).filter(|p| !end(p)).chain([more.as_slice()]);
    (!more.is_empty()).then(|| card.chain(blocks(theirs).filter(end)).flatten().copied().collect())
}

/// Whether two appointments (`begins`: with a beginning) or to-dos are the same, and whether they have their words or
/// their beginning in common.
fn dates(a: &Date, b: &Date, begins: bool) -> (bool, bool) {
    let words = texts(a.words.as_deref(), b.words.as_deref());
    let begin = a.begins == b.begins;
    let ends = a.ends.is_none() || b.ends.is_none() || a.ends == b.ends;
    let nothing = !a.said() && !b.said() && a.begins.is_none();
    (
        words && begin && ends && !nothing,
        (words && a.said() && b.said()) || (begins && begin && a.begins.is_some()),
    )
}

/// The values of the property `name`, each as text. An empty one is left out.
fn values(all: &[Property], name: &str) -> Vec<String> {
    let named = all.iter().filter(|p| p.name == name);
    named.map(Property::text).filter(|t| !t.trim().is_empty()).collect()
}

/// The properties of a vCard or vCalendar as they are written, each with the lines it goes on over.
fn blocks(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = data;
    core::iter::from_fn(move || {
        let mut lines = rest.split_inclusive(|b| *b == b'\n').peekable();
        let mut one = lines.next()?.len();
        let how = rest.split(|b| *b == b':').next()?.to_ascii_uppercase();
        let quoted = how.windows(16).any(|w| w == b"QUOTED-PRINTABLE");
        while let Some(more) = lines.next_if(|m| {
            let soft = quoted && rest.get(..one).is_some_and(|l| l.trim_ascii_end().ends_with(b"="));
            soft || matches!(m.first(), Some(b' ' | b'\t'))
        }) {
            one = one.saturating_add(more.len());
        }
        let whole = rest.get(..one)?;
        rest = rest.get(one..)?;
        Some(whole)
    })
}

/// The name of a property as it is written.
fn name_of(property: &[u8]) -> &[u8] {
    let end = property.iter().position(|b| matches!(b, b':' | b';' | b'\r' | b'\n'));
    property.get(..end.unwrap_or(property.len())).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::String;

    use super::{Alike, alike};

    fn card(lines: &str) -> String {
        format!("BEGIN:VCARD\r\nVERSION:2.1\r\n{lines}\r\nEND:VCARD\r\n")
    }

    fn date(what: &str, lines: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:{what}\r\n{lines}\r\nEND:{what}\r\nEND:VCALENDAR\r\n")
    }

    #[test]
    fn a_contact_in_a_phones_words_is_the_same() {
        let is = |a: &str, b: &str| alike(0, card(a).as_bytes(), card(b).as_bytes());
        for (a, b, want) in [
            (
                "N:Ada\r\nTEL;CELL:5550100",
                "N:;Ada;;;\r\nTEL;VOICE;CELL:5550100",
                Alike::Same,
            ),
            (
                "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:M=C3=BCller;J=C3=B6rg\r\nTEL:030 123-456",
                "N;CHARSET=UTF-8:J\u{f6}rg M\u{fc}ller\r\nTEL:030123456",
                Alike::Same,
            ),
            (
                "N;ENCODING=QUOTED-PRINTABLE:We=\r\nber;An=6Ea\r\nTEL:1\r\nTEL:2",
                "N:Weber;Anna\r\nTEL:2\r\nTEL:1",
                Alike::Same,
            ),
            // a number that only one side has
            (
                "N:Weber;Anna\r\nTEL:1\r\nTEL:2",
                "N:Weber;Anna\r\nTEL:1\r\nTEL:3",
                Alike::Same,
            ),
            ("N:Weber;Anna\r\nTEL:1\r\nTEL:2", "N:Weber;Anna\r\nTEL:2", Alike::Same),
            ("N:Weber;Anna\r\nTEL:1\r\nTEL:2", "N:Weber;Anna\r\nTEL:1", Alike::Same),
            ("N:Weber;Anna\r\nTEL:1", "N:Weber;Anna\r\nTEL:2", Alike::Kin),
            // two of a family at one number
            ("N:Weber;Anna\r\nTEL:1", "N:Weber;Otto\r\nTEL:1", Alike::Kin),
            ("N:Weber;Anna\r\nTEL:1", "N:Weber\r\nTEL:1", Alike::Kin),
            ("N:Weber;Lena\r\nTEL:1", "N:Weber;Nela\r\nTEL:1", Alike::Kin),
            ("N:Weber;Anna", "N:Weber;Anna", Alike::Same),
            ("N:Weber;Anna", "N:Weber;Anna\r\nTEL:1", Alike::Kin),
            ("N:Ada\r\nTEL:1", "N:Bob\r\nTEL:2", Alike::No),
            ("EMAIL:a@example.com", "EMAIL:b@example.com", Alike::No),
            ("N:;;;;\r\nTEL:", "NOTE:x", Alike::No),
            ("N:;\r\nTEL:1", "TEL:1", Alike::Same),
            // a long name cut, a letter folded in two, and a name the phone can't write
            (
                "N:Wolfeschlegelsteinhausenbergerdorff;Hubert Blaine Adolph\r\nTEL:1",
                "N:Blaine  Wolfeschlegelsteinhausenbergerdorff;Hubert\r\nTEL:1",
                Alike::Same,
            ),
            (
                "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5;=D0=9E\r\nTEL:1",
                "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=\r\n =B5;=D0=9E\r\nTEL:1",
                Alike::Same,
            ),
            (
                "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=B5;=D0=9E\r\nTEL:1",
                "N\r\nTEL:1",
                Alike::Same,
            ),
            ("N:Weber;Anna\r\nTEL:1", "N\r\nTEL:1", Alike::Kin),
        ] {
            assert_eq!(is(a, b), want, "{a:?} {b:?}");
            assert_eq!(is(b, a), want, "{b:?} {a:?}");
        }
        // Latin-1, and a sign that isn't quoted-printable
        let latin = b"BEGIN:VCARD\r\nN:M\xFCller=\r\nTEL:1\r\nEND:VCARD\r\n";
        assert_eq!(alike(0, latin, card("N:M\u{fc}ller=\r\nTEL:1").as_bytes()), Alike::Same);
    }

    #[test]
    fn a_contact_both_have_keeps_what_either_has() {
        let join = |a: &str, b: &str| {
            let j = super::joined(card(a).as_bytes(), card(b).as_bytes());
            j.map(|j| String::from_utf8(j).unwrap())
        };
        assert_eq!(
            join(
                "N:Weber;Anna\r\nTEL;CELL:+49 1\r\nTEL;HOME:2\r\nEMAIL:A@example.com\r\nEMAIL:b@example.com\r\n\
                 NOTE;ENCODING=QUOTED-PRINTABLE:Milk=\r\n, bread\r\nURL:http://a.example/\r\nX-CLASS:private",
                "N:Weber;Anna;;;\r\nTEL;PREF;CELL:+491\r\nTEL:3\r\nEMAIL:a@example.com\r\nURL:http://b.example/",
            ),
            Some(card(
                "N:Weber;Anna;;;\r\nTEL;PREF;CELL:+491\r\nTEL:3\r\nEMAIL:a@example.com\r\nURL:http://b.example/\r\n\
                 TEL;HOME:2\r\nEMAIL:b@example.com\r\nNOTE;ENCODING=QUOTED-PRINTABLE:Milk=\r\n, bread",
            ))
        );
        assert_eq!(join("N:Ann\r\nTEL:1", "N:Ann;\r\nTEL:1\r\nTEL:2"), None);
    }

    #[test]
    fn what_the_phone_cannot_write_stays() {
        let ours = card("N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=\r\n=B5;=D0=9E\r\nTEL:1");
        let with = |theirs: &str| super::said(ours.as_bytes(), card(theirs).as_bytes());
        let want =
            card("N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=9F=D0=\r\n=B5;=D0=9E\r\nX-IRMC-LUID:5\r\nTEL;CELL:2");
        assert_eq!(with("N\r\nX-IRMC-LUID:5\r\nTEL;CELL:2"), Some(want.into_bytes()));
        assert_eq!(with("N:\r\nTEL;CELL:2"), None, "an empty name is one");
        let none = card("TITLE\r\nTEL:1");
        assert_eq!(
            super::said(ours.as_bytes(), none.as_bytes()),
            Some(none.clone().into_bytes())
        );
    }

    #[test]
    fn a_date_in_a_phones_words_is_the_same() {
        let long = "The meeting about the garden and the fence";
        let of = |what: &str, a: &str, b: &str| alike(1, date(what, a).as_bytes(), date(what, b).as_bytes());
        for (what, a, b, want) in [
            (
                "VEVENT",
                "SUMMARY:Dentist\r\nDTSTART:20261228T090000",
                "SUMMARY: Dentist \r\nDTSTART:20261228T090000Z\r\nDTEND:20261228T100000",
                Alike::Same,
            ),
            (
                "VEVENT",
                "SUMMARY:Party\r\nDTSTART:20261228",
                "DTSTART:20261228T000000\r\nDESCRIPTION:Party",
                Alike::Same,
            ),
            (
                "VEVENT",
                "SUMMARY:Party\r\nDTSTART:20261228",
                "SUMMARY:Party\r\nDTSTART:20261229",
                Alike::Kin,
            ),
            (
                "VEVENT",
                "SUMMARY:Party\r\nDTSTART:20261228",
                "SUMMARY:Lunch\r\nDTSTART:20261228",
                Alike::Kin,
            ),
            (
                "VEVENT",
                "SUMMARY:Party\r\nDTSTART:20261228",
                "SUMMARY:Lunch\r\nDTSTART:20261229",
                Alike::No,
            ),
            // each has an end of its own
            (
                "VEVENT",
                "SUMMARY:Party\r\nDTSTART:1\r\nDTEND:2",
                "SUMMARY:Party\r\nDTSTART:1\r\nDTEND:3",
                Alike::Kin,
            ),
            // the phone gives a to-do an end, a beginning and a due time
            (
                "VTODO",
                "SUMMARY:Stamps",
                "SUMMARY:Stamps\r\nDTSTART:1\r\nDTEND:2\r\nDUE:2",
                Alike::Same,
            ),
            (
                "VTODO",
                "SUMMARY:Stamps\r\nDUE:1",
                "SUMMARY:Stamps\r\nDUE:2",
                Alike::Kin,
            ),
            ("VTODO", "SUMMARY:Stamps", "SUMMARY:Bread", Alike::No),
            // in letters the phone can't write
            (
                "VTODO",
                "SUMMARY;CHARSET=UTF-8:\u{425}\u{43b}\u{456}\u{431}",
                "DUE:20020101T252500\r\nSUMMARY\r\nDESCRIPTION:",
                Alike::Same,
            ),
            ("VTODO", "SUMMARY:Stamps", "SUMMARY\r\nDESCRIPTION:", Alike::No),
        ] {
            assert_eq!(of(what, a, b), want, "{what} {a:?} {b:?}");
            assert_eq!(of(what, b, a), want, "{what} {b:?} {a:?}");
        }
        // a long text the phone cut, and one folded over two lines
        let (whole, cut) = (
            format!("SUMMARY:{long}\r\nDTSTART:1"),
            format!("SUMMARY:{}\r\nDTSTART:1", &long[..40]),
        );
        assert_eq!(of("VEVENT", &whole, &cut), Alike::Same);
        let folded = format!("SUMMARY:{}\r\n {}\r\nDTSTART:1", &long[..11], &long[11..]);
        assert_eq!(of("VEVENT", &whole, &folded), Alike::Same);
        assert_eq!(
            of("VEVENT", "SUMMARY:Call Ann\r\nDTSTART:1", "SUMMARY:Call\r\nDTSTART:1"),
            Alike::Kin
        );
        let (event, to_do) = (date("VEVENT", "SUMMARY:Stamps"), date("VTODO", "SUMMARY:Stamps"));
        assert_eq!(alike(1, event.as_bytes(), to_do.as_bytes()), Alike::No);
    }

    #[test]
    fn a_note_is_the_same_with_its_text() {
        assert_eq!(alike(2, b"Milk", b"Milk\r\n"), Alike::Same);
        assert_eq!(alike(2, b"Milk", b"Milk and bread"), Alike::No);
    }
}
