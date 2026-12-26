// SPDX-License-Identifier: MPL-2.0

//! What a person has on a SIM card: the contacts and the messages in the records of its files (EF_ADN and EF_SMS, 3GPP
//! 51.011 §10.5 \[C:doc\]), for a phone whose card is read as a file, with no service to ask.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_media::personal::{Contact, Keeper, MessageKind, Number, NumberKind, TextMessage};

use crate::{sms, text};

/// What follows a contact's name in its record: the number's length, its type, ten bytes of digits, and two places on the
/// card with more of it.
const AFTER_NAME: usize = 14;

/// The records of `file`, each of `len` bytes, with their places from 1.
fn records(file: &[u8], len: u8) -> impl Iterator<Item = (u16, &[u8])> {
    (1..).zip(file.chunks_exact(usize::from(len.max(1))))
}

/// Those of `read` that read, and how many do not.
fn counted<T>(read: impl Iterator<Item = Option<T>>) -> (Vec<T>, u32) {
    let (mut out, mut lost) = (Vec::new(), 0u32);
    for r in read {
        match r {
            Some(r) => out.push(r),
            None => lost = lost.saturating_add(1),
        }
    }
    (out, lost)
}

/// The contacts in `file`, whose records are of `len` bytes, and how many more there are that do not read.
#[must_use]
pub fn contacts(file: &[u8], len: u8) -> (Vec<Contact>, u32) {
    let used = records(file, len).filter(|(_, r)| r.iter().any(|b| *b != 0xFF));
    counted(used.map(|(location, r)| {
        let (name, rest) = r.split_at_checked(r.len().checked_sub(AFTER_NAME)?)?;
        // the bytes of its type and its digits; none where the contact has no number
        let number = match *rest.first()? {
            0 | 0xFF => String::new(),
            n => digits(rest.get(1..12)?.get(..usize::from(n))?),
        };
        let number = Some(number).filter(|n| !n.is_empty()).map(|number| Number {
            kind: NumberKind::General,
            number,
        });
        Some(Contact {
            keeper: Keeper::Sim,
            location,
            name: self::name(name),
            numbers: number.into_iter().collect(),
            ..Contact::default()
        })
    }))
}

/// A number in a contact's record: its type, then two digits a byte, up to the first that is none.
fn digits(b: &[u8]) -> String {
    let Some((kind, digits)) = b.split_first() else {
        return String::new();
    };
    let mut out = String::from(if kind & 0x70 == 0x10 { "+" } else { "" });
    let each = digits.iter().flat_map(|x| [x & 0x0F, x >> 4]);
    // the last three: a pause, any digit, and one that says the next is more than it is
    out.extend(each.map_while(|d| b"0123456789*#p?".get(usize::from(d)).map(|c| char::from(*c))));
    out
}

