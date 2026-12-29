// SPDX-License-Identifier: MPL-2.0

//! A made Series 60 phone's multimedia messages, beside its texts ([`mailbox`]). `ngfxe-fw-media`'s `series60::multimedia`
//! has the layout. Validated by: the messages a 7610 and a 6600 sent and received, whose files these follow.

use super::{Mail, TIME, count, entry, piece, text, texts_and_folders};

/// What a phone has for the time of a part of a message it sends: never set, the 7610's own \[C:run\].
const UNSET: i64 = 0xC000_0000_5045_21EB_u64.cast_signed();

/// A part of a message: its name, what it is, its id in the layout, the number of its character set, and its bytes.
pub type Attached<'a> = (&'a str, &'a str, &'a str, u32, &'a [u8]);

/// A multimedia message in one of the phone's folders.
#[derive(Clone, Copy, Debug)]
pub struct Multimedia<'a> {
    /// The folder's number ([`super::INBOX`], [`super::SENT`]).
    pub folder: u32,
    /// Whom it is from: nobody, for one the phone sends.
    pub from: &'a str,
    /// Whom it goes to, and who gets a copy.
    pub to: &'a [&'a str],
    /// The same.
    pub cc: &'a [&'a str],
    /// Its subject.
    pub subject: &'a str,
    /// When it was sent, by the network's clock, seconds since 1970; 0 for one the phone sends.
    pub sent: u32,
    /// Seconds after [`TIME`] it came or was written.
    pub seconds: i64,
    /// Its parts.
    pub parts: &'a [Attached<'a>],
}

pub(super) fn numbers(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// A text of eight-bit characters with its length before it.
fn narrow(text: &str) -> Vec<u8> {
    let mut out = count(text.len() << 1 | 1);
    out.extend(text.as_bytes());
    out
}

/// A file of the folder of messages that has one piece.
fn file(is: u32, bytes: &[u8]) -> Vec<u8> {
    let mut b = numbers(&[0x1000_3C68, 0x1000_3C68, 0, 0x008D_8E4B]);
    b.extend(count(1));
    b.extend(piece(is, bytes));
    b
}

fn heading(m: &Multimedia<'_>, layout: u32) -> Vec<u8> {
    let people = |all: &[&str]| {
        let mut b = count(all.len());
        b.extend(all.iter().flat_map(|n| text(n)));
        b
    };
    let mut b = vec![0x10, 0];
    b.extend(numbers(&[if m.from.is_empty() { 0x80 } else { 0x84 }]));
    b.extend(text(m.subject));
    b.push(2);
    b.extend(numbers(&[m.sent, 0]));
    b.extend(text(m.from));
    b.extend([0; 38]);
    b.extend(numbers(&[layout, 2, 0, 0]));
    b.push(0);
    b.extend(narrow("1@mms.example"));
    b.extend(numbers(&[0, 640, 480]));
    b.extend([people(m.to), people(m.cc), people(&[])].concat());
    b.extend(numbers(&[0]));
    b.extend(narrow("<layout>"));
    b.extend(numbers(&[0]));
    b
}

fn attached((name, media, id, set, _): &Attached<'_>) -> Vec<u8> {
    let mut b = narrow(media);
    b.extend([2, 2, 2]);
    b.extend(text(name));
    b.extend(narrow(&if id.is_empty() {
        String::new()
    } else {
        format!("<{id}>")
    }));
    b.extend(count(2));
    b.extend([narrow("Name"), text(name)].concat());
    b.extend([0, 0]);
    b.extend(numbers(&[*set]));
    b
}

/// The files of a phone's messages, each with its path on the drive: `texts` as [`super::mail`] has them, and `multimedia`.
#[must_use]
pub fn mailbox(texts: &[Mail<'_>], form: u8, multimedia: &[Multimedia<'_>]) -> Vec<(String, Vec<u8>)> {
    const KIND: u32 = 0x1000_58E1;
    let mut files = Vec::new();
    let mut entries = texts_and_folders(texts, form, &mut files);
    let path = |number: u32| format!("System/Mail/00001001_S/{:x}/{number:08x}", number & 15);
    for (m, number) in multimedia.iter().zip((0x10_0100u32..).step_by(0x20)) {
        let time = TIME + m.seconds * 1_000_000;
        let with = if m.from.is_empty() {
            m.to.first().unwrap_or(&"")
        } else {
            m.from
        };
        entries.push(entry(number, m.folder, 1, [0x1000_0F6A, KIND], time, with));
        files.push((path(number), file(0x0100_0030, &heading(m, number + 1))));
        let of_a_part = if m.from.is_empty() { UNSET } else { time };
        for (part, own) in m.parts.iter().zip(number + 1..) {
            entries.push(entry(own, number, 1, [0x1000_0F6B, KIND], of_a_part, part.0));
            files.push((path(own), file(0x0100_0031, &attached(part))));
            files.push((format!("{}_F/{}", path(own), part.0), part.4.to_vec()));
        }
    }
    files.push(super::index(entries));
    files
}
