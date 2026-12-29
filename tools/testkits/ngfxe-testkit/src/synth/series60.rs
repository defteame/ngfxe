// SPDX-License-Identifier: MPL-2.0

//! The files a Series 60 phone keeps a person's data in, written as the phone writes them: a permanent file store
//! ([`store`]), a database in one ([`database`]), and in those a phone's contacts ([`contacts`]), its calls
//! ([`calls`]), its messages ([`mail`], [`mailbox`]), its calendar ([`calendar`]) and its notes ([`notes`]; or a file each,
//! [`note`]); and the file of its clock ([`locale`]). `ngfxe-fmt-symbian`'s `store` and `database` have the layout. Validated by: the 7610's and the 6600's
//! files, whose tables, columns and fields these follow; indexes and the head's sum are left out. The names and numbers
//! are made up.

mod calendar;
mod multimedia;

pub use calendar::{Again, Is, NEW_YEAR, Planned, calendar, calendar_again, note, notes};
pub use multimedia::{Attached, Multimedia, mailbox};

/// A permanent file store's first word.
const PERMANENT: u32 = 0x1000_0050;
/// From one mark to the next: its two bytes, and 16 KiB of frames.
const APART: usize = 0x4002;
/// A frame's kinds, in its descriptor's highest bits.
const DATA: u16 = 0x4000;
const LIST: u16 = 0x8000;
const MORE: u16 = 0xC000;

/// Microseconds since the year 0: 1 January 2004, 9:00.
pub const TIME: i64 = 63_241_203_600_000_000;
/// How far on from universal time the service centre of the texts is, quarters of an hour.
pub const CENTRE: i32 = 8;

/// The file of a phone's clock (`System/Bootdata/LocaleData.D01`): set to `minutes` east of universal time, with daylight
/// saving on where `saving`.
#[must_use]
pub fn locale(minutes: i32, saving: bool) -> Vec<u8> {
    home(minutes, saving, 1)
}

/// The same with the phone's own zone by its bit: 1 Europe's, 2 the north's, 4 the south's, 0 one of no daylight saving.
#[must_use]
pub fn home(minutes: i32, saving: bool, zone: u8) -> Vec<u8> {
    let mut b = vec![2, 44, 0];
    b.extend(&(minutes * 60).to_le_bytes()[..2]);
    b.extend([1, 0, 0, 0, 2, 0, 1]);
    for character in [0x2C, 0x2E] {
        b.extend(u32::to_le_bytes(character));
    }
    for between in [0x2F, 0x3A] {
        b.push(4);
        b.extend([0, between, between, 0].map(u32::to_le_bytes).concat());
    }
    b.extend([1, 1]);
    b.extend(u32::to_le_bytes(if saving { 0x4000_0000 } else { 0 }));
    b.extend([zone, 0, 0, 0, 0x1F, 0, 0, 0, 0, 0, 0, 0, 0, 0x30, 0]);
    b
}

/// Appends a frame of `kind` that holds `bytes`; the store's place of its first byte.
fn frame(file: &mut Vec<u8>, kind: u16, bytes: &[u8]) -> u32 {
    // the first mark is the first frame's descriptor, at the file's byte 30; a descriptor is not cut by a mark, nor ends at one
    while (file.len() - 0x1E) % APART >= APART - 2 {
        file.push(0);
    }
    // the store's place 0 is the file's byte 32, and the marks after the first are not counted
    let at = file.len() - 0x1E - (file.len() - 0x1E) / APART * 2;
    let (mut kind, mut rest) = (kind, bytes);
    loop {
        let room = APART - (file.len() - 0x1E) % APART - 2;
        if rest.len() <= room && rest.len() < 0x4000 {
            file.extend((kind | rest.len() as u16).to_le_bytes());
            file.extend(rest);
            return at as u32;
        }
        let (now, later) = rest.split_at(room.min(rest.len()));
        file.extend(kind.to_le_bytes());
        file.extend(now);
        (kind, rest) = (MORE, later);
    }
}

