// SPDX-License-Identifier: MPL-2.0

//! The contacts in a phone's own memory, for a phone that must not be asked for them: the records it keeps them in, read
//! as they lie in its flash. This is the older of the family's record stores, whose pages open with `PMMCAT`; its grammar
//! is `ngfxe_fw_write::pmmcat`'s, which writes it, and this reader is written apart from it from the stores the phones
//! themselves write \[C:run\]. Everything is big-endian:
//!
//! * a page starts on an 8 KiB granule and is an erase block of the flash, 64 KiB at the most: `F0F0`, its state, and once
//!   it has records `0002`, `PMMCAT`, and their form at `+0x18`; the records from `+0x20`. The state says whether the page
//!   is spare, filled, in use or emptied into another, which its records say themselves;
//! * a record of form 3: its status, its id, its sub-index, its link, its length (`u16`), where the next one starts in the
//!   page (`u16`), and its payload. The link is `FF`; else the record ends with the page, and the rest of it is the record
//!   of id 0 whose sub-index the link is;
//! * a status loses bits as the record's life goes on: `FE` and `FC` while it is written, `F4` once it is there; `D4` while
//!   it is copied into another page, which leaves it good, and `94` after; `A4` once a new one has replaced it;
//! * a contact is a record of id 13, and its place the sub-index from 1. An empty place is a record too, so the places
//!   follow each other without a gap. Its payload: how many digits its number has, fifteen bytes of them, two a byte, the
//!   first in the high half; a byte that is 1; and sixteen of its name in one of the SIM card's forms (`sim::name`).
//!   What follows the end of either is left over from another. These phones keep neither a number's kind nor a caller
//!   group there.
//!
//! The phone writes while it runs: a record's new copy is there before the old one goes. So each contact is read as it was
//! or as it is; where the two are there and differ, or a part is missing, nothing is read, and a moment later it can be.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::be_u16;
use ngfxe_media::personal::{Contact, Keeper, Number, NumberKind};

use crate::sim;

/// What the pages start on.
const GRANULE: usize = 0x2000;
/// How a page starts.
const PAGE: [u8; 2] = [0xF0; 2];
/// Where a page with records has its tag, and the tag.
const TAG: (usize, [u8; 8]) = (4, *b"\x00\x02PMMCAT");
/// Where a page says its records' form, and the form this reads.
const FORM: (usize, u16) = (0x18, 3);
/// Where a page's records start.
const RECORDS: usize = 0x20;
/// The length of a record's header.
const HEADER: usize = 8;

/// The status of a live record.
const LIVE: u8 = 0xF4;
/// The status of one that is being copied into another page.
const COPIED: u8 = 0xD4;
/// The link of a record that is whole.
const WHOLE: u8 = 0xFF;
/// The id of a record that is the rest of another.
const REST: u8 = 0;
/// The id of a contact's.
const CONTACT: u8 = 13;

/// How many digits a contact's number has at the most.
const DIGITS: usize = 30;

/// A live record.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Record<'a> {
    link: u8,
    payload: &'a [u8],
}

/// Live records by their sub-indices, with the copies of each.
type Copies<'a> = BTreeMap<u8, Vec<Record<'a>>>;

/// The live records a contact is kept in: its own, and the rests of records.
#[derive(Default)]
struct Live<'a> {
    contacts: Copies<'a>,
    rests: Copies<'a>,
}

/// The records of the page `page` starts with, into `live`; where they end.
fn records<'a>(page: &'a [u8], live: &mut Live<'a>) -> Option<usize> {
    let mut at = RECORDS;
    // the page's end is the next one's start, or the end of them all
    while let Some(head) = page
        .get(at..)
        .filter(|r| !(at.is_multiple_of(GRANULE) && r.starts_with(&PAGE)))
    {
        let &[status, id, sub, link, ..] = head else { break };
        if status == 0xFF {
            break;
        }
        let (len, next) = (usize::from(be_u16(head, 4)?), be_u16(head, 6)?);
        let payload = head.get(HEADER..HEADER + len)?;
        at += HEADER + len;
        // the last record of a page of 64 KiB says 0
        if usize::from(next) != at & 0xFFFF {
            return None;
        }
        if !matches!(status, LIVE | COPIED) {
            continue;
        }
        let of = match id {
            CONTACT => &mut live.contacts,
            REST => &mut live.rests,
            _ => continue,
        };
        of.entry(sub).or_default().push(Record { link, payload });
    }
    Some(at)
}

