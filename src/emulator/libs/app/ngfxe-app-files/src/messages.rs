// SPDX-License-Identifier: MPL-2.0

//! The multimedia messages of a phone's own store ([`Message`]). The phone keeps each as the network sent it, in a file
//! whose name holds the sender's number, so a person sees the message: who it is from, its subject, its parts. A part is
//! a file of its own here, with an id of its own; a message that does not read is its file, as its only part. A Series 60
//! phone keeps a message taken apart, in files of its system's, and it is shown the same. A Series 40 phone keeps a
//! delivery report among its messages: it is shown as what it says, from the number it is about, and saved as the rest.

use std::collections::BTreeMap;

use ngfxe_app_proto::protocol::{FileView, MultimediaMessage, MultimediaPart};
use ngfxe_fw_media::Multimedia;
use ngfxe_media::kind::Class;
use ngfxe_media::mms::{self, Part, Pdu, status, ty};
use ngfxe_media::names::display_name;
use ngfxe_media::personal::When;
use ngfxe_media::{By, Hint, Kind, Sniffed, sniff};

use crate::reader::{Row, time_text};

/// The most parts of a message: more than any phone makes or shows.
const PARTS_MAX: usize = 200;

/// The most characters of a message's texts a listing carries: a text beyond is its file's alone.
const TEXT_MAX: usize = 32 * 1024;

/// The most addresses of a message shown, and the characters of one, or of a subject.
const ADDRESSES_MAX: usize = 50;
const LINE_MAX: usize = 400;

/// The last letters of the id a message's facts are asked by, as a text of their own (`message.txt`).
const FACTS: &str = "txt";

/// A message's part, a file of its own.
#[derive(Clone)]
pub struct Piece {
    /// Its id for the page.
    pub id: String,
    /// Its name: the message's own for it, else what it is and its place.
    pub name: String,
    /// What it is.
    pub kind: Sniffed,
    /// Its bytes.
    pub data: Vec<u8>,
    /// What it says, of a text.
    text: Option<String>,
}

/// A multimedia message as it was last read.
#[derive(Clone)]
pub struct Message {
    /// Its file in the store.
    pub row: Row,
    /// Its parts, as the phone shows them; the layout last.
    pub parts: Vec<Piece>,
    /// What its folder is called in a save or an export: its day and its place in it (`2026-12-08 1`).
    pub label: String,
    /// Its facts as a text.
    pub facts: Piece,
    from: Option<String>,
    to: Vec<String>,
    cc: Vec<String>,
    subject: Option<String>,
    /// What it says, of a delivery report.
    report: Option<String>,
    /// When it was sent, by the network's clock, seconds since 1970.
    sent: Option<u32>,
    /// What the phone calls the folder it is in.
    folder: String,
    /// Its bytes, its parts' with them.
    size: u64,
}

/// A line of a message (an address, a subject) as it may be shown, where it has one.
fn shown(s: &str) -> Option<String> {
    let s: String = display_name(s).chars().take(LINE_MAX).collect();
    (!s.is_empty()).then_some(s)
}

fn addresses(all: &[String]) -> Vec<String> {
    all.iter().filter_map(|a| shown(a)).take(ADDRESSES_MAX).collect()
}

/// The phone's folder of messages `name` as the phone calls it in its menus.
fn folder(name: &str) -> String {
    let low = name.to_lowercase();
    let known = match low.strip_prefix("predef").unwrap_or(&low) {
        "inbox" => "Inbox",
        "outbox" => "Outbox",
        "sent" | "sentitems" => "Sent items",
        "drafts" => "Drafts",
        "templates" => "Templates",
        _ => return display_name(name),
    };
    known.to_owned()
}

/// What a delivery report of `status` says ([`status`]); of one the standard doesn't have, only what it is.
fn report_words(status: u8) -> String {
    let what = match status {
        status::EXPIRED => "expired",
        status::RETRIEVED => "delivered",
        status::REJECTED => "rejected",
        status::DEFERRED => "deferred",
        status::UNRECOGNISED => "not recognised",
        status::INDETERMINATE => "result not known",
        status::FORWARDED => "forwarded",
        status::UNREACHABLE => "recipient not reachable",
        _ => return "Delivery report".to_owned(),
    };
    format!("Delivery report: {what}")
}