/// The store that holds `streams`, the first of them number 1; `root` is the number a program reads first. With `changed`,
/// the last of them are in a list of what changed since the list of the others.
#[must_use]
pub fn store(streams: &[Vec<u8>], root: u32, changed: usize) -> Vec<u8> {
    store_again(streams, root, changed, 0)
}

/// The same, whose changed streams have numbers that were used `times` before: a number's highest byte counts it.
fn store_again(streams: &[Vec<u8>], root: u32, changed: usize, times: u8) -> Vec<u8> {
    let mut file = PERMANENT.to_le_bytes().to_vec();
    file.resize(0x1E, 0);
    let places: Vec<u32> = streams.iter().map(|s| frame(&mut file, DATA, s)).collect();
    let (before, since) = places.split_at(places.len() - changed);
    let whole = |root: u32, places: &[u32]| {
        let mut b = [root, 0, places.len() as u32].map(u32::to_le_bytes).concat();
        b.extend(places.iter().flat_map(|p| [&[0], &p.to_le_bytes()[..]].concat()));
        b
    };
    let mut list = frame(&mut file, LIST, &whole(root, before));
    if changed > 0 {
        let mut b = [root | 1 << 31, 0, places.len() as u32, list + 12]
            .map(u32::to_le_bytes)
            .concat();
        b.extend([0, 0, changed as u8]);
        for (n, p) in since.iter().enumerate() {
            b.extend(((before.len() + n + 1) as u32 | u32::from(times) << 24).to_le_bytes());
            b.extend(p.to_le_bytes());
        }
        list = frame(&mut file, LIST, &b);
    }
    file[24..28].copy_from_slice(&(list + 12).to_le_bytes());
    file
}

/// The store `file`, of less than 16 KiB, damaged: each of its streams from number `first` on is said to be where that one
/// is, so the store gives far more bytes than it has.
#[must_use]
pub fn all_at_one_place(mut file: Vec<u8>, first: usize) -> Vec<u8> {
    let word = |file: &[u8], at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
    let list = |at: u32| at as usize - 12 + 0x20;
    let mut whole = list(word(&file, 24));
    let mut rows = Vec::new();
    if word(&file, whole) >> 31 == 1 {
        rows.extend((0..usize::from(file[whole + 18])).map(|n| whole + 19 + 8 * n + 4));
        whole = list(word(&file, whole + 12));
    }
    let row = |n: usize| whole + 12 + 5 * (n - 1) + 1;
    let place: [u8; 4] = word(&file, row(first)).to_le_bytes();
    rows.extend((first..=word(&file, whole + 8) as usize).map(row));
    for at in rows {
        file[at..at + 4].copy_from_slice(&place);
    }
    file
}

/// A count: one, two or four bytes.
#[must_use]
pub fn count(n: usize) -> Vec<u8> {
    match n {
        0..0x80 => vec![(n << 1) as u8],
        0x80..0x4000 => ((n << 2 | 1) as u16).to_le_bytes().to_vec(),
        _ => ((n << 3 | 3) as u32).to_le_bytes().to_vec(),
    }
}

/// A length in a row.
fn length(n: usize) -> Vec<u8> {
    match n {
        0..0x4000 => count(n),
        _ => ((n << 2 | 3) as u32).to_le_bytes().to_vec(),
    }
}

/// `text` compressed: Latin letters a byte each, the others as they are.
#[must_use]
pub fn compressed(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for u in text.encode_utf16() {
        match u {
            0 | 9 | 10 | 13 | 0x20..=0x7F | 0x80..=0xFF => out.push(u as u8),
            _ => out.extend([&[0x0E], &u.to_be_bytes()[..]].concat()),
        }
    }
    out
}