/// A name on the card (3GPP 51.011 annex B): letters of the GSM alphabet, a byte each, or UCS-2 in one of three forms, which
/// a first byte above the alphabet's says.
pub(crate) fn name(b: &[u8]) -> String {
    let ended = |b: &[u8]| b.iter().take_while(|b| **b != 0xFF).copied().collect::<Vec<u8>>();
    // bytes above the alphabet count from the form's base
    let based = |n: u8, base: u16, b: &[u8]| {
        let b = b.get(..usize::from(n)).unwrap_or(b);
        let mut out = String::new();
        for part in b.chunk_by(|a, b| (*a < 0x80) == (*b < 0x80)) {
            if part.first().is_some_and(|b| *b < 0x80) {
                out.push_str(&text::gsm8(part));
            } else {
                let units = part.iter().map(|b| base.wrapping_add(u16::from(b & 0x7F)));
                out.extend(char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
            }
        }
        out
    };
    match b {
        [0x80, rest @ ..] => {
            let units = rest.as_chunks::<2>().0;
            let used = units.iter().take_while(|u| **u != [0xFF; 2]).count();
            text::ucs2_to_nul(units.get(..used).unwrap_or_default().as_flattened())
        }
        [0x81, n, base, rest @ ..] => based(*n, u16::from(*base) << 7, rest),
        [0x82, n, hi, lo, rest @ ..] => based(*n, u16::from_be_bytes([*hi, *lo]), rest),
        b => text::gsm8(&ended(b)),
    }
}

/// The messages in `file`, whose records are of `len` bytes, as those of the folder `folder`, and how many more there are
/// that do not read.
#[must_use]
pub fn messages(file: &[u8], len: u8, folder: &str) -> (Vec<TextMessage>, u32) {
    // a record's first byte says whether there is a message in it, and which
    let used = records(file, len).filter_map(|(at, r)| r.split_first().map(|(is, r)| (at, *is, r)));
    counted(used.filter(|(_, is, _)| is & 1 == 1 && *is != 0xFF).map(|(at, is, r)| {
        let mut m = TextMessage {
            keeper: Keeper::Sim,
            folder: String::from(folder),
            location: at,
            unread: is & 7 == 3,
            kind: match is & 7 {
                5 => MessageKind::Sent,
                7 => MessageKind::Draft,
                _ => MessageKind::Received,
            },
            ..TextMessage::default()
        };
        // the number of the centre it went through, after its length
        let (centre, rest) = r.split_first()?;
        sms::network(&mut m, rest.get(usize::from(*centre)..)?)?;
        Some(m)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(name: &[u8], number: &[u8]) -> Vec<u8> {
        let mut r = Vec::from(name);
        r.resize(14, 0xFF);
        r.push(number.len() as u8);
        r.extend_from_slice(number);
        r.resize(28, 0xFF);
        r
    }

    #[test]
    fn a_card_s_contacts_are_there_with_their_places() {
        let file = [
            contact(b"Cy Card", &[0x91, 0x53, 0x58, 0x55, 0x10, 0x32]),
            Vec::from([0xFF; 28]),
            // no name; a pause and a code after the number
            contact(b"", &[0x81, 0x55, 0x05, 0xC1, 0x21, 0xF3]),
            // no number
            contact(b"\x02 100 \x1B\x65", &[]),
        ]
        .concat();
        let (all, lost) = contacts(&file, 28);
        let said: Vec<(u16, &str, &str)> = all
            .iter()
            .map(|c| (c.location, c.name.as_str(), c.numbers.first().map_or("", |n| &n.number)))
            .collect();
        assert_eq!(lost, 0);
        assert_eq!(
            said,
            [
                (1, "Cy Card", "+3585550123"),
                (3, "", "55501p123"),
                (4, "$ 100 \u{20AC}", "")
            ]
        );
        assert!(all.iter().all(|c| c.keeper == Keeper::Sim));
    }

    #[test]
    fn a_name_reads_in_each_of_its_forms() {
        for (b, name) in [
            (
                &[0x80, 0x04, 0x17, 0x04, 0x3E, 0x04, 0x4F, 0xFF, 0xFF, 0xFF][..],
                "\u{417}\u{43E}\u{44F}",
            ),
            (
                &[0x81, 0x05, 0x08, 0x97, 0xBE, 0xCF, 0x20, 0x31, 0xFF],
                "\u{417}\u{43E}\u{44F} 1",
            ),
            (&[0x82, 0x03, 0x04, 0x10, 0x87, 0x2E, 0xAE, 0xFF], "\u{417}.\u{43E}"),
            (&[0xFF; 4], ""),
            (&[0x81], ""),
        ] {
            assert_eq!(super::name(b), name, "{b:02X?}");
        }
    }

    fn message(is: u8, tpdu: &[u8]) -> Vec<u8> {
        let mut r = Vec::from([is, 5, 0x91, 0x51, 0x55, 0x10, 0x00]);
        r.extend_from_slice(tpdu);
        r.resize(176, 0xFF);
        r
    }

    #[test]
    fn a_card_s_messages_are_there_with_what_they_are() {
        let hello = [0xE8, 0x32, 0x9B, 0xFD, 0x06];
        let mut came = Vec::from([
            0x04, 7, 0x81, 0x55, 0x05, 0x21, 0xF3, 0, 0, 0x40, 0x10, 0x10, 0x90, 0x03, 0x00, 0x00, 5,
        ]);
        came.extend_from_slice(&hello);
        // with its own number for the network, and for how long it stays there
        let mut sent = Vec::from([0x11, 0, 7, 0x91, 0x53, 0x58, 0x55, 0xF0, 0, 8, 0xA7, 4, 0x04, 0x17]);
        sent.extend_from_slice(&[0x04, 0x3E]);
        let file = [
            message(3, &came),
            Vec::from([0; 176]),
            message(5, &sent),
            message(1, &came[..9]),
            Vec::from([0xFF; 176]),
        ]
        .concat();
        let (all, lost) = messages(&file, 176, "SIM messages");
        // the third has no time in it: what stands there is none
        assert_eq!((all.len(), lost), (2, 1));
        assert_eq!(
            (all[0].location, all[0].unread, all[0].number.as_str()),
            (1, true, "5550123")
        );
        assert_eq!((all[0].kind, all[0].text.as_str()), (MessageKind::Received, "hello"));
        assert_eq!(all[0].time.unwrap().spaced(), "2004-01-01 09:30:00");
        assert_eq!((all[1].location, all[1].number.as_str()), (3, "+3585550"));
        assert_eq!(
            (all[1].kind, all[1].text.as_str()),
            (MessageKind::Sent, "\u{417}\u{43E}")
        );
        assert_eq!((all[1].time, all[1].folder.as_str()), (None, "SIM messages"));
    }
}
