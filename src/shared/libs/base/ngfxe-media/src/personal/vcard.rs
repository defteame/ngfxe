// SPDX-License-Identifier: MPL-2.0

//! Contacts as vCard 3.0 (RFC 2426), one card after another in one file, in UTF-8, as address books import it.

use alloc::format;
use alloc::string::String;

use super::{Contact, NumberKind, fold, value};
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
        c.numbers.push(super::super::Number {
            kind: NumberKind::Fax,
            number: "5550100".to_string(),
        });
        let card = write(&[c]);
        assert!(
            card.contains("\r\nN:;;;;\r\nFN:5550100\r\nTEL;TYPE=FAX:5550100\r\n"),
            "{card}"
        );
    }
}