/// A text of sixteen-bit characters with its length before it.
#[must_use]
pub fn text(text: &str) -> Vec<u8> {
    let mut out = count(text.encode_utf16().count() << 1);
    out.extend(compressed(text));
    out
}

/// A column's types: a bit, a whole number of 8, 16 or 32 bits with a sign, a time, a text, and long bytes and a long text.
pub const BIT: u8 = 0;
/// The same.
pub const BYTE: u8 = 1;
/// The same, with no sign.
pub const UBYTE: u8 = 2;
/// The same.
pub const SHORT: u8 = 3;
/// The same.
pub const WORD: u8 = 5;
/// The same, with no sign.
pub const UWORD: u8 = 6;
/// The same.
pub const WHEN: u8 = 10;
/// The same.
pub const TEXT: u8 = 12;
/// The same.
pub const LONG_TEXT: u8 = 15;
/// The same.
pub const LONG_BYTES: u8 = 16;

/// A value of a row, by its column's type.
#[derive(Clone, Debug)]
pub enum Cell {
    /// There is none.
    None,
    /// A number or a time.
    Number(i64),
    /// A text; a long one in a stream of its own where a row does not hold it.
    Text(String),
    /// Bytes, the same.
    Bytes(Vec<u8>),
}

/// A table to be written.
#[derive(Clone, Debug)]
pub struct Table {
    /// Its name.
    pub name: &'static str,
    /// Its columns: name, type, and whether every row has it.
    pub columns: Vec<(&'static str, u8, bool)>,
    /// Its rows, a cell a column.
    pub rows: Vec<Vec<Cell>>,
}

/// A row's bytes; what it does not hold goes to `streams`.
fn row(columns: &[(&'static str, u8, bool)], cells: &[Cell], streams: &mut Vec<Vec<u8>>) -> Vec<u8> {
    let mut out = vec![0];
    // where the byte the next bit goes to is, and which bit
    let (mut byte, mut bit) = (0, 8);
    let mut put = |out: &mut Vec<u8>, set: bool| {
        if bit == 8 {
            (byte, bit) = (out.len(), 0);
            out.push(0);
        }
        out[byte] |= u8::from(set) << bit;
        bit += 1;
    };
    for ((_, kind, always), cell) in columns.iter().zip(cells) {
        if !always {
            put(&mut out, !matches!(cell, Cell::None));
        }
        match cell {
            Cell::None => {}
            Cell::Number(n) if *kind == BIT => put(&mut out, *n != 0),
            Cell::Number(n) => {
                let len = match *kind {
                    BYTE | UBYTE => 1,
                    SHORT => 2,
                    WORD | UWORD => 4,
                    _ => 8,
                };
                out.extend(&n.to_le_bytes()[..len]);
            }
            Cell::Text(t) => {
                let short = compressed(t);
                let far = *kind == LONG_TEXT && short.len() >= 0x100;
                if *kind == LONG_TEXT {
                    put(&mut out, !far);
                }
                if far {
                    streams.push(short);
                    out.extend(length(streams.len() << 4));
                    out.extend(length(t.encode_utf16().count() * 2));
                } else {
                    out.extend(length(short.len()));
                    out.extend(short);
                }
            }
            Cell::Bytes(b) if b.len() < 0x100 => {
                put(&mut out, true);
                out.push(b.len() as u8);
                out.extend(b);
            }
            Cell::Bytes(b) => {
                put(&mut out, false);
                streams.push(b.clone());
                // the number's highest bits, none here, come first
                out.extend(length(streams.len() << 4));
                out.extend(length(b.len()));
            }
        }
    }
    out
}

/// The database of `tables`, in a store.
#[must_use]
pub fn database(tables: &[Table]) -> Vec<u8> {
    let mut streams: Vec<Vec<u8>> = vec![Vec::new()];
    let mut first = 0x1000_0069u32.to_le_bytes().to_vec();
    first.extend([3, 0, 0, 0, 0]);
    first.extend(count(tables.len()));
    for t in tables {
        first.extend(text(t.name));
        first.extend(count(t.columns.len()));
        for (name, kind, always) in &t.columns {
            first.extend(text(name));
            first.extend([*kind, u8::from(*always)]);
            if (11..=13).contains(kind) {
                first.push(255);
            }
        }
        first.extend(count(16));
        let rows: Vec<Vec<u8>> = t.rows.iter().map(|r| row(&t.columns, r, &mut streams)).collect();
        // the clusters, the last one first, as each says the next
        let mut next = 0u32;
        for some in rows.chunks(16).rev() {
            let mut b = next.to_le_bytes().to_vec();
            // which of its sixteen places are taken
            b.extend(((1u32 << some.len()) - 1).to_le_bytes()[..2].iter());
            b.extend(some.iter().flat_map(|r| count(r.len())));
            b.extend(some.concat());
            streams.push(b);
            next = streams.len() as u32;
        }
        let mut head = [next.to_le_bytes(), [0; 4]].concat();
        head.extend(count(rows.len()));
        head.extend([0; 4]);
        streams.push(head);
        first.extend((streams.len() as u32).to_le_bytes());
        first.extend(count(0));
    }
    streams[0] = first;
    let changed = streams.len() / 2;
    store(&streams, 1, changed)
}

/// The fields a made phone's contacts may have: each one's number, its label, and what it is.
const FIELDS: [(u32, &str, &[u32]); 18] = [
    (0x00, "Last name", &[0x1000_402E]),
    (0x01, "First name", &[0x1000_402E]),
    (0x05, "Title", &[0x1000_402E]),
    (0x06, "Middle name", &[0x1000_402E]),
    (0x02, "Tel. (home)", &[0x1000_39DD, 0x1000_39DB, 0x1000_402A]),
    (
        0x04,
        "Fax (home)",
        &[0x1000_1791, 0x1000_39DE, 0x1000_39DB, 0x1000_402A],
    ),
    (0x0A, "Street (home)", &[0x1000_39DB, 0x1000_401D]),
    (0x0C, "City (home)", &[0x1000_4DF6, 0x1000_39DB, 0x1000_4DEC]),
    (0x0F, "Job title", &[0x1000_9398, 0x1000_402C]),
    (0x10, "Company", &[0x1000_4026]),
    (0x1E, "Telephone", &[0x1000_39DD, 0x1000_402A]),
    (0x1F, "Mobile", &[0x1000_3E71, 0x1000_402A]),
    (0x22, "E-mail", &[0x1000_4020]),
    (0x23, "Web address", &[0x1000_4035, 0x1000_402D]),
    (0x2D, BIRTHDAY, &[0x1000_4034, 0x1000_401F]),
    (0x2E, "Note", &[0x1000_401C, 0x1000_4025]),
    (0x30, PICTURE, &[0x1000_5DD1, 0x1000_4027]),
    (0x31, "Ringing tone", &[0x1000_6517, 0x1000_4032]),
];
/// The kind of a field that says it is a voice's number, which one from a card leaves out.
const VOICE: u32 = 0x1000_39DD;
/// Those whose text is in a table of its own.
const NAMES: [&str; 3] = ["Last name", "First name", "Company"];

/// A date, which has no text: what the phone keeps of it in the field's own words.
const BIRTHDAY: &str = "Birthday";
const DATE: [u32; 2] = [0, 4];

/// A contact's picture, whose field has no label. It is among the contact's bytes, after four zeros.
const PICTURE: &str = "Picture";
const PICTURE_AT: u32 = 4;

/// A contact's fields: the label the phone gives each ([`contacts`] has those of `FIELDS`) and its text. A field with a label
/// the person gave has it after an equals sign (`Telephone=Boat`), and one that came in a business card, which says its kinds
/// itself, an asterisk before its own (`*Tel. (home)`). The `Picture`'s text is its bytes, a character each.
pub type Fields<'a> = &'a [(&'a str, &'a str)];

/// The database of the contacts `people`, the first one's number 1.
///
/// # Panics
/// For a label no field has.
#[must_use]
pub fn contacts(people: &[Fields<'_>]) -> Vec<u8> {
    contacts_of(people, true)
}

/// [`contacts`] of a phone whose database says no label, as the 9500's: its application has them.
///
/// # Panics
/// For a label no field has.
#[must_use]
pub fn contacts_unlabelled(people: &[Fields<'_>]) -> Vec<u8> {
    contacts_of(people, false)
}

/// The database of the contacts `people`, the fields' labels in it or not.
fn contacts_of(people: &[Fields<'_>], labels: bool) -> Vec<u8> {
    let words = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let mut made_from = words(&[4]);
    made_from.extend(count(FIELDS.len()));
    for (number, label, is) in FIELDS {
        let (kept, rest) = match label {
            BIRTHDAY => (0x3000, DATE),
            PICTURE => (0x1000, [0; 2]),
            _ => (0, [0; 2]),
        };
        made_from.extend(words(&[0xFFC0_0114 | kept | (is.len() as u32 - 1) << 18]));
        made_from.extend(words(&[rest[0], rest[1], number << 22]));
        made_from.extend(words(is));
        if label == PICTURE || !labels {
            made_from.extend(words(&[0]));
        } else {
            made_from.extend(words(&[label.len() as u32]));
            made_from.extend(text(label));
        }
    }
    let number = Cell::Number;
    let row = |id: usize, kind: i64, fields: Vec<u8>, bytes: Vec<u8>, text: String| {
        let cells = [number(id as i64), number(kind), number(TIME)];
        [&cells[..], &[Cell::Bytes(fields), Cell::Bytes(bytes), Cell::Text(text)]].concat()
    };
    let none = words(&[0]);
    let mut rows = vec![row(0, 0x1000_130B, made_from, none.clone(), "\0".repeat(FIELDS.len()))];
    let (mut names, mut emails) = (Vec::new(), Vec::new());
    for (n, fields) in people.iter().enumerate() {
        let id = n + 1;
        let (mut held, mut bytes, mut texts) = (words(&[4]), none.clone(), String::new());
        held.extend(count(fields.len()));
        for ((label, value), nth) in fields.iter().zip(0u32..) {
            let (label, card) = label.strip_prefix('*').map_or((*label, false), |l| (l, true));
            let (label, own) = label.split_once('=').map_or((label, None), |(l, own)| (l, Some(own)));
            let (at, _, is) = FIELDS.iter().find(|(_, l, _)| *l == label).expect("a label of FIELDS");
            if label == BIRTHDAY {
                held.extend(words(&[at << 22 | 0x3214, DATE[0], DATE[1]]));
                continue;
            }
            if label == PICTURE {
                let picture: Vec<u8> = value.chars().map(|c| c as u8).collect();
                held.extend(words(&[at << 22 | 0x1204, 0, PICTURE_AT]));
                bytes.extend(words(&[picture.len() as u32]));
                bytes.extend(count(picture.len() << 1 | 1));
                bytes.extend(picture);
                continue;
            }
            let labelled = u32::from(own.is_some()) << 8;
            if card {
                let is: Vec<u32> = is.iter().copied().filter(|k| *k != VOICE).collect();
                held.extend(words(&[at << 22 | 4 | labelled | (is.len() as u32 - 1) << 18, 0, 0]));
                held.extend(words(&[nth << 22 | 2]));
                held.extend(words(&is));
            } else {
                held.extend(words(&[at << 22 | 0x214 | labelled, 0, 0]));
            }
            if let Some(own) = own {
                held.extend(words(&[own.chars().count() as u32]));
                held.extend(text(own));
            }
            if label == "E-mail" {
                texts += &emails.len().to_string();
                let of = [number(emails.len() as i64), number(id as i64)];
                emails.push([&of[..], &[Cell::Text((*value).to_owned())]].concat());
            } else if NAMES.contains(&label) {
                texts.push(' ');
            } else {
                texts += value;
            }
            texts.push('\0');
        }
        rows.push(row(id, 0x1000_1309, held, bytes, texts));
        let named = |l: &str| {
            let of = fields.iter().find(|(label, _)| *label == l);
            of.map_or(Cell::None, |(_, text)| Cell::Text((*text).to_owned()))
        };
        names.push(vec![
            number(id as i64),
            named("First name"),
            named("Last name"),
            named("Company"),
        ]);
    }
    database(&[
        Table {
            name: "CONTACTS",
            columns: vec![
                ("CM_Id", WORD, true),
                ("CM_Type", WORD, false),
                ("CM_Last_modified", WHEN, false),
                ("CM_Header", LONG_BYTES, false),
                ("CM_TextBlob", LONG_BYTES, false),
                ("CM_SearchableText", LONG_TEXT, false),
            ],
            rows,
        },
        Table {
            name: "IDENTITYTABLE",
            columns: vec![
                ("Parent_CMID", WORD, false),
                ("CM_FirstName", TEXT, false),
                ("CM_LastName", TEXT, false),
                ("CM_CompanyName", TEXT, false),
            ],
            rows: names,
        },
        Table {
            name: "EMAILTABLE",
            columns: vec![
                ("EMail_FieldID", WORD, true),
                ("EmailParent_CMID", WORD, false),
                ("EMailAddress", TEXT, false),
            ],
            rows: emails,
        },
    ])
}

/// A call in the log: the list it is in (1 received, 2 dialled, 3 missed, 0 none), its number, the name the phone had for it,
/// and its time in seconds after [`TIME`]'s.
pub type LogCall<'a> = (i64, &'a str, &'a str, i64);

/// The database of a phone's log: a text message, which is no call, and after it `calls`. One before another of the same number
/// in the same list says that one's number in the log.
#[must_use]
pub fn calls(calls: &[LogCall<'_>]) -> Vec<u8> {
    let number = Cell::Number;
    let text = |t: &str| match t {
        "" => Cell::None,
        t => Cell::Text(t.to_owned()),
    };
    let kinds = [
        (0x1000_550D, "Voice call"),
        (0x1000_5566, "Data call"),
        (0x1000_5567, "Fax"),
        (0x1000_5568, "Short message"),
    ];
    let kinds = kinds.iter().zip(0..);
    let message = [
        number(3),
        number(TIME),
        number(0),
        Cell::None,
        text("1515"),
        Cell::None,
        Cell::None,
    ]
    .to_vec();
    let call = |((list, phone, name, seconds), id): (&LogCall<'_>, i64)| {
        let listed = if *list == 0 { Cell::None } else { number(*list) };
        let time = number(TIME + seconds * 1_000_000);
        let after = |c: &LogCall<'_>| !phone.is_empty() && (c.0, c.1) == (*list, *phone) && c.3 > *seconds;
        let after = calls.iter().zip(1..).filter(|(c, _)| after(c)).max_by_key(|(c, _)| c.3);
        let after = after.map_or(Cell::None, |(_, id)| number(id));
        vec![number(0), time, number(id), text(name), text(phone), listed, after]
    };
    database(&[
        Table {
            name: "Event",
            columns: vec![
                ("EType", UBYTE, true),
                ("ETime", WHEN, true),
                ("Id", WORD, true),
                ("Remote", TEXT, false),
                ("Number", TEXT, false),
                ("Recent", BYTE, false),
                ("Duplicate", WORD, false),
            ],
            rows: [message].into_iter().chain(calls.iter().zip(1..).map(call)).collect(),
        },
        Table {
            name: "Type",
            columns: vec![("UId", UWORD, true), ("Description", TEXT, true), ("Id", SHORT, true)],
            rows: kinds
                .map(|((uid, name), id)| vec![number(*uid), text(name), number(id)])
                .collect(),
        },
    ])
}

/// A phone's folders of messages, by their numbers: those every phone has, and one a person made.
pub const INBOX: u32 = 0x1002;
/// The same.
pub const DRAFTS: u32 = 0x1004;
/// The same.
pub const SENT: u32 = 0x1005;
/// The same.
pub const DELETED: u32 = 0x1006;
/// The same.
pub const TEMPLATES: u32 = 0x1009;
/// The same.
pub const OWN: u32 = 0x10_0001;

/// Whom a message is with.
#[derive(Clone, Copy, Debug)]
pub enum With<'a> {
    /// It came from this number.
    From(&'a str),
    /// The same of a card, a picture or a tone, each character of its words a byte of it.
    DataFrom(&'a str),
    /// The same of an operator's settings, which the index has as a text.
    SettingsFrom(&'a str),
    /// The phone sends it to these, or sent it, in [`SENT`].
    To(&'a [&'a str]),
    /// The same of a card, a picture or a tone, each character of its words a byte of it.
    Data(&'a [&'a str]),
}

/// A phone's message.
#[derive(Clone, Copy, Debug)]
pub struct Mail<'a> {
    /// Its folder.
    pub folder: u32,
    /// Whom it is with.
    pub with: With<'a>,
    /// Its words; none in one that holds data.
    pub words: Option<&'a str>,
    /// Its time, in seconds after [`TIME`]'s; one that came also has its centre's, which is [`CENTRE`]'s quarters on.
    pub seconds: i64,
    /// It was not opened.
    pub unread: bool,
}

/// An entry of the messages' index: its number, its folder's, its flags, what it is, its kind, its time and its second line.
fn entry(number: u32, folder: u32, flags: u32, [is, kind]: [u32; 2], time: i64, line: &str) -> Vec<u8> {
    let mut b = vec![1];
    b.extend(
        [number, folder, flags, 0, 0, 0x1001, 0, is, kind]
            .iter()
            .flat_map(|w| w.to_le_bytes()),
    );
    b.extend(time.to_le_bytes());
    b.extend([0; 40]);
    b.extend(text(""));
    b.extend(text(line));
    b
}

/// A piece of a message's file: what it is, and its bytes.
fn piece(is: u32, bytes: &[u8]) -> Vec<u8> {
    [&is.to_le_bytes(), &count(bytes.len() << 1 | 1)[..], bytes].concat()
}

/// The file of the text message `m`, the `number`th. `form` is that of its receivers: 1 on the 6600, 2 on the 7610.
fn mail_file(m: &Mail<'_>, words: &str, number: u32, form: u8) -> Vec<u8> {
    let all = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let mut said = all(&[
        4,
        0x1000_3A1E,
        0x1000_0063,
        0,
        0x1000_3A1F,
        0,
        0x1000_0066,
        0,
        0x1000_3A25,
    ]);
    let words = format!("{words}\u{2029}");
    said.extend(count(words.encode_utf16().count()));
    said.extend(compressed(&words));
    let time = (TIME + m.seconds * 1_000_000).to_le_bytes();
    let to = match m.with {
        With::From(_) | With::DataFrom(_) | With::SettingsFrom(_) => &[][..],
        With::To(to) | With::Data(to) => to,
    };
    let coding = match m.with {
        With::Data(_) | With::DataFrom(_) => 4,
        With::SettingsFrom(_) => 0xF5,
        With::From(_) | With::To(_) => 0,
    };
    let mut head = vec![1, 0];
    head.extend((to.len() as u32).to_le_bytes());
    for number in to {
        head.extend([form, 0, u8::from(m.folder == SENT)]);
        head.extend([0; 11]);
        head.extend(if m.folder == SENT { time } else { [0; 8] });
        head.extend(text(number));
        head.extend(text("Anna"));
        head.extend(&[9, 0, 0, 0, 0][..if form == 2 { 5 } else { 4 }]);
    }
    head.extend([2, 0, 0, 0, 2]);
    head.extend(all(&[3, 1, number]));
    head.extend(time);
    match m.with {
        With::From(from) | With::DataFrom(from) | With::SettingsFrom(from) => {
            head.extend([0, 0x91]);
            head.extend(text("+15550100"));
            head.extend([4, 0x81]);
            head.extend(text(from));
            head.extend([0, coding]);
            head.extend((TIME + m.seconds * 1_000_000 + i64::from(CENTRE) * 900_000_000).to_le_bytes());
            head.extend(CENTRE.to_le_bytes());
        }
        With::To(to) | With::Data(to) => {
            head.extend([2, 0x81]);
            head.extend(text(""));
            head.extend([0x15, 0, 0x81]);
            head.extend(text(if m.folder == SENT { to[0] } else { "" }));
            head.extend([0, coding]);
        }
    }
    head.extend([0; 26]);
    let mut b = all(&[0x1000_3C68, 0x1000_3C68, 0, 0x008D_8E4B]);
    b.extend(count(2));
    b.extend(piece(0x1000_0F70, &said));
    b.extend(piece(0x1000_1834, &head));
    b
}

/// The files of a phone's messages, each with its path on the drive: the index, and one for each text of `messages`, whose
/// receivers are in the form `form`: 1 on the 6600, 2 on the 7610.
#[must_use]
pub fn mail(messages: &[Mail<'_>], form: u8) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let entries = texts_and_folders(messages, form, &mut files);
    files.push(index(entries));
    files
}

/// The index's entries of the phone's folders and of `messages`, whose own files go to `files`.
fn texts_and_folders(messages: &[Mail<'_>], form: u8, files: &mut Vec<(String, Vec<u8>)>) -> Vec<Vec<u8>> {
    const FOLDER: [u32; 2] = [0x1000_0F69, 0x1000_0F71];
    let folder = |number, of, name| entry(number, of, 0x5000, FOLDER, 0, name);
    let mut entries = vec![
        folder(INBOX, 0x1001, "Inbox"),
        folder(DRAFTS, 0x1001, "Drafts"),
        folder(SENT, 0x1001, "Sent"),
        folder(0x1008, 0x1001, "My folders"),
        folder(TEMPLATES, 0x1008, "Templates"),
        folder(OWN, 0x1008, "Trips"),
        folder(DELETED, 0x1001, "Deleted"),
    ];
    for (m, number) in messages.iter().zip(0x10_0004..) {
        let text = m.words.is_some() && !matches!(m.with, With::DataFrom(_));
        let kind = if text { 0x1000_102C } else { 0x1000_1262 };
        let flags = 1 | u32::from(m.unread) << 5;
        let time = TIME + m.seconds * 1_000_000;
        let line = match m.with {
            With::From(from) | With::DataFrom(from) | With::SettingsFrom(from) => from,
            With::To(to) | With::Data(to) => to.first().copied().unwrap_or_default(),
        };
        entries.push(entry(number, m.folder, flags, [0x1000_0F6A, kind], time, line));
        if let Some(words) = m.words {
            let path = format!("System/Mail/00001001_S/{:x}/{number:08x}", number & 15);
            files.push((path, mail_file(m, words, number, form)));
        }
    }
    entries
}

/// The index of the messages, with its path.
fn index(mut entries: Vec<Vec<u8>>) -> (String, Vec<u8>) {
    let all = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let mut list = all(&[1, 0x10_0100, entries.len() as u32]);
    list.extend((4..4 + entries.len() as u32).flat_map(u32::to_le_bytes));
    let mut streams = vec![list, all(&[0]), all(&[1, 2])];
    streams.append(&mut entries);
    ("System/Mail/Index".to_owned(), store(&streams, 3, 2))
}
