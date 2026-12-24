// SPDX-License-Identifier: MPL-2.0

//! The phonebook's messages (resource `0x03`): the contacts of the phone and of its SIM card, the caller groups and the
//! call lists, which the phones keep as memories of one service.
//!
//! An entry is a list of blocks: a kind, its length over four bytes and all, a running number and the data. The kinds and
//! their layouts are gnokii's and Gammu's \[R\], each read back from entries written over the cable on 6220 06.34, 6610i
//! 04.40, 7250i 05.41, 3220 06.22 and 5140 03.17 \[C:run\]. Numbers are big-endian, text UCS-2 ending at its first NUL.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{be_u16, be_u32};
use ngfxe_media::personal::{Call, CallList, Contact, Keeper, Number, NumberKind, When};

use crate::{isi, text};

/// The phonebook's resource (the FBUS frame's type).
pub const PN_PHONEBOOK: u8 = 0x03;
/// How much a memory holds (answer `0x04`).
pub const STATUS: u8 = 0x03;
/// One entry (answer `0x08`).
pub const READ: u8 = 0x07;

/// A memory of the service.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Memory {
    /// The numbers dialled.
    Dialled,
    /// The calls nobody answered.
    Missed,
    /// The calls answered.
    Received,
    /// The phone's contacts.
    Phone,
    /// The SIM card's.
    Sim,
    /// The caller groups.
    Groups,
}

impl Memory {
    /// Its byte in a request.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Memory::Dialled => 0x01,
            Memory::Missed => 0x02,
            Memory::Received => 0x03,
            Memory::Phone => 0x05,
            Memory::Sim => 0x06,
            Memory::Groups => 0x10,
        }
    }

    /// The memory a call list is kept in.
    #[must_use]
    pub const fn of_calls(list: CallList) -> Memory {
        match list {
            CallList::Missed => Memory::Missed,
            CallList::Received => Memory::Received,
            CallList::Dialled => Memory::Dialled,
        }
    }
}

/// `0x03`: how much `memory` holds.
#[must_use]
pub fn status(memory: Memory) -> Vec<u8> {
    isi::request(STATUS, &[0x02, memory.code(), 0x55, 0x55, 0x55, 0x00])
}

/// `0x07`: the entry at `location` of `memory`, every block of it.
#[must_use]
pub fn read(memory: Memory, location: u16) -> Vec<u8> {
    let [hi, lo] = location.to_be_bytes();
    isi::request(
        READ,
        &[0x01, 0x01, 0x00, 0x01, 0x02, memory.code(), 0, 0, 0, 0, hi, lo, 0, 0],
    )
}

/// How much a memory holds.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Status {
    /// Its places.
    pub size: u16,
    /// Those taken.
    pub used: u16,
    /// The memory is there: not so for a SIM card that is out, or whose PIN is not given yet.
    pub there: bool,
    /// The phone gives this memory to no PC, however long one waits.
    pub not_given: bool,
}

/// Why the 1100, the 2300 and the 1600 give nothing of the SIM card's contacts, from their start on; a phone that has not
/// got to its card yet says 0x27 \[C:run\].
const NOT_GIVEN: u8 = 0x3D;

/// Reads [`status`]'s answer; `None` when it is cut short.
#[must_use]
pub fn status_answer(p: &[u8]) -> Option<Status> {
    match *p.get(14)? {
        0x10 => Some(Status {
            size: be_u16(p, 18)?,
            used: be_u16(p, 20)?,
            there: true,
            not_given: false,
        }),
        // the call lists: how many there are and how many of them are new, on the 1100, the 2300 and the 1600 the other
        // way round \[C:run\]
        0x02 => Some(Status {
            size: u16::from(*p.get(22)?),
            used: u16::from(*p.get(20)?.max(p.get(21)?)),
            there: true,
            not_given: false,
        }),
        _ => Some(Status {
            not_given: p.get(18) == Some(&NOT_GIVEN),
            ..Status::default()
        }),
    }
}

/// What [`read`] found.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Found {
    /// An entry.
    Entry(Entry),
    /// Nothing there.
    Empty,
    /// The memory ends before it.
    PastEnd,
    /// The phone's refusal, by its cause.
    Refused(u8),
}