/// The live records in `area`.
fn live(area: &[u8]) -> Option<Live<'_>> {
    let mut live = Live::default();
    let mut at = 0;
    while let Some(page) = area.get(at..).filter(|p| !p.is_empty()) {
        let mut end = 0;
        if page.starts_with(&PAGE) && page.get(TAG.0..).is_some_and(|p| p.starts_with(&TAG.1)) {
            be_u16(page, FORM.0).filter(|f| *f == FORM.1)?;
            end = records(page, &mut live)?;
        }
        at += end.max(1).next_multiple_of(GRANULE);
    }
    Some(live)
}

/// The whole payload of the record whose copies are `first`; `None`: they differ, or a rest is not there.
fn whole(live: &Live, first: &[Record]) -> Option<Vec<u8>> {
    let mut each = first.iter().map(|r| joined(live, *r));
    let one = each.next()??;
    each.all(|other| other.as_ref() == Some(&one)).then_some(one)
}

/// A record's payload and the rests it goes on in.
fn joined(live: &Live, first: Record) -> Option<Vec<u8>> {
    let mut out = Vec::from(first.payload);
    let mut link = first.link;
    // no record is in more pieces than there are sub-indices
    for _ in 0..=u8::MAX {
        if link == WHOLE {
            return Some(out);
        }
        let [rest, more @ ..] = live.rests.get(&link)?.as_slice() else {
            return None;
        };
        if more.iter().any(|r| r != rest) {
            return None;
        }
        out.extend_from_slice(rest.payload);
        link = rest.link;
    }
    None
}

/// A number's digits. 0 is what the phone gives a PC as a stroke: a sign it was given and has no digit for.
fn digits(count: usize, b: &[u8]) -> Option<String> {
    let each = b.iter().flat_map(|x| [x >> 4, x & 0x0F]).take(count);
    each.map(|d| b"/1234567890*#pw+".get(usize::from(d)).map(|c| char::from(*c)))
        .collect()
}

/// The contact at `location` whose record is `b`; the empty place is one with no name and no number. `None`: it does not
/// read.
fn contact(location: u16, b: &[u8]) -> Option<Contact> {
    let count = usize::from(*b.first()?);
    if count > DIGITS {
        return None;
    }
    let number = digits(count, b.get(1..16)?)?;
    Some(Contact {
        keeper: Keeper::Phone,
        location,
        name: sim::name(b.get(17..33)?),
        numbers: (!number.is_empty())
            .then_some(Number {
                kind: NumberKind::General,
                number,
            })
            .into_iter()
            .collect(),
        ..Contact::default()
    })
}

