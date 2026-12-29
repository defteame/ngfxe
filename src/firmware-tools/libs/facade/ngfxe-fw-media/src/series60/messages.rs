// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's text messages, from the folder it keeps its messages in (`System/Mail`) \[C:run: the 7610's and the
//! 6600's\].
//!
//! Its `Index` is a permanent store with a stream for each entry: a service, a folder or a message, with its number, its
//! folder's, what it is, its time and the two lines the phone lists it by. A text's words, and whom it is from or to, are
//! in a file of its own. A text that came has the time its service centre gave it, as the phone's *Message details* say
//! it: the centre's own time of day, whatever the phone's clock is set to. The others have the time in the index: the
//! phone's own time of day when they came, went or were saved, not universal time as its files and calls have \[C:run: a
//! 7610 and a 6600 at -5:00, 0, +2:00 and +5:30, and with a clock of their own\].

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use ngfxe_fmt_symbian::store::Values;
use ngfxe_media::personal::{Bitmap, MessageKind, TextMessage, When};

use super::clock::Clock;
use super::kept::{Kept, Streams, plain};

/// What an entry is.
const FOLDER: u32 = 0x1000_0F69;
const MESSAGE: u32 = 0x1000_0F6A;
const ATTACHED: u32 = 0x1000_0F6B;
/// What a message is: a text, or a setting, a card or a tone that came as one. One that the phone sends is a text here
/// whatever it holds, as an operator's settings are on the 7710, and its file says how its words were written \[C:run: a card
/// and a picture, by the 6600 and the 7610; settings, by the 7710\].
const TEXT: u32 = 0x1000_102C;
const DATA: u32 = 0x1000_1262;
/// The folders by their numbers, the same on every phone.
const INBOX: u32 = 0x1002;
const OUTBOX: u32 = 0x1003;
const DRAFTS: u32 = 0x1004;
const SENT: u32 = 0x1005;
const PERSONS: u32 = 0x1008;
const TEMPLATES: u32 = 0x1009;
/// The folder of the messages' files: those of the phone's own folders, whatever service they came by or go to.
const KEPT: &str = "00001001_S";
/// The first word of a message's file.
const FILE: u32 = 0x1000_3C68;
/// The pieces of a text's file: its words, and what the network said with them.
const WORDS: u32 = 0x1000_0F70;
const HEADER: u32 = 0x1000_1834;
/// The most a text is read as sent to, and the most bytes its words take (the network has 255 parts of 153 characters for
/// one): a file that says more is damaged.
const PEOPLE: u32 = 256;
const LONGEST: usize = 0x1_0000;
/// The network's forms of a message: one that came to the phone, and one that the phone sends.
const CAME: u8 = 0;
const GOES: u8 = 2;
/// What comes before a message's words: that they are plain ones, with no style of their own.
const PLAIN: [u32; 9] = [
    4,
    0x1000_3A1E,
    0x1000_0063,
    0,
    0x1000_3A1F,
    0,
    0x1000_0066,
    0,
    0x1000_3A25,
];
/// What a picture message begins with, and what each thing in it is: its words, a byte a character, and its picture.
const PICTURE: &[u8] = b"0";
const LATIN: u8 = 0;
const BITMAP: u8 = 2;
/// The bit of an entry's flags of one that was not opened.
const UNREAD: u32 = 0x20;

/// An entry of the index.
pub(super) struct Entry {
    pub(super) number: u32,
    /// The number of the folder it is in, or of the message it is a part of.
    pub(super) folder: u32,
    flags: u32,
    is: u32,
    kind: u32,
    /// Its time, where what is there can be one: the phone may leave a part's unset, with whatever was in its memory.
    pub(super) time: Option<i64>,
    /// Its second line: a folder's name, whom a message is from, the file of a part.
    pub(super) line: String,
}

/// The entry in the stream `bytes`.
fn entry(bytes: &[u8]) -> Option<Entry> {
    let mut v = Values::new(bytes);
    v.u8().filter(|n| *n == 1)?;
    let (number, folder, flags) = (v.u32()?, v.u32()?, v.u32()?);
    // two more numbers, its service, and another
    v.take(16)?;
    let (is, kind, time) = (v.u32()?, v.u32()?, v.u64()?);
    // its size, an error, what kind of data it is, and its neighbours
    v.take(40)?;
    v.text()?;
    Some(Entry {
        number,
        folder,
        flags,
        is,
        kind,
        time: i64::try_from(time).ok(),
        line: plain(&v.text()?),
    })
}

/// What a text message's file says.
struct Said {
    /// Its words; each character of what is no text is a byte of it.
    words: String,
    kind: MessageKind,
    /// Whom it is from, or each it is to.
    numbers: Vec<String>,
    /// The time of day at its service centre, of one that came.
    centre: Option<When>,
    /// What it holds is no text.
    data: bool,
}