/// An entry's blocks, as far as they are known; the rest (tones, speed dials, voice tags) is passed over.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Entry {
    /// The name.
    pub name: String,
    /// The numbers.
    pub numbers: Vec<Number>,
    /// E-mail addresses.
    pub emails: Vec<String>,
    /// Postal addresses.
    pub addresses: Vec<String>,
    /// Web addresses.
    pub urls: Vec<String>,
    /// Chat and push-to-talk addresses.
    pub chats: Vec<String>,
    /// Notes.
    pub notes: Vec<String>,
    /// The caller group's number, from 1; 0 for none.
    pub group: u8,
    /// The picture's file, by its object id.
    pub picture: Option<u32>,
    /// When, in a call list.
    pub time: Option<When>,
}

/// The kinds of an entry's blocks that are read.
mod block {
    pub(super) const NAME: u8 = 0x07;
    pub(super) const EMAIL: u8 = 0x08;
    pub(super) const POSTAL: u8 = 0x09;
    pub(super) const NOTE: u8 = 0x0A;
    pub(super) const NUMBER: u8 = 0x0B;
    pub(super) const TIME: u8 = 0x13;
    pub(super) const GROUP: u8 = 0x1E;
    pub(super) const URL: u8 = 0x2C;
    pub(super) const PICTURE: u8 = 0x33;
    pub(super) const USER_ID: u8 = 0x38;
    pub(super) const PUSH_TO_TALK: u8 = 0x3F;
}

/// Reads [`read`]'s answer; `None` when it is cut short.
#[must_use]
pub fn entry(p: &[u8]) -> Option<Found> {
    if *p.get(6)? == 0x0F {
        return Some(match *p.get(10)? {
            0x30 | 0x33 => Found::Empty,
            0x34 => Found::PastEnd,
            cause => Found::Refused(cause),
        });
    }
    let mut e = Entry::default();
    let mut rest = p.get(22..)?;
    while let Some(len) = be_u16(rest, 2).map(usize::from).filter(|n| *n >= 5) {
        let Some((b, after)) = rest.split_at_checked(len) else {
            break;
        };
        rest = after;
        take(&mut e, b);
    }
    Some(Found::Entry(e))
}

/// Adds block `b` to `e`. A block cut short adds nothing.
fn take(e: &mut Entry, b: &[u8]) {
    // a text block: its length in bytes, then the text
    let words = || counted(b, 5);
    let add = |to: &mut Vec<String>| to.extend(words().filter(|t| !t.is_empty()));
    match b.first().copied().unwrap_or_default() {
        block::NAME => e.name = words().unwrap_or_default(),
        block::EMAIL => add(&mut e.emails),
        block::POSTAL => add(&mut e.addresses),
        block::NOTE => add(&mut e.notes),
        block::URL => add(&mut e.urls),
        block::USER_ID | block::PUSH_TO_TALK => add(&mut e.chats),
        block::NUMBER => {
            if let Some(number) = counted(b, 9) {
                let kind = match b.get(5) {
                    Some(0x02) => NumberKind::Home,
                    Some(0x03) => NumberKind::Mobile,
                    Some(0x04) => NumberKind::Fax,
                    Some(0x06) => NumberKind::Work,
                    _ => NumberKind::General,
                };
                e.numbers.push(Number { kind, number });
            }
        }
        block::GROUP => e.group = b.get(5).copied().unwrap_or_default(),
        block::PICTURE => e.picture = be_u32(b, 8).filter(|id| *id != 0),
        block::TIME => e.time = time(b.get(6..).unwrap_or_default()),
        _ => {}
    }
}

/// The text whose length in bytes is at `at`, up to its first NUL; a SIM card's name loses the spaces its place on the
/// card is filled with.
fn counted(b: &[u8], at: usize) -> Option<String> {
    let n = usize::from(*b.get(at)?);
    let from = at.checked_add(1)?;
    let t = text::ucs2_to_nul(b.get(from..from.checked_add(n)?)?);
    Some(String::from(t.trim_end()))
}

/// A date and time as the phone's messages hold it: the year in two bytes, then month, day, hour, minute and second.
pub(crate) fn time(b: &[u8]) -> Option<When> {
    let [y, z, month, day, hour, minute, second] = *b.first_chunk::<7>()?;
    When::new(u16::from_be_bytes([y, z]), month, day, hour, minute, second)
}