/// The contacts in `area`, the pages of a phone's store, and how many more there are that do not read. `None`: the phone is
/// changing them, or it is no such store.
#[must_use]
pub fn contacts(area: &[u8]) -> Option<(Vec<Contact>, u32)> {
    let live = live(area)?;
    let (mut out, mut lost, mut places) = (Vec::new(), 0u32, 0u16);
    for (sub, copies) in &live.contacts {
        if u16::from(*sub) != places {
            return None;
        }
        places += 1;
        match contact(places, &whole(&live, copies)?) {
            Some(c) if c.name.is_empty() && c.numbers.is_empty() => {}
            Some(c) => out.push(c),
            None => lost += 1,
        }
    }
    (places > 0).then_some((out, lost))
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    const PLUS: u8 = 0x0F;

    /// A contact's payload: its number's digits, and its name as the phone keeps it.
    fn one(digits: &[u8], name: &[u8]) -> Vec<u8> {
        let mut b = vec![digits.len() as u8];
        b.extend(digits.chunks(2).map(|d| d[0] << 4 | d.get(1).unwrap_or(&0)));
        b.resize(16, 0);
        b.push(1);
        b.extend_from_slice(name);
        // what is left over from a longer name
        b.push(0xFF);
        b.resize(33, b'z');
        b
    }

    fn empty() -> Vec<u8> {
        one(&[], b"")
    }

    type Parts<'a> = (u8, u8, u8, u8, &'a [u8]);

    /// A page of `len` bytes in use with `records` in it: their status, id, sub-index, link and payload.
    fn page(len: usize, records: &[Parts]) -> Vec<u8> {
        let mut b = [&PAGE[..], &[0xFF, 0xF8], &TAG.1].concat();
        b.resize(FORM.0, 0);
        b.extend_from_slice(&[0, 3]);
        b.resize(RECORDS, 0);
        for (status, id, sub, link, payload) in records {
            b.extend_from_slice(&[*status, *id, *sub, *link]);
            b.extend_from_slice(&(payload.len() as u16).to_be_bytes());
            let next = (b.len() + 2 + payload.len()) as u16;
            b.extend_from_slice(&next.to_be_bytes());
            b.extend_from_slice(payload);
        }
        assert!(b.len() <= len, "the page has room");
        b.resize(len, 0xFF);
        b
    }

    /// The contacts: the place, the name and the number of each; and how many do not read.
    type Said = (Vec<(u16, String, String)>, u32);

    fn said(area: &[u8]) -> Option<Said> {
        let (all, lost) = contacts(area)?;
        let each = all.into_iter().map(|c| {
            assert_eq!(c.keeper, Keeper::Phone);
            (c.location, c.name, c.numbers.into_iter().map(|n| n.number).collect())
        });
        Some((each.collect(), lost))
    }

    #[test]
    fn the_contacts_are_there_with_their_places() {
        let area = [
            // another's record of the same sub-index
            page(
                0x1_0000,
                &[
                    (LIVE, 36, 0, WHOLE, b"other"),
                    (LIVE, CONTACT, 2, WHOLE, &one(&[], b"No number")),
                ],
            ),
            [&PAGE[..], &[0xFF, 0xFE], &vec![0xFF; 0xFFFC]].concat(),
            page(
                0x1_0000,
                &[
                    (LIVE, CONTACT, 0, WHOLE, &one(&[PLUS, 3, 5, 8, 10, 11, 12], b"Ann")),
                    (LIVE, CONTACT, 1, WHOLE, &empty()),
                    (LIVE, CONTACT, 3, WHOLE, &one(&[1, 0], b"")),
                    (
                        LIVE,
                        CONTACT,
                        4,
                        WHOLE,
                        &one(&[13, 14], &[0x80, 0x04, 0x17, 0x04, 0x3E, 0x04, 0x4F, 0xFF]),
                    ),
                    // sixteen letters, with no end after them
                    (LIVE, CONTACT, 5, WHOLE, &one(&[2], b"Sixteen letters.")),
                    // more digits than there is room for
                    (LIVE, CONTACT, 6, WHOLE, &[31; 33]),
                ],
            ),
        ]
        .concat();
        let each = [
            (1, "Ann", "+3580*#"),
            (3, "No number", ""),
            (4, "", "1/"),
            (5, "\u{417}\u{43E}\u{44F}", "pw"),
            (6, "Sixteen letters.", "2"),
        ];
        let each = each.map(|(at, name, number)| (at, name.into(), number.into()));
        assert_eq!(said(&area), Some((each.into(), 1)));
    }

    #[test]
    fn a_contact_goes_on_in_another_page() {
        let ann = one(&[5, 5, 5], b"Ann");
        let (first, rest) = ann.split_at(8);
        let (second, third) = rest.split_at(5);
        // the first page is full to its last byte
        let fill = vec![0; GRANULE - RECORDS - HEADER - HEADER - first.len()];
        let pages = [
            page(GRANULE, &[(LIVE, 20, 0, WHOLE, &fill), (LIVE, CONTACT, 0, 4, first)]),
            page(GRANULE, &[(LIVE, REST, 9, WHOLE, third), (LIVE, REST, 4, 9, second)]),
        ];
        let all = Some((vec![(1, "Ann".into(), "555".into())], 0));
        assert_eq!(said(&pages.concat()), all);
        // two rests of one number that differ: which is its own is not known yet; of a number nobody asks for it is no matter
        let more = page(GRANULE, &[(LIVE, REST, 7, WHOLE, b"a"), (LIVE, REST, 7, WHOLE, b"b")]);
        assert_eq!(said(&[pages.concat(), more].concat()), all);
        let more = page(GRANULE, &[(LIVE, REST, 9, WHOLE, b"b")]);
        assert_eq!(said(&[pages.concat(), more].concat()), None);
        assert_eq!(said(&pages[0]), None, "its rest is not there");
        let round = page(GRANULE, &[(LIVE, CONTACT, 0, 1, b""), (LIVE, REST, 1, 1, b"")]);
        assert_eq!(said(&round), None);
    }

    #[test]
    fn a_contact_being_changed_is_the_old_one_or_the_new_one_or_none() {
        let (old, new) = (one(&[1], b"Old"), one(&[2], b"New"));
        // the first page's state, and the status of the contact in it; another page after it
        let with = |state: u8, status: u8, more: &[Parts]| {
            let two = (LIVE, CONTACT, 1, WHOLE, &empty()[..]);
            let mut first = page(GRANULE, &[two, (status, CONTACT, 0, WHOLE, &old)]);
            first[3] = state;
            said(&[first, page(GRANULE, more)].concat())
        };
        let is = |name: &str, number: &str| Some((vec![(1, name.into(), number.into())], 0));
        let (was, now) = (is("Old", "1"), is("New", "2"));
        for writing in [0xFE, 0xFC] {
            assert_eq!(with(0xF8, LIVE, &[(writing, CONTACT, 0, WHOLE, &new)]), was);
        }
        assert_eq!(
            with(0xF8, LIVE, &[(LIVE, CONTACT, 0, WHOLE, &new)]),
            None,
            "both are there"
        );
        assert_eq!(with(0xF8, 0xA4, &[(LIVE, CONTACT, 0, WHOLE, &new)]), now);
        // a page emptied into another: the record there is good until its copy is
        assert_eq!(with(0xE8, COPIED, &[(0xFC, CONTACT, 0, WHOLE, &old)]), was);
        assert_eq!(with(0xE8, COPIED, &[(LIVE, CONTACT, 0, WHOLE, &old)]), was);
        assert_eq!(with(0xE8, 0x94, &[(LIVE, CONTACT, 0, WHOLE, &old)]), was);
        assert_eq!(with(0xE8, 0x94, &[(LIVE, CONTACT, 0, WHOLE, &new)]), now);
        // a place that is missing; and what was retired for good is no place
        assert_eq!(with(0xF8, LIVE, &[(LIVE, CONTACT, 3, WHOLE, &old)]), None);
        assert_eq!(with(0xF8, LIVE, &[(0xB4, CONTACT, 3, WHOLE, &old)]), was);
    }

    #[test]
    fn what_is_no_store_is_none() {
        let good = page(GRANULE, &[(LIVE, CONTACT, 0, WHOLE, &one(&[1], b"Ann"))]);
        assert!(said(&good).is_some());
        let change = |at: usize, to: u8| {
            let mut b = good.clone();
            b[at] = to;
            said(&b)
        };
        assert_eq!(change(FORM.0 + 1, 2), None, "another form of records");
        assert_eq!(change(TAG.0 + 2, b'Q'), None, "another tag");
        assert_eq!(
            change(RECORDS + 7, 0),
            None,
            "the next record is not where this one ends"
        );
        assert_eq!(change(RECORDS + 4, 0xFF), None, "longer than the page");
        for none in [&[][..], &[0xFF; 0x4000], &[0; 0x4000], &page(GRANULE, &[])] {
            assert_eq!(said(none), None);
        }
        for end in 0..RECORDS + HEADER + 33 {
            assert_eq!(said(&good[..end]), None, "{end}");
        }
    }
}