/// Whether words of the coding `n` are data, not text (3GPP 23.038 §4).
const fn is_data(n: u8) -> bool {
    match n >> 4 {
        0x0..=0x7 => n & 0x0C == 0x04,
        0xF => n & 0x04 != 0,
        _ => false,
    }
}

/// How the words of a message that the phone sends were written, from what the network is told after its form.
fn coding(p: &mut Values<'_>) -> Option<u8> {
    // its number, and whom it goes to
    p.take(2)?;
    p.text()?;
    // what it is for
    p.take(1)?;
    p.u8()
}

/// A message without its words, from what the network said with it or is to be told: whom it is from or to and which of the
/// two, the centre's time of one that came, and whether it is data.
fn header(p: &mut Values<'_>) -> Option<Said> {
    p.u8().filter(|n| *n == 1)?;
    p.take(1)?;
    let (mut to, mut went) = (Vec::new(), false);
    for _ in 0..p.u32().filter(|n| *n <= PEOPLE)? {
        // the 7610's have one thing more than the 6600's: whether a report of it came
        let form = p.u8().filter(|n| matches!(n, 1 | 2))?;
        p.take(13)?;
        // when it went to this one
        went |= p.u64()? != 0;
        let number = p.text()?;
        // the name the phone had for it, and its place in the log
        p.text()?;
        p.take(if form == 2 { 5 } else { 4 })?;
        if !to.contains(&number) {
            to.push(number);
        }
    }
    p.take(25)?;
    // the network's form of it, and the number of the centre it went through
    let form = p.u8()?;
    p.take(1)?;
    p.text()?;
    let first = p.u8()? & 3;
    let said = |kind, numbers| Said {
        words: String::new(),
        kind,
        numbers,
        centre: None,
        data: false,
    };
    match (form, first) {
        (CAME, 0) => {
            p.take(1)?;
            let from = p.text()?;
            // what it is for, and how its words were written
            p.take(1)?;
            let data = is_data(p.u8()?);
            let time = i64::try_from(p.u64()?).ok().filter(|t| *t != 0);
            Some(Said {
                centre: time.and_then(|t| Clock::AS_KEPT.when(t)),
                data,
                ..said(MessageKind::Received, [from].into())
            })
        }
        (GOES, 1) => {
            let kind = if went { MessageKind::Sent } else { MessageKind::Draft };
            if to.is_empty() {
                to.push(String::new());
            }
            Some(Said {
                data: coding(p).is_some_and(is_data),
                ..said(kind, to)
            })
        }
        _ => None,
    }
}

/// The pieces of a message's file, and what each is.
pub(super) fn pieces(file: &[u8]) -> Option<Vec<(u32, &[u8])>> {
    let mut v = Values::new(file);
    v.u32().filter(|n| *n == FILE)?;
    v.take(12)?;
    let mut out = Vec::new();
    for _ in 0..v.count()? {
        let kind = v.u32()?;
        // bytes, with their length as a text's
        let len = v.count().filter(|n| n & 1 == 1)?.wrapping_shr(1);
        out.push((kind, v.take(usize::try_from(len).ok()?)?));
    }
    Some(out)
}

/// The words of a text message's file, and whom it is from or to.
fn said(file: &[u8]) -> Option<Said> {
    let (mut words, mut head) = (None, None);
    for (kind, bytes) in pieces(file)? {
        let mut p = Values::new(bytes);
        match kind {
            WORDS => {
                if PLAIN.iter().any(|n| p.u32() != Some(*n)) {
                    return None;
                }
                let units = usize::try_from(p.count()?).ok()?;
                words = Some(plain(p.compressed(units)?.trim_end_matches('\u{2029}')));
            }
            HEADER => head = Some(header(&mut p)?),
            _ => {}
        }
    }
    Some(Said {
        words: words.filter(|w| w.len() <= LONGEST)?,
        ..head?
    })
}

/// The words and the picture of a picture message, of the bytes that the characters of `data` are \[C:run: sent and
/// received ones of both phones\]. `None` for what is anything else, has anything else in it, or is not whole.
fn picture(data: &str) -> Option<(String, Bitmap)> {
    let bytes: Vec<u8> = data.chars().map(|c| u8::try_from(c).ok()).collect::<Option<_>>()?;
    let mut rest = bytes.strip_prefix(PICTURE)?;
    let (mut words, mut picture) = (None, None);
    while let [is, high, low, after @ ..] = rest {
        let (thing, after) = after.split_at_checked(usize::from(u16::from_be_bytes([*high, *low])))?;
        match (*is, thing) {
            (LATIN, _) if words.is_none() => words = Some(thing.iter().map(|b| char::from(*b)).collect()),
            // no more to it than its size, and that it has two colours
            (BITMAP, [0, width, height, 1, rows @ ..]) if picture.is_none() => {
                let whole = usize::from(*width).div_ceil(8).saturating_mul(usize::from(*height));
                picture = Some(Bitmap {
                    width: *width,
                    height: *height,
                    rows: Some(rows).filter(|r| !r.is_empty() && r.len() == whole)?.to_vec(),
                });
            }
            _ => return None,
        }
        rest = after;
    }
    rest.is_empty().then_some((words.unwrap_or_default(), picture?))
}