/// The date and time `s` seconds after 1970 began, in UTC.
fn utc(s: u32) -> When {
    let (days, rest) = (s / 86_400, s % 86_400);
    let mut w = When {
        year: 1970,
        month: 1,
        day: 1,
        hour: (rest / 3_600) as u8,
        minute: (rest / 60 % 60) as u8,
        second: (rest % 60) as u8,
    };
    for _ in 0..days {
        w = w.next_day();
    }
    w
}

/// What a part without a name is called: what it is, and its place among the message's.
fn unnamed(kind: Kind, n: usize) -> String {
    let what = match kind.class() {
        Class::Picture => "Picture",
        Class::Sound => "Sound",
        Class::Video => "Video",
        Class::Text => "Text",
        _ => "Part",
    };
    format!("{what} {n}")
}

/// What a part is: its bytes say, else its name, else the type the message gives it.
fn kind_of(p: &Part) -> Sniffed {
    let k = sniff(&p.data, Hint::name(&p.name));
    if p.media() == mms::SMIL {
        return Sniffed { kind: Kind::Smil, ..k };
    }
    if k.kind == Kind::Unknown && p.media() == "text/plain" {
        return Sniffed {
            kind: Kind::Text,
            by: By::Extension,
            certain: false,
        };
    }
    k
}

impl Message {
    /// The message whose file is `row`.
    pub(crate) fn of(row: Row) -> Message {
        let pdu = mms::read(&row.data, PARTS_MAX);
        let called = row.entry.folder.last().map_or_else(String::new, |f| folder(f));
        let size = row.data.len() as u64;
        Message::with(row, called, size, pdu)
    }

    /// The message `m` of a Series 60 phone, its own file `row`.
    pub(crate) fn taken_apart(row: Row, m: Multimedia) -> Message {
        let size = m.pdu.parts.iter().map(|p| p.data.len() as u64).sum();
        Message::with(row, display_name(&m.folder), size, Some(m.pdu))
    }

    fn with(row: Row, folder: String, size: u64, pdu: Option<Pdu>) -> Message {
        let parts = pdu
            .as_ref()
            .map(|p| mms::in_order(mms::leaves(&p.parts, PARTS_MAX)))
            .unwrap_or_default();
        let mut left = TEXT_MAX;
        let mut pieces: Vec<Piece> = parts
            .into_iter()
            .enumerate()
            .map(|(n, p)| {
                let kind = kind_of(&p);
                let text = p.text().filter(|t| t.len() <= left);
                left -= text.as_ref().map_or(0, String::len);
                Piece {
                    id: format!("{}.{n}", row.id),
                    name: shown(&p.name).unwrap_or_else(|| unnamed(kind.kind, n + 1)),
                    kind,
                    text,
                    data: p.data,
                }
            })
            .collect();
        // what does not read, or has no parts, is still the person's: the file as the phone has it
        if pieces.is_empty() {
            pieces.push(Piece {
                id: format!("{}.0", row.id),
                name: "Message.mms".to_owned(),
                kind: row.entry.kind,
                text: None,
                data: row.data.clone(),
            });
        }
        let p = pdu.unwrap_or_default();
        let mut m = Message {
            facts: Piece {
                id: format!("{}.{FACTS}", row.id),
                name: "message.txt".to_owned(),
                kind: Sniffed {
                    kind: Kind::Text,
                    by: By::Extension,
                    certain: true,
                },
                data: Vec::new(),
                text: None,
            },
            parts: pieces,
            label: String::new(),
            from: shown(&p.from),
            to: addresses(&p.to),
            cc: addresses(&p.cc),
            subject: shown(&p.subject),
            report: (p.kind == ty::DELIVERY_IND).then(|| report_words(p.status)),
            sent: (p.date > 0).then_some(p.date),
            folder,
            size,
            row,
        };
        m.facts.data = m.facts_text().into_bytes();
        m
    }

