// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's multimedia messages, from the folder it keeps its messages in (`System/Mail`) \[C:run: the 7610's
//! and the 6600's\].
//!
//! The index has an entry for a message and one for each of its parts, in it. A message's file says whom it is from and
//! to and its subject; a part's says what it is, and the part itself is a file as it came, under its own name. Its time
//! in the index is the phone's own time of day, as a text's is (`super::messages`).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use ngfxe_fmt_symbian::store::Values;
use ngfxe_media::mms::{Part, Pdu, SMIL};

use super::kept::plain;
use super::messages::{Entry, Index, path_of, pieces};

/// What an entry of the index is: a multimedia message, or a part of one.
const MULTIMEDIA: u32 = 0x1000_58E1;
/// The parts of a message's file: its heading, and of a part's what it is.
const HEADING: u32 = 0x0100_0030;
const ATTACHED: u32 = 0x0100_0031;
/// The most a message is read as sent to, and the most parts of one: a file that says more is damaged.
const PEOPLE: u32 = 256;
const PARTS: usize = 256;
/// The number of the character set a text's part is in, by the internet's list of them, and its name.
const SETS: [(u32, &str); 5] = [
    (3, "us-ascii"),
    (4, "iso-8859-1"),
    (106, "utf-8"),
    (1000, "iso-10646-ucs-2"),
    (1015, "utf-16"),
];

/// A multimedia message as the index and its files have it.
pub(super) struct Held {
    /// Its files in the folder of messages, by their paths: its own the first.
    pub(super) files: Vec<Vec<String>>,
    /// The bytes of those, one after the other.
    pub(super) bytes: Vec<u8>,
    /// What the phone calls the folder it is in.
    pub(super) folder: String,
    /// When it came or was written, as the index has it: the phone's own time of day.
    pub(super) time: Option<i64>,
    pub(super) pdu: Pdu,
}

/// The numbers a message goes to. One out of the contacts comes after its name there, as `Anna<5550123>`.
fn people(v: &mut Values<'_>) -> Option<Vec<String>> {
    let number = |who: String| match who.strip_suffix('>').and_then(|w| w.rsplit_once('<')) {
        Some((_, number)) => number.to_string(),
        None => who,
    };
    (0..v.count().filter(|n| *n <= PEOPLE)?)
        .map(|_| Some(number(plain(&v.text()?))))
        .collect()
}

/// What a message's file says of it.
fn heading(file: &[u8]) -> Option<Pdu> {
    let all = pieces(file)?;
    let mut v = Values::new(all.iter().find(|(kind, _)| *kind == HEADING)?.1);
    // the form of what follows
    v.u16()?;
    let kind = u8::try_from(v.u32()?).ok()?;
    let subject = plain(&v.text()?);
    v.u8()?;
    // when it was sent, by the network's clock: of one that came
    let date = v.u32()?;
    v.u32()?;
    let from = plain(&v.text()?);
    // how long it is kept, its class and what is asked of the network, and the number of its layout's part
    v.take(55)?;
    // its number at the network's centre, and the size of the pictures in it
    v.text()?;
    v.take(12)?;
    let (to, cc, bcc) = (people(&mut v)?, people(&mut v)?, people(&mut v)?);
    Some(Pdu {
        kind,
        date,
        from,
        to,
        cc,
        bcc,
        subject,
        ..Pdu::default()
    })
}

/// What a part's file says of it, without its bytes.
fn attached(file: &[u8]) -> Option<Part> {
    let all = pieces(file)?;
    let mut v = Values::new(all.iter().find(|(kind, _)| *kind == ATTACHED)?.1);
    let media = v.text()?;
    // three texts no part had
    for _ in 0..3 {
        v.text()?;
    }
    let name = plain(&v.text()?);
    let id = v.text()?;
    // the last four bytes, after what else its heading had
    let set = u32::from_le_bytes(*v.take(v.left())?.last_chunk()?);
    let set = SETS.iter().find(|(n, _)| *n == set).filter(|_| media != SMIL);
    Some(Part {
        content_type: set.map_or_else(|| media.clone(), |(_, set)| format!("{media}; charset={set}")),
        name,
        content_id: id.trim_matches(['<', '>']).to_string(),
        data: Vec::new(),
    })
}

/// The messages that `index` has, each one's files from `file` by their paths in the folder; `None` for one that does not
/// read whole.
pub(super) fn read(index: &Index, file: impl Fn(&[&str]) -> Option<Vec<u8>>) -> Vec<Option<Held>> {
    let mut parts: BTreeMap<u32, Vec<&Entry>> = BTreeMap::new();
    for e in index.attached(MULTIMEDIA) {
        parts.entry(e.folder).or_default().push(e);
    }
    let of = |(e, folder): (&Entry, &Entry)| {
        let (mut files, mut bytes) = (Vec::new(), Vec::new());
        let mut read = |path: Vec<String>| {
            let whole = file(&path.iter().map(String::as_str).collect::<Vec<&str>>())?;
            files.push(path);
            bytes.extend_from_slice(&whole);
            Some(whole)
        };
        let mut pdu = heading(&read(path_of(e.number).into())?)?;
        let own = parts.get(&e.number).map_or(&[][..], Vec::as_slice);
        if own.len() > PARTS {
            return None;
        }
        for p in own {
            let [kept, low, number] = path_of(p.number);
            // the part itself is beside the file that says what it is
            let beside = [kept.clone(), low.clone(), format!("{number}_F"), p.line.clone()];
            let mut part = attached(&read([kept, low, number].into())?)?;
            part.data = read(beside.into())?;
            if part.name.is_empty() {
                part.name.clone_from(&p.line);
            }
            pdu.parts.push(part);
        }
        Some(Held {
            files,
            bytes,
            folder: folder.line.clone(),
            time: e.time,
            pdu,
        })
    };
    index.messages(&[MULTIMEDIA]).into_iter().map(of).collect()
}