/// The phone's messages by the index of them.
pub(super) struct Index {
    /// Its entries by their numbers, which no two have.
    entries: BTreeMap<u32, Entry>,
    /// Those that do not read.
    lost: usize,
}

impl Index {
    /// The index in `file`; `None` where it is none.
    pub(super) fn open(file: &[u8]) -> Option<Index> {
        let store = Streams::open(file)?;
        let list = store.stream(Values::new(&store.first()?).u32()?)?;
        let mut v = Values::new(&list);
        v.take(8)?;
        let (mut entries, mut lost) = (BTreeMap::new(), 0usize);
        for _ in 0..v.u32()? {
            match store.stream(v.u32()?).as_deref().and_then(entry) {
                Some(e) => {
                    entries.entry(e.number).or_insert(e);
                }
                None => lost = lost.saturating_add(1),
            }
        }
        Some(Index { entries, lost })
    }

    /// The messages of `kinds` in the folders a person sees, each with its folder, folder by folder and the newest first.
    pub(super) fn messages(&self, kinds: &[u32]) -> Vec<(&Entry, &Entry)> {
        let mut all: Vec<(&Entry, &Entry)> = self
            .entries
            .values()
            .filter(|e| e.is == MESSAGE && kinds.contains(&e.kind))
            .filter_map(|e| Some((e, self.entries.get(&e.folder).filter(|f| f.is == FOLDER)?)))
            .filter(|(_, f)| matches!(f.number, INBOX | OUTBOX | DRAFTS | SENT) || f.folder == PERSONS)
            .collect();
        all.sort_by_key(|(e, _)| (e.folder, core::cmp::Reverse(e.time)));
        all
    }

    /// The parts of messages of `kind`, in the order of their numbers.
    pub(super) fn attached(&self, kind: u32) -> impl Iterator<Item = &Entry> {
        let of = move |e: &&Entry| e.is == ATTACHED && e.kind == kind;
        self.entries.values().filter(of)
    }
}

/// Where the file of the message `number` is, in the folder of messages.
pub(super) fn path_of(number: u32) -> [String; 3] {
    [KEPT.to_string(), format!("{:x}", number & 15), format!("{number:08x}")]
}

/// The texts that `index` has, each one's file from `file` by its path in the folder, at the times the phone shows.
pub(super) fn read(index: &Index, file: impl Fn(&[&str]) -> Option<Vec<u8>>) -> Kept<TextMessage> {
    let mut lost = index.lost;
    let (mut places, mut texts): (BTreeMap<u32, u16>, _) = (BTreeMap::new(), Vec::new());
    for (e, folder) in index.messages(&[TEXT, DATA]) {
        let place = places.entry(e.folder).or_default();
        *place = place.saturating_add(1);
        let said = file(&path_of(e.number).each_ref().map(String::as_str)).and_then(|f| said(&f));
        let said = if e.kind == DATA {
            Some(Said {
                words: said.map(|s| s.words).unwrap_or_default(),
                kind: if folder.number == SENT {
                    MessageKind::Sent
                } else {
                    MessageKind::Received
                },
                numbers: [e.line.clone()].into(),
                centre: None,
                data: true,
            })
        } else {
            said
        };
        let Some(said) = said else {
            lost = lost.saturating_add(1);
            continue;
        };
        let (words, picture) = if said.data {
            picture(&said.words).map_or_else(Default::default, |(words, picture)| (words, Some(picture)))
        } else {
            (said.words, None)
        };
        let data = said.data && picture.is_none();
        // one sent to several is in the conversation with each
        texts.extend(said.numbers.into_iter().map(|number| TextMessage {
            folder: folder.line.clone(),
            location: *place,
            kind: said.kind,
            unread: e.flags & UNREAD != 0,
            time: said.centre.or_else(|| Clock::AS_KEPT.when(e.time?)),
            number,
            text: words.clone(),
            data,
            picture: picture.clone(),
            template: folder.number == TEMPLATES,
            ..TextMessage::default()
        }));
    }
    Kept::of(texts.into_iter().map(Some), lost)
}
