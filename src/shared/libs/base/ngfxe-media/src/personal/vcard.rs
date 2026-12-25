// SPDX-License-Identifier: MPL-2.0

//! Contacts as vCard 3.0 (RFC 2426), one card after another in one file, in UTF-8, as address books import it; and read
//! from it, and from vCard 2.1, which the phones themselves write.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::versit::{Property, properties, readable};
use super::{Contact, Number, NumberKind, fold, value};
use crate::kind::{Hint, Kind, sniff};

/// The cards of `contacts`, in order.
#[must_use]
pub fn write(contacts: &[Contact]) -> String {
    let mut out = String::new();
    for c in contacts {
        card(&mut out, c);
    }
    out
}

/// One card. The phone keeps a name as one text, so it is the given name and the card's title; a contact without one is
/// titled by its first number, since a card must have a name.
fn card(out: &mut String, c: &Contact) {
    let name = value(&c.name);
    let title = match c.numbers.first() {
        _ if !name.is_empty() => name.clone(),
        Some(n) => value(&n.number),
        None => c.emails.first().map(|e| value(e)).unwrap_or_default(),
    };
    fold(out, "BEGIN:VCARD");
    fold(out, "VERSION:3.0");
    fold(out, &format!("N:;{name};;;"));
    fold(out, &format!("FN:{title}"));
    for n in &c.numbers {
        let what = match n.kind {
            NumberKind::General => "VOICE",
            NumberKind::Mobile => "CELL",
            NumberKind::Home => "HOME,VOICE",
            NumberKind::Work => "WORK,VOICE",
            NumberKind::Fax => "FAX",
        };
        line(out, &format!("TEL;TYPE={what}"), &n.number);
    }
    for e in &c.emails {
        line(out, "EMAIL;TYPE=INTERNET", e);
    }
    for a in &c.addresses {
        // the phone keeps an address as one text: the street's place
        let a = value(a);
        if !a.is_empty() {
            fold(out, &format!("ADR:;;{a};;;;"));
        }
    }
    for u in &c.urls {
        line(out, "URL", u);
    }
    for u in &c.chats {
        line(out, "X-WV-ID", u);
    }
    for n in &c.notes {
        line(out, "NOTE", n);
    }
    line(out, "CATEGORIES", &c.group);
    if let Some(kind) = photo(&c.picture) {
        let data = ngfxe_bytes::base64::base64(&c.picture);
        fold(out, &format!("PHOTO;ENCODING=b;TYPE={kind}:{data}"));
    }
    fold(out, "END:VCARD");
}

/// The property `name` with `text` as its value, where that is not empty.
fn line(out: &mut String, name: &str, text: &str) {
    let v = value(text);
    if !v.is_empty() {
        fold(out, &format!("{name}:{v}"));
    }
}

/// The picture's type as a card names it; `None` for no picture, or one address books do not show.
fn photo(picture: &[u8]) -> Option<&'static str> {
    match sniff(picture, Hint::default()).kind {
        Kind::Jpeg => Some("JPEG"),
        Kind::Gif => Some("GIF"),
        Kind::Png => Some("PNG"),
        Kind::Bmp => Some("BMP"),
        _ => None,
    }
}

/// A card read: a contact, and what its writer knows it by.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Card {
    /// The writer's identity for the contact (`UID`); empty with none.
    pub uid: String,
    /// The contact; its place in the phone is not in a card.
    pub contact: Contact,
}

/// The cards in `file`, vCard 2.1 or 3.0, in order. It is lenient: what is unknown or not whole is passed over, and a
/// card that says nothing at all is left out.
///
/// The title of a job, the company, the birthday and other dates have no place of their own in a [`Contact`]: each is a
/// note with its name before it.
#[must_use]
pub fn read(file: &[u8]) -> Vec<Card> {
    let lines = properties(&readable(file));
    let mut out = Vec::new();
    let mut body: Vec<&Property> = Vec::new();
    // a card may hold another one, of an agent: that one is passed over
    let mut depth = 0u32;
    for p in &lines {
        let card = p.value.trim().eq_ignore_ascii_case("VCARD");
        match p.name.as_str() {
            "BEGIN" if card => {
                depth = depth.saturating_add(1);
                if depth == 1 {
                    body.clear();
                }
            }
            "END" if card => {
                if depth == 1 && body.iter().any(|p| p.name != "VERSION") {
                    out.push(one(&body));
                }
                depth = depth.saturating_sub(1);
            }
            _ if depth == 1 => body.push(p),
            _ => {}
        }
    }
    out
}