impl Entry {
    /// The contact at `location` of `keeper`, with its group's name from `groups` (the first is group 1). Its picture is
    /// the caller's to read.
    #[must_use]
    pub fn contact(self, keeper: Keeper, location: u16, groups: &[String]) -> Contact {
        let group = usize::from(self.group).checked_sub(1).and_then(|g| groups.get(g));
        Contact {
            keeper,
            location,
            name: self.name,
            numbers: self.numbers,
            emails: self.emails,
            addresses: self.addresses,
            urls: self.urls,
            chats: self.chats,
            notes: self.notes,
            group: group.cloned().unwrap_or_default(),
            picture: Vec::new(),
        }
    }

    /// The call at `location` of `list`. A withheld number has no number block.
    #[must_use]
    pub fn call(self, list: CallList, location: u16) -> Call {
        Call {
            list,
            location,
            number: self.numbers.into_iter().next().map(|n| n.number).unwrap_or_default(),
            name: self.name,
            time: self.time,
        }
    }
}

/// The caller groups' names as the phones' English has them, for the groups a person has not renamed: such a group's
/// entry has no name of its own.
pub const GROUPS: [&str; 5] = ["Family", "VIP", "Friends", "Business", "Other"];

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use super::*;

    /// A block as the phones write it: padded to four bytes.
    fn block(kind: u8, n: u8, data: &[u8]) -> Vec<u8> {
        let mut b = vec![kind, 0, 0, 0, n];
        b.extend_from_slice(data);
        b.resize(b.len().next_multiple_of(4), 0);
        b[3] = b.len() as u8;
        b
    }

    fn words(t: &str) -> Vec<u8> {
        let w: Vec<u8> = t.encode_utf16().chain([0]).flat_map(u16::to_be_bytes).collect();
        let mut v = vec![w.len() as u8];
        v.extend(w);
        v
    }

    fn number(kind: u8, n: &str) -> Vec<u8> {
        let mut v = vec![kind, 0, 0, 0];
        v.extend(words(n));
        v
    }

    fn answer(blocks: &[Vec<u8>]) -> Vec<u8> {
        let mut p = vec![
            0x01, 0x57, 0x00, 0x08, 0x00, 0x01, 0x01, 0x00, 0x00, 0x10, 0x00, 0x05, 0x00, 0x14, 0, 0, 0, 3, 0, 0, 0,
        ];
        p.push(blocks.len() as u8);
        p.extend(blocks.iter().flatten());
        p
    }

    #[test]
    fn requests_are_the_measured_bytes() {
        assert_eq!(status(Memory::Missed), [0, 1, 0, 3, 2, 2, 0x55, 0x55, 0x55, 0]);
        assert_eq!(
            read(Memory::Phone, 0x0114),
            [0, 1, 0, 7, 1, 1, 0, 1, 2, 5, 0, 0, 0, 0, 1, 0x14, 0, 0]
        );
    }

    /// 6220 06.34's answers: 500 places with 2 taken, 20 missed calls with 2 there, and the SIM card before its PIN.
    #[test]
    fn the_size_of_a_memory_is_read_in_both_forms() {
        let book = [
            0x01, 0x5C, 0, 4, 0, 5, 0, 0, 0, 2, 0, 0, 0, 1, 0x10, 0, 0, 0x0C, 0x01, 0xF4, 0, 2, 1, 2, 0, 0,
        ];
        let there = |size, used| {
            Some(Status {
                size,
                used,
                there: true,
                not_given: false,
            })
        };
        assert_eq!(status_answer(&book), there(500, 2));
        let calls = [
            0x01, 0x5C, 0, 4, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1, 2, 0, 0, 0x0C, 2, 2, 2, 2, 0x14, 0, 0, 0,
        ];
        assert_eq!(status_answer(&calls), there(20, 2));
        // none of the 6220's two is new, nor is the 1100's one
        for (counts, size, used) in [([2, 1, 0, 2, 0x14], 20, 2), ([2, 0, 1, 0, 0x0A], 10, 1)] {
            let mut seen = calls;
            seen[18..23].copy_from_slice(&counts);
            assert_eq!(status_answer(&seen), there(size, used));
        }
        let mut none = [
            0x01, 0x5C, 0, 4, 0, 6, 0, 0, 0, 0, 0, 0, 0, 1, 0x0F, 0, 0, 8, 0x27, 0, 0, 0,
        ];
        assert_eq!(status_answer(&none), Some(Status::default()));
        none[18] = 0x3D;
        assert!(status_answer(&none).is_some_and(|s| s.not_given && !s.there));
        assert_eq!(status_answer(&book[..19]), None);
    }

    #[test]
    fn a_contact_has_its_blocks() {
        let p = answer(&[
            block(0x07, 1, &words("Ada Example   ")),
            block(0x1E, 2, &[1]),
            block(0x0B, 3, &number(3, "+15550123")),
            block(0x0B, 4, &number(2, "+15550124")),
            block(0x0B, 5, &number(6, "+15550125")),
            block(0x0B, 6, &number(0x0A, "+15550126")),
            block(0x08, 7, &words("ada@example.com")),
            block(0x09, 8, &words("1 Test Street, Testville")),
            block(0x0A, 9, &words("A note")),
            block(0x2C, 10, &words("http://example.com/")),
            block(0x33, 11, &[0, 0, 0, 0, 1, 0, 0x2A]),
            block(0x77, 12, &[9; 11]),
        ]);
        let Some(Found::Entry(e)) = entry(&p) else {
            panic!("no entry")
        };
        assert_eq!(e.picture, Some(0x0001_002A));
        let groups = GROUPS.map(String::from);
        let c = e.contact(Keeper::Sim, 20, &groups);
        assert_eq!(
            (c.name.as_str(), c.group.as_str(), c.location),
            ("Ada Example", "Family", 20)
        );
        let kinds: Vec<_> = c.numbers.iter().map(|n| (n.kind, n.number.as_str())).collect();
        assert_eq!(
            kinds,
            [
                (NumberKind::Mobile, "+15550123"),
                (NumberKind::Home, "+15550124"),
                (NumberKind::Work, "+15550125"),
                (NumberKind::General, "+15550126"),
            ]
        );
        assert_eq!(c.emails, ["ada@example.com"]);
        assert_eq!(c.addresses, ["1 Test Street, Testville"]);
        assert_eq!(
            (c.notes, c.urls),
            (vec!["A note".to_string()], vec!["http://example.com/".to_string()])
        );
    }

    #[test]
    fn a_call_has_its_number_and_its_time() {
        let p = answer(&[
            block(0x0B, 1, &number(1, "+15550111")),
            block(0x13, 2, &[0, 7, 0xEA, 12, 7, 10, 32, 43]),
            block(0x19, 3, &[1]),
        ]);
        let Some(Found::Entry(e)) = entry(&p) else {
            panic!("no entry")
        };
        let c = e.call(CallList::Missed, 1);
        assert_eq!((c.number.as_str(), c.name.as_str()), ("+15550111", ""));
        assert_eq!(c.time, When::new(2026, 12, 7, 10, 32, 43));
        // a phone whose clock was never set writes no time; a withheld number has no block
        let Some(Found::Entry(e)) = entry(&answer(&[block(0x19, 1, &[1])])) else {
            panic!("no entry")
        };
        let c = e.call(CallList::Missed, 2);
        assert_eq!((c.number.as_str(), c.time), ("", None));
    }

    #[test]
    fn a_place_without_an_entry_says_why() {
        let cause = |c: u8| entry(&[0x01, 0x5C, 0, 8, 0, 1, 0x0F, 0, 0, 8, c, 0, 0, 0]);
        assert_eq!(cause(0x30), Some(Found::Empty));
        assert_eq!(cause(0x33), Some(Found::Empty));
        assert_eq!(cause(0x34), Some(Found::PastEnd));
        assert_eq!(cause(0x31), Some(Found::Refused(0x31)));
    }

    /// An answer cut anywhere, or whose lengths lie, reads what is whole and never past its end.
    #[test]
    fn a_damaged_entry_reads_what_is_whole() {
        let p = answer(&[
            block(0x07, 1, &words("Ada")),
            block(0x0B, 2, &number(3, "+15550123")),
            block(0x13, 3, &[0, 7, 0xEA, 13, 7, 10, 32, 43]),
        ]);
        for n in 0..p.len() {
            let _ = entry(&p[..n]);
        }
        for at in 22..p.len() {
            for v in [0, 1, 4, 5, 0x7F, 0xFF] {
                let mut q = p.clone();
                q[at] = v;
                let _ = entry(&q);
            }
        }
        let Some(Found::Entry(e)) = entry(&p) else {
            panic!("no entry")
        };
        assert_eq!((e.name.as_str(), e.time), ("Ada", None), "no thirteenth month");
    }
}
