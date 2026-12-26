// SPDX-License-Identifier: MPL-2.0

//! A file's contacts, calendar entries and to-dos apart, each as a phone takes it: a vCard 2.1 or a vCalendar 1.0 of
//! its own. What is in those formats already stays octet for octet; what is newer (vCard 3.0, iCalendar) is written
//! anew, a contact without its picture: an address book's is many times what a phone keeps.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::versit::{properties, readable};
use super::{Contact, NumberKind, plain, vcal, vcard};
use crate::kind::Kind;

/// What `file` holds, in order: each a [`Kind::VCard`] or a [`Kind::VCalendar`] with its octets. Empty where the file
/// is neither.
#[must_use]
pub fn split(file: &[u8]) -> Vec<(Kind, Vec<u8>)> {
    let file = file.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(file);
    let mut out = Vec::new();
    for card in blocks(file, b"VCARD") {
        if version(card).starts_with(b"2") {
            out.push((Kind::VCard, ended(card)));
        } else {
            let read = vcard::read(card);
            let name = name_parts(card);
            out.extend(
                read.iter()
                    .map(|c| (Kind::VCard, write_card(&c.contact, &name).into_bytes())),
            );
        }
    }
    for calendar in blocks(file, b"VCALENDAR") {
        if version(calendar).starts_with(b"1") {
            for what in [&b"VEVENT"[..], b"VTODO"] {
                for one in blocks(calendar, what) {
                    let mut all = b"BEGIN:VCALENDAR\r\nVERSION:1.0\r\n".to_vec();
                    all.extend_from_slice(&ended(one));
                    all.extend_from_slice(b"END:VCALENDAR\r\n");
                    out.push((Kind::VCalendar, all));
                }
            }
        } else {
            let c = vcal::read(calendar);
            let events = c.events.iter().filter_map(vcal::write_event);
            let all = events.chain(c.todos.iter().map(vcal::write_todo));
            out.extend(all.map(|t| (Kind::VCalendar, t.into_bytes())));
        }
    }
    out
}

/// `block` with an end of line.
fn ended(block: &[u8]) -> Vec<u8> {
    let mut b = block.to_vec();
    if !b.ends_with(b"\n") {
        b.extend_from_slice(b"\r\n");
    }
    b
}

/// Whether `line` is `word:what`, in any case.
fn is(line: &[u8], word: &[u8], what: &[u8]) -> bool {
    let mut halves = line.trim_ascii().splitn(2, |b| *b == b':');
    let mut same = |w: &[u8]| halves.next().is_some_and(|h| h.trim_ascii().eq_ignore_ascii_case(w));
    same(word) && same(what)
}

/// The outermost blocks from `BEGIN:what` to `END:what`, their ends of line with them.
fn blocks<'a>(file: &'a [u8], what: &[u8]) -> Vec<&'a [u8]> {
    let (mut out, mut from, mut depth, mut at) = (Vec::new(), 0usize, 0u32, 0usize);
    for line in file.split_inclusive(|b| *b == b'\n') {
        let end = at.saturating_add(line.len());
        if is(line, b"BEGIN", what) {
            if depth == 0 {
                from = at;
            }
            depth = depth.saturating_add(1);
        } else if is(line, b"END", what) && depth > 0 {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                out.extend(file.get(from..end));
            }
        }
        at = end;
    }
    out
}

/// The version a block says it is of.
fn version(block: &[u8]) -> &[u8] {
    block
        .split(|b| *b == b'\n')
        .find_map(|l| {
            let (name, v) = l.split_at_checked(8)?;
            name.eq_ignore_ascii_case(b"VERSION:").then(|| v.trim_ascii())
        })
        .unwrap_or(b"")
}

/// The family name and the given names in a newer card, which a phone keeps apart; both empty where it has none.
fn name_parts(card: &[u8]) -> [String; 2] {
    let lines = properties(&readable(card));
    let n = lines.iter().find(|p| p.name == "N").map(|p| p.parts(true));
    let n = n.unwrap_or_default();
    let part = |k: usize| n.get(k).map_or("", |p| p.trim());
    let given = format!("{} {}", part(1), part(2));
    [String::from(part(0)), String::from(given.trim())]
}