/// The properties of `file` as vCard 2.1 has them, for a phone of before 3.0 ([`Property::put`] writes them): the 6600
/// takes a card of 3.0, but not what kind its numbers are \[C:run\]. A file without a card of 3.0 keeps its own.
#[must_use]
pub fn older(file: &[u8]) -> Vec<Property> {
    let mut lines = properties(&readable(file));
    if lines.iter().any(newer) {
        for p in &mut lines {
            *p = p.older();
        }
    }
    lines
}

/// Whether `p` says that its card is of 3.0.
fn newer(p: &Property) -> bool {
    p.name == "VERSION" && p.value.trim().starts_with('3')
}

/// The card of these properties.
fn one(body: &[&Property]) -> Card {
    let newer = body.iter().any(|p| newer(p));
    let mut c = Contact::default();
    let (mut uid, mut title) = (String::new(), String::new());
    let mut others = Vec::new();
    for p in body {
        let whole = || String::from(p.whole(newer).trim());
        let list: Option<&mut Vec<String>> = match p.name.as_str() {
            "EMAIL" => Some(&mut c.emails),
            "URL" => Some(&mut c.urls),
            "X-WV-ID" => Some(&mut c.chats),
            "NOTE" => Some(&mut c.notes),
            _ => None,
        };
        if let Some(list) = list {
            list.extend(Some(whole()).filter(|t| !t.is_empty()));
            continue;
        }
        match p.name.as_str() {
            "UID" => uid = whole(),
            "FN" => title = whole(),
            "N" if c.name.is_empty() => c.name = spoken(&p.parts(newer)),
            "TEL" => {
                let n = Number {
                    kind: number_kind(p),
                    number: whole(),
                };
                if n.number.is_empty() {
                    continue;
                }
                let list = if p.says("PREF") { &mut c.numbers } else { &mut others };
                list.push(n);
            }
            "ADR" => {
                let a = joined(&p.parts(newer), ", ");
                c.addresses.extend(Some(a).filter(|a| !a.is_empty()));
            }
            "CATEGORIES" if c.group.is_empty() => c.group = whole(),
            "PHOTO" if c.picture.is_empty() && !p.says("URI") && !p.says("URL") => c.picture = p.octets(),
            name => {
                let what = match name {
                    "ORG" => "Company",
                    "TITLE" => "Job title",
                    "ROLE" => "Role",
                    "NICKNAME" => "Nickname",
                    "BDAY" => "Birthday",
                    _ => continue,
                };
                let t = joined(&p.parts(newer), ", ");
                if !t.is_empty() {
                    c.notes.push(format!("{what}: {t}"));
                }
            }
        }
    }
    // the preferred ones are first
    c.numbers.append(&mut others);
    if c.name.is_empty() {
        c.name = title;
    }
    Card { uid, contact: c }
}

/// A name as it is said, from its parts in a card's order: family, given, middle, before and after the name.
fn spoken(parts: &[String]) -> String {
    let order = [3, 1, 2, 0, 4];
    let words: Vec<String> = order.iter().filter_map(|k| parts.get(*k).cloned()).collect();
    joined(&words, " ")
}

/// The parts that say something, with `between` between them.
fn joined(parts: &[String], between: &str) -> String {
    let said: Vec<&str> = parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
    said.join(between)
}

