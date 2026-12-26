// SPDX-License-Identifier: MPL-2.0

//! The phone's mailbox at the operator's mail service, as the phone's folder keeps it
//! ([`MAILBOX_DIR`](crate::folder::MAILBOX_DIR)): each mail as it came, `<number>.eml` (RFC 5322), and [`LIST`], the
//! next mail's number and a row a mail:
//!
//! ```toml
//! # the phone's mailbox at the operator's mail service
//! next = 851526733
//!
//! [[mail]]
//! number = 851526732
//! flags = 65
//! date = 1798211532
//! ```
//!
//! The service begins each start with an empty mailbox (`ngfxe-ipnet`'s `mail`) and tells each change
//! (`ngfxe_emu_proto::Event::Mailbox`), a mail's text once. A host writes what [`Folder::takes`] says, and gives what
//! [`read`] finds back at the next start. A mail is written before the list names it and removed after the list has
//! let it go, so a write cut short loses no mail the list has.

use ngfxe_emu_proto::payload::{KeptMail, Mailbox};
use serde::{Deserialize, Serialize};

/// The list's file.
pub const LIST: &str = "list.toml";
/// Its first line.
const HEADER: &str = "the phone's mailbox at the operator's mail service";
/// Most mails (the service's bound, `ngfxe-ipnet`'s `mail::BOX_MAX`, which this layer does not reach;
/// `tests/tests/operator_bounds.rs` holds it equal, as the next two).
pub const MAILS_MAX: usize = 32;
/// A mail's octets at most (`mail::MESSAGE_MAX`).
pub const MAIL_MAX: usize = 512 * 1024;
/// All mails' octets at most (`mail::BOX_OCTETS`).
pub const OCTETS_MAX: usize = 2 * 1024 * 1024;

/// The list.
#[derive(Debug, Default, Serialize, Deserialize)]
struct List {
    /// The next mail's number.
    next: u32,
    /// The mails, oldest first.
    #[serde(default)]
    mail: Vec<Row>,
}

/// A mail in the list.
#[derive(Debug, Serialize, Deserialize)]
struct Row {
    number: u32,
    flags: u8,
    date: u64,
}

/// A mail's file.
fn file(number: u32) -> String {
    format!("{number}.eml")
}

/// The list as its file has it; `None` for one that is no list.
fn listed(list: &[u8]) -> Option<List> {
    toml::from_str(core::str::from_utf8(list).ok()?).ok()
}

/// The mails' files that the list names, in its order; none where it is no list.
#[must_use]
pub fn files(list: &[u8]) -> Vec<String> {
    let mails = listed(list).unwrap_or_default().mail;
    mails.iter().map(|r| file(r.number)).collect()
}

/// The mailbox of a list and its files' octets, in [`files`]' order (`None`: not there), or none where the list is
/// none. A mail without its file, too large, or out of the order of the numbers is left out, and the oldest past what
/// the service holds: it takes a mailbox whole or not at all.
#[must_use]
pub fn kept(list: &[u8], octets: Vec<Option<Vec<u8>>>) -> Option<Mailbox> {
    let list = listed(list)?;
    let mut mails: Vec<KeptMail> = Vec::new();
    for (r, message) in list.mail.iter().zip(octets) {
        let Some(message) = message.filter(|m| !m.is_empty() && m.len() <= MAIL_MAX) else {
            continue;
        };
        if r.number > mails.last().map_or(0, |m| m.number) {
            mails.push(KeptMail {
                number: r.number,
                flags: r.flags,
                date: r.date,
                message: Some(message),
            });
        }
    }
    let held = |mails: &[KeptMail]| {
        mails
            .iter()
            .filter_map(|m| m.message.as_ref())
            .map(Vec::len)
            .sum::<usize>()
    };
    while mails.len() > MAILS_MAX || held(&mails) > OCTETS_MAX {
        mails.remove(0);
    }
    Some(Mailbox { next: list.next, mails })
}

/// The mailbox a folder keeps, its files by `read` (`None`: not there); none where it keeps none.
#[must_use]
pub fn read(read: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Mailbox> {
    let list = read(LIST)?;
    let octets = files(&list).iter().map(|f| read(f)).collect();
    kept(&list, octets)
}

/// A change of the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// A file, whole.
    Write {
        /// Its name.
        name: String,
        /// Its octets.
        bytes: Vec<u8>,
    },
    /// A file that goes.
    Remove {
        /// Its name.
        name: String,
    },
}

/// What the folder keeps now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folder {
    /// There is a list.
    listed: bool,
    /// The mails, by number.
    mails: Vec<u32>,
}

impl Folder {
    /// The folder [`read`] found `kept` in.
    #[must_use]
    pub fn of(kept: Option<&Mailbox>) -> Folder {
        Folder {
            listed: kept.is_some(),
            mails: kept.map_or_else(Vec::new, |k| k.mails.iter().map(|m| m.number).collect()),
        }
    }