/// A contact as vCard 2.1, under its name's parts where there are any.
fn write_card(c: &Contact, [family, given]: &[String; 2]) -> String {
    let mut out = String::from("BEGIN:VCARD\r\nVERSION:2.1\r\n");
    if family.is_empty() && given.is_empty() {
        parts(&mut out, "N", &["", &c.name]);
    } else {
        parts(&mut out, "N", &[family, given]);
    }
    for n in &c.numbers {
        let kind = match n.kind {
            NumberKind::Mobile => "TEL;CELL",
            NumberKind::Home => "TEL;HOME;VOICE",
            NumberKind::Work => "TEL;WORK;VOICE",
            NumberKind::Fax => "TEL;FAX",
            NumberKind::General => "TEL;VOICE",
        };
        parts(&mut out, kind, &[&n.number]);
    }
    let lists = [("EMAIL;INTERNET", &c.emails), ("URL", &c.urls), ("NOTE", &c.notes)];
    for (name, list) in lists {
        for t in list {
            parts(&mut out, name, &[t]);
        }
    }
    for a in &c.addresses {
        parts(&mut out, "ADR;HOME", &["", "", a]);
    }
    out.push_str("END:VCARD\r\n");
    out
}

/// The property `name` with `values` between semicolons, where one says something: quoted where one needs it.
fn parts(out: &mut String, name: &str, values: &[&str]) {
    let values: Vec<String> = values.iter().map(|v| String::from(plain(v).trim())).collect();
    if values.iter().all(String::is_empty) {
        return;
    }
    let simple = |v: &String| {
        v.bytes()
            .all(|b| matches!(b, b' '..=b'~') && !matches!(b, b';' | b'\\' | b'='))
    };
    if values.iter().all(simple) {
        out.push_str(&format!("{name}:{}\r\n", values.join(";")));
        return;
    }
    let quoted: Vec<String> = values.iter().map(|v| vcal::quoted(&v.replace('\n', "\r\n"))).collect();
    out.push_str(&format!(
        "{name};CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:{}\r\n",
        quoted.join(";")
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(file: &str) -> Vec<String> {
        let all = split(file.as_bytes());
        all.into_iter().map(|(_, d)| String::from_utf8(d).unwrap()).collect()
    }

    #[test]
    fn a_phone_s_own_cards_stay_as_they_are() {
        let ann = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Virtanen;Ann\r\nTEL;CELL:100\r\nX-SOME:1\r\nEND:VCARD\r\n";
        // a card may hold another, an agent's; its last line may have no end
        let bob = "begin:vcard\nVersion:2.1\nN:Bob\nAGENT:\nBEGIN:VCARD\nN:Cid\nEND:VCARD\nEND:VCARD";
        assert_eq!(
            texts(&format!("\u{FEFF}{ann}junk\r\n{bob}")),
            [String::from(ann), format!("{bob}\r\n")]
        );
    }

    #[test]
    fn a_newer_card_is_written_for_a_phone() {
        let file = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:M\u{e4}kinen;Aino;Maria;;\r\nFN:Aino Maria M\u{e4}kinen\r\n\
             TEL;TYPE=CELL:+358 40 1\r\nTEL;TYPE=WORK,VOICE:09 2\r\nEMAIL:aino@example.com\r\n\
             NOTE:a\\, b\\nc\r\nPHOTO;ENCODING=b;TYPE=JPEG:/9j/4AAQ\r\nEND:VCARD\r\n\
             BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Shop\r\nTEL:5\r\nEND:VCARD\r\n";
        assert_eq!(
            texts(file),
            [
                "BEGIN:VCARD\r\nVERSION:2.1\r\n\
                 N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:M=C3=A4kinen;Aino Maria\r\n\
                 TEL;CELL:+358 40 1\r\nTEL;WORK;VOICE:09 2\r\nEMAIL;INTERNET:aino@example.com\r\n\
                 NOTE;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:a, b=0D=0Ac\r\nEND:VCARD\r\n",
                "BEGIN:VCARD\r\nVERSION:2.1\r\nN:;Shop\r\nTEL;VOICE:5\r\nEND:VCARD\r\n"
            ]
        );
    }

    #[test]
    fn a_calendar_comes_apart() {
        let old = "BEGIN:VCALENDAR\r\nVERSION:1.0\r\nTZ:+02\r\nBEGIN:VEVENT\r\nSUMMARY:One\r\nEND:VEVENT\r\n\
             BEGIN:VTODO\r\nSUMMARY:Two\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
        assert_eq!(
            texts(old),
            [
                "BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VEVENT\r\nSUMMARY:One\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
                "BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VTODO\r\nSUMMARY:Two\r\nEND:VTODO\r\nEND:VCALENDAR\r\n"
            ]
        );
        let new = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nDTSTART:20261207T103000\r\nSUMMARY:One\r\n\
             END:VEVENT\r\nEND:VCALENDAR\r\n";
        let all = split(new.as_bytes());
        assert_eq!((all.len(), all[0].0), (1, Kind::VCalendar));
        assert!(
            all[0]
                .1
                .starts_with(b"BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VEVENT\r\nSUMMARY:One\r\n")
        );
        assert!(split(b"\xFF\xD8 a picture").is_empty());
    }
}