    /// The day it is from: the network's, else the phone's.
    fn day(&self) -> Option<String> {
        let at = match self.sent {
            Some(s) => Some(utc(s).to_string()),
            None => self.row.entry.time.as_ref().and_then(time_text),
        };
        at.and_then(|t| t.split('T').next().map(str::to_owned))
    }

    /// Its facts: who it is from and to, when and its subject.
    fn facts_text(&self) -> String {
        let mut t = String::new();
        let mut line = |name: &str, what: &str| {
            if !what.is_empty() {
                t.push_str(&format!("{name}: {what}\r\n"));
            }
        };
        line("From", self.from.as_deref().unwrap_or_default());
        line("To", &self.to.join(", "));
        line("Cc", &self.cc.join(", "));
        match self.sent {
            Some(s) => line("Date", &format!("{} UTC", utc(s).spaced())),
            None => {
                let own = self.row.entry.time.as_ref().and_then(time_text);
                line("Date", &own.unwrap_or_default().replace('T', " "));
            }
        }
        line("Subject", self.subject.as_deref().unwrap_or_default());
        line("Folder", &self.folder);
        t
    }

    /// Its part, or its facts, `id`.
    #[must_use]
    pub fn piece(&self, id: &str) -> Option<&Piece> {
        self.parts.iter().chain([&self.facts]).find(|p| p.id == id)
    }

    /// The message as the page shows it, with the marks its file has. A delivery report is from the number it is about
    /// and is what it says, without a part: its file has nothing else to show.
    pub(crate) fn view(&self, file: FileView) -> MultimediaMessage {
        let (from, to, subject, parts) = match &self.report {
            Some(words) => (self.to.first(), &[][..], Some(words), &[][..]),
            None => (
                self.from.as_ref(),
                self.to.as_slice(),
                self.subject.as_ref(),
                self.parts.as_slice(),
            ),
        };
        MultimediaMessage {
            id: file.id,
            folder: self.folder.clone(),
            from: from.cloned(),
            to: to.to_vec(),
            cc: self.cc.clone(),
            subject: subject.cloned(),
            at: self.sent.map(|s| u64::from(s) * 1_000),
            time: file.time,
            size: self.size,
            marks: file.marks,
            crc: self.row.entry.crc16,
            parts: parts
                .iter()
                .map(|p| MultimediaPart {
                    view: FileView {
                        id: p.id.clone(),
                        name: Some(p.name.clone()),
                        kind: p.kind.kind,
                        kind_by: p.kind.by,
                        size: p.data.len() as u64,
                        time: None,
                        store_type: None,
                        stored_as: None,
                        marks: Vec::new(),
                    },
                    text: p.text.clone(),
                })
                .collect(),
        }
    }
}

/// Names each of `all` by its day and its place in it, oldest first.
pub(crate) fn label(all: &mut [Message]) {
    all.sort_by_key(|m| (m.sent, m.row.entry.time.as_ref().and_then(time_text)));
    let mut days: BTreeMap<String, u32> = BTreeMap::new();
    for m in all {
        let day = m.day().unwrap_or_else(|| "No date".to_owned());
        let n = days.entry(day.clone()).or_default();
        *n += 1;
        m.label = format!("{day} {n}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_called_as_the_phones_menus_call_it() {
        for (name, want) in [
            ("INBOX", "Inbox"),
            ("predefinbox", "Inbox"),
            ("SENT", "Sent items"),
            ("predefsent", "Sent items"),
            ("DRAFTS", "Drafts"),
            ("Holiday", "Holiday"),
        ] {
            assert_eq!(folder(name), want);
        }
    }

    #[test]
    fn the_networks_clock_is_read_in_utc() {
        assert_eq!(utc(0).to_string(), "1970-01-01T00:00:00");
        assert_eq!(utc(1_790_000_000).to_string(), "2026-09-21T14:13:20");
        assert_eq!(utc(u32::MAX).to_string(), "2106-02-07T06:28:15");
    }
}