/// What a `TEL` is.
fn number_kind(p: &Property) -> NumberKind {
    let kinds = [
        ("FAX", NumberKind::Fax),
        ("CELL", NumberKind::Mobile),
        ("HOME", NumberKind::Home),
        ("WORK", NumberKind::Work),
    ];
    kinds
        .iter()
        .find(|(w, _)| p.says(w))
        .map_or(NumberKind::General, |(_, k)| *k)
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use super::super::tests::sample;
    use super::*;

    #[test]
    fn a_contact_is_a_card() {
        let c = &sample().contacts.unwrap()[0];
        assert_eq!(
            write(core::slice::from_ref(c)),
            "BEGIN:VCARD\r\nVERSION:3.0\r\nN:;Ada Example;;;\r\nFN:Ada Example\r\nTEL;TYPE=CELL:+15550123\r\n\
             TEL;TYPE=HOME,VOICE:+15550124\r\nEMAIL;TYPE=INTERNET:ada@example.com\r\n\
             ADR:;;1 Test Street\\, Testville;;;;\r\nURL:http://example.com/\r\nNOTE:Met at the fair\\; likes tea\r\n\
             CATEGORIES:Family\r\nEND:VCARD\r\n"
        );
    }

    #[test]
    fn a_card_of_3_0_is_told_in_2_1() {
        let old = |new: &[u8]| {
            let mut out = String::new();
            for p in older(new) {
                p.put(&mut out);
            }
            out
        };
        let new = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Example\\;x;Ada;;;\r\nitem1.TEL;TYPE=cell,pref:1\r\n\
                   TEL;TYPE=WORK;TYPE=voice:2\r\nNOTE;LANGUAGE=en:a\\, b\\\\\\nJ\u{f6}rg=1\r\n\
                   URL:http://example.com/?a=b\r\nPHOTO;ENCODING=b;TYPE=GIF:R0lG\r\nEND:VCARD\r\n";
        let two = old(new.as_bytes());
        assert_eq!(
            two,
            "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Example\\;x;Ada;;;\r\nTEL;CELL;PREF:1\r\nTEL;WORK;VOICE:2\r\n\
             NOTE;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:a, b\\\\=0D=0AJ=C3=B6rg=3D1\r\nURL:http://example.com/?a=b\r\n\
             PHOTO;GIF;ENCODING=BASE64:\r\n R0lG\r\n\r\nEND:VCARD\r\n"
        );
        let (a, b) = (&read(new.as_bytes())[0], &read(two.as_bytes())[0]);
        assert_eq!(a.contact.numbers, b.contact.numbers);
        assert_eq!(
            (&a.contact.name, &a.contact.picture),
            (&b.contact.name, &b.contact.picture)
        );
        assert_eq!(b.contact.notes, ["a, b\\\r\nJ\u{f6}rg=1"]);
        assert_eq!(old(two.as_bytes()), two, "2.1 stays as it is");
        let long = old(format!("BEGIN:VCARD\nVERSION:3.0\nNOTE:{}\nEND:VCARD\n", "\u{e9}".repeat(40)).as_bytes());
        assert!(long.lines().all(|l| l.len() <= 76), "a long line goes on in the next");
        assert_eq!(read(long.as_bytes())[0].contact.notes, ["\u{e9}".repeat(40)]);
    }

    /// A value can neither end its line nor begin a property of its own.
    #[test]
    fn a_value_stays_in_its_line() {
        let c = Contact {
            name: "Eve\r\nTEL:666\nEND:VCARD".to_string(),
            notes: vec!["a\\b;c,d\u{7}\u{2028}e".to_string()],
            ..Contact::default()
        };
        assert_eq!(
            write(&[c]),
            "BEGIN:VCARD\r\nVERSION:3.0\r\nN:;Eve\\nTEL:666\\nEND:VCARD;;;\r\nFN:Eve\\nTEL:666\\nEND:VCARD\r\n\
             NOTE:a\\\\b\\;c\\,d\\ne\r\nEND:VCARD\r\n"
        );
    }

    /// Lines are folded at 75 octets, between characters; unfolded, the value is whole. A picture is carried as it is.
    #[test]
    fn long_lines_are_folded_between_characters() {
        let name = "é€\u{1F600}x".repeat(20);
        let mut picture = vec![0xFF, 0xD8, 0xFF, 0xE0];
        picture.resize(200, 7);
        picture.extend([0xFF, 0xD9]);
        let c = Contact {
            name: name.clone(),
            picture: picture.clone(),
            ..Contact::default()
        };
        let card = write(&[c]);
        assert!(card.split("\r\n").all(|l| l.len() <= 75), "{card}");
        let whole = card.replace("\r\n ", "");
        assert!(whole.contains(&format!("\r\nFN:{name}\r\n")));
        let photo = format!(
            "\r\nPHOTO;ENCODING=b;TYPE=JPEG:{}\r\n",
            ngfxe_bytes::base64::base64(&picture)
        );
        assert!(whole.contains(&photo));
    }

    /// A card always has a title: the name, the first number or the first address.
    #[test]
    fn a_card_has_a_title() {
        let mut c = Contact::default();
        c.emails.push("a@example.com".to_string());
        assert!(write(core::slice::from_ref(&c)).contains("\r\nFN:a@example.com\r\n"));
        c.numbers.push(Number {
            kind: NumberKind::Fax,
            number: "5550100".to_string(),
        });
        let card = write(&[c]);
        assert!(
            card.contains("\r\nN:;;;;\r\nFN:5550100\r\nTEL;TYPE=FAX:5550100\r\n"),
            "{card}"
        );
    }

    /// What is written is read back.
    #[test]
    fn a_card_written_is_read_back() {
        let mut picture = vec![0xFF, 0xD8, 0xFF, 0xE0];
        picture.resize(300, 7);
        picture.extend([0xFF, 0xD9]);
        let mut all = sample().contacts.unwrap();
        for c in &mut all {
            (c.keeper, c.location) = (super::super::Keeper::Phone, 0);
        }
        all[0].notes = vec!["a;b,c\\d\ne".to_string(), "\u{41e}\u{1F600}".repeat(40)];
        all[0].picture = picture;
        let read: Vec<Contact> = read(write(&all).as_bytes()).into_iter().map(|c| c.contact).collect();
        assert_eq!(read, all);
    }

    /// A card as a Symbian phone writes it.
    #[test]
    fn a_card_of_vcard_2_1() {
        let card = b"BEGIN:VCARD\r\nVERSION:2.1\r\nREV:20040102T030405Z\r\nUID:12-34-5\r\n\
            N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Ex=C3=A1mple;Ada;B.;Dr;\r\n\
            ORG:Tests;Unit\r\nTEL;WORK;VOICE:1\r\nTEL;CELL;PREF:2\r\nTEL;WORK;FAX:3\r\nTEL:4\r\nTEL;HOME:\r\n\
            ADR;HOME:;;1 Test Street;Testville;;01234;\r\nX-CLASS:private\r\nPHOTO;BASE64;JPEG:\r\n  QUJD\r\n  REVG\r\n\r\n\
            NOTE:C:\\new\\;x\r\nAGENT:\r\nBEGIN:VCARD\r\nVERSION:2.1\r\nN:Other\r\nEND:VCARD\r\nEND:VCARD\r\n\
            BEGIN:VCARD\r\nEND:VCARD\r\nBEGIN:VCARD\r\nVERSION:2.1\r\nUID:7\r\nFN:Bob\r\nEND:VCARD\r\n\
            BEGIN:VCARD\r\nN:not whole";
        let cards = read(card);
        let c = &cards[0].contact;
        assert_eq!((cards.len(), cards[0].uid.as_str()), (2, "12-34-5"));
        assert_eq!(c.name, "Dr Ada B. Ex\u{e1}mple");
        let numbers: Vec<_> = c.numbers.iter().map(|n| (n.number.as_str(), n.kind)).collect();
        assert_eq!(
            numbers,
            [
                ("2", NumberKind::Mobile),
                ("1", NumberKind::Work),
                ("3", NumberKind::Fax),
                ("4", NumberKind::General)
            ]
        );
        assert_eq!(c.addresses, ["1 Test Street, Testville, 01234"]);
        assert_eq!(c.notes, ["Company: Tests, Unit", "C:\\new;x"]);
        assert_eq!(c.picture, b"ABCDEF");
        assert_eq!((cards[1].uid.as_str(), cards[1].contact.name.as_str()), ("7", "Bob"));
    }
}