    /// The changes that bring the folder to `now`, in their order: the mails told with their text, the list, and the
    /// mails gone. A phone that never had a mail keeps no folder.
    pub fn takes(&mut self, now: &Mailbox) -> Vec<Change> {
        if !self.listed && now.mails.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for m in &now.mails {
            if let Some(message) = &m.message {
                out.push(Change::Write {
                    name: file(m.number),
                    bytes: message.clone(),
                });
            }
        }
        let list = List {
            next: now.next,
            mail: now
                .mails
                .iter()
                .map(|m| Row {
                    number: m.number,
                    flags: m.flags,
                    date: m.date,
                })
                .collect(),
        };
        out.push(Change::Write {
            name: String::from(LIST),
            bytes: crate::toml_with_header(HEADER, &list).into_bytes(),
        });
        let mails: Vec<u32> = now.mails.iter().map(|m| m.number).collect();
        for gone in self.mails.iter().filter(|n| !mails.contains(n)) {
            out.push(Change::Remove { name: file(*gone) });
        }
        self.listed = true;
        self.mails = mails;
        out
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// A mail as the service tells it, with its text or without.
    fn mail(number: u32, flags: u8, text: Option<&str>) -> KeptMail {
        KeptMail {
            number,
            flags,
            date: 1_798_211_531 + u64::from(number),
            message: text.map(|t| t.as_bytes().to_vec()),
        }
    }

    fn told(next: u32, mails: Vec<KeptMail>) -> Mailbox {
        Mailbox { next, mails }
    }

    /// The changes done to the files `on`; their names, a removal's with a minus.
    fn done(on: &mut BTreeMap<String, Vec<u8>>, changes: Vec<Change>) -> Vec<String> {
        changes
            .into_iter()
            .map(|c| match c {
                Change::Write { name, bytes } => {
                    on.insert(name.clone(), bytes);
                    name
                }
                Change::Remove { name } => {
                    assert!(on.remove(&name).is_some(), "{name}");
                    format!("-{name}")
                }
            })
            .collect()
    }

    #[test]
    fn a_folder_follows_the_mailbox_and_gives_it_back() {
        let mut on = BTreeMap::new();
        let mut f = Folder::of(None);
        assert_eq!(f.takes(&told(5, Vec::new())), [], "no mail yet: no folder");
        let first = told(7, vec![mail(5, 32, Some("one")), mail(6, 32, Some("two"))]);
        assert_eq!(done(&mut on, f.takes(&first)), ["5.eml", "6.eml", LIST]);
        let get = |on: &BTreeMap<String, Vec<u8>>| read(|n| on.get(n).cloned());
        assert_eq!(get(&on), Some(first));
        // the flags alone, then a new mail as the oldest goes: the list is written before a mail is removed
        assert_eq!(
            done(&mut on, f.takes(&told(7, vec![mail(5, 65, None), mail(6, 32, None)]))),
            [LIST]
        );
        let now = told(8, vec![mail(6, 32, None), mail(7, 32, Some("three"))]);
        assert_eq!(done(&mut on, f.takes(&now)), ["7.eml", LIST, "-5.eml"]);
        let back = told(8, vec![mail(6, 32, Some("two")), mail(7, 32, Some("three"))]);
        assert_eq!(get(&on), Some(back.clone()));
        // the next start's folder knows them, and an emptied one keeps the next number
        let mut f = Folder::of(get(&on).as_ref());
        assert_eq!(done(&mut on, f.takes(&told(8, Vec::new()))), [LIST, "-6.eml", "-7.eml"]);
        assert_eq!(get(&on), Some(told(8, Vec::new())));
        assert_eq!(on.len(), 1);
        // a snapshot's mailbox is told whole
        assert_eq!(done(&mut on, f.takes(&back)), ["6.eml", "7.eml", LIST]);
        assert_eq!(get(&on), Some(back));
    }

    #[test]
    fn a_folder_with_faults_gives_what_the_service_takes() {
        assert_eq!(read(|_| None), None, "no folder");
        assert_eq!(read(|_| Some(b"\xFFnext".to_vec())), None, "no list");
        assert!(files(b"mail = 3").is_empty());
        let rows = |numbers: &[u32]| {
            let mut s = String::from("next = 100\n");
            for n in numbers {
                s.push_str(&format!("[[mail]]\nnumber = {n}\nflags = 1\ndate = 2\n"));
            }
            s.into_bytes()
        };
        let numbers = |m: Option<Mailbox>| m.unwrap().mails.iter().map(|m| m.number).collect::<Vec<_>>();
        let list = rows(&[3, 4, 5, 5, 2, 6]);
        assert_eq!(files(&list)[..2], ["3.eml", "4.eml"]);
        // the second's file is not there, the last's is larger than a mail; one number is there twice, one is too low
        let some = |n: usize| Some(vec![b'x'; n]);
        assert_eq!(
            numbers(kept(
                &list,
                vec![some(1), None, some(1), some(1), some(1), some(MAIL_MAX + 1)]
            )),
            [3, 5]
        );
        // more than the service holds: the oldest stay out
        let many: Vec<u32> = (1..=MAILS_MAX as u32 + 2).collect();
        assert_eq!(numbers(kept(&rows(&many), vec![some(1); many.len()])), many[2..]);
        assert_eq!(numbers(kept(&rows(&many[..5]), vec![some(MAIL_MAX); 5])), [2, 3, 4, 5]);
    }
}
