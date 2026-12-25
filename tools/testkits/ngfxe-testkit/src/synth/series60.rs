// SPDX-License-Identifier: MPL-2.0

//! The files a Series 60 phone keeps a person's data in, written as the phone writes them: a permanent file store
//! ([`store`]), a database in one ([`database`]), and in those a phone's contacts ([`contacts`]) and its calls
//! ([`calls`]). `ngfxe-fmt-symbian`'s `store` and `database` have the layout. Validated by: the 7610's and the 6600's files,
//! whose tables, columns and fields these follow; indexes and the head's sum are left out. The names and numbers are made up.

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
            b.extend(((before.len() + n + 1) as u32).to_le_bytes());
            b.extend(p.to_le_bytes());
        }
        list = frame(&mut file, LIST, &b);
    }
    file[24..28].copy_from_slice(&(list + 12).to_le_bytes());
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
    /// A text.
    Text(String),
    /// Bytes in the row, and in a stream of their own where a row does not hold them.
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
                if *kind == LONG_TEXT {
                    put(&mut out, true);
                }
                let t = compressed(t);
                out.extend(length(t.len()));
                out.extend(t);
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
const FIELDS: [(u32, &str, &[u32]); 15] = [
    (0x00, "Last name", &[0x1000_402E]),
    (0x01, "First name", &[0x1000_402E]),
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
    (0x31, "Ringing tone", &[0x1000_6517, 0x1000_4032]),
];
/// Those whose text is in a table of its own.
const NAMES: [&str; 3] = ["Last name", "First name", "Company"];

/// A date, which has no text: what the phone keeps of it in the field's own words.
const BIRTHDAY: &str = "Birthday";
const DATE: [u32; 2] = [0, 4];

/// A contact's fields: the label the phone gives each ([`contacts`] has those of `FIELDS`) and its text. A field with a label
/// the person gave has it after an equals sign (`Telephone=Boat`).
pub type Fields<'a> = &'a [(&'a str, &'a str)];

/// The database of the contacts `people`, the first one's number 1.
///
/// # Panics
/// For a label no field has.
#[must_use]
pub fn contacts(people: &[Fields<'_>]) -> Vec<u8> {
    let words = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let mut made_from = words(&[4]);
    made_from.extend(count(FIELDS.len()));
    for (number, label, is) in FIELDS {
        let (date, rest) = if label == BIRTHDAY { (0x3000, DATE) } else { (0, [0; 2]) };
        made_from.extend(words(&[0xFFC0_0114 | date | (is.len() as u32 - 1) << 18]));
        made_from.extend(words(&[rest[0], rest[1], number << 22]));
        made_from.extend(words(is));
        made_from.extend(words(&[label.len() as u32]));
        made_from.extend(text(label));
    }
    let number = Cell::Number;
    let row = |id: usize, kind: i64, fields: Vec<u8>, text: String| {
        let cells = [number(id as i64), number(kind), number(TIME), Cell::Bytes(fields)];
        [&cells[..], &[Cell::Text(text)]].concat()
    };
    let mut rows = vec![row(0, 0x1000_130B, made_from, "\0".repeat(FIELDS.len()))];
    let (mut names, mut emails) = (Vec::new(), Vec::new());
    for (n, fields) in people.iter().enumerate() {
        let id = n + 1;
        let (mut held, mut texts) = (words(&[4]), String::new());
        held.extend(count(fields.len()));
        for (label, value) in *fields {
            let (label, own) = label.split_once('=').map_or((*label, None), |(l, own)| (l, Some(own)));
            let (at, ..) = FIELDS.iter().find(|(_, l, _)| *l == label).expect("a label of FIELDS");
            if label == BIRTHDAY {
                held.extend(words(&[at << 22 | 0x3214, DATE[0], DATE[1]]));
                continue;
            }
            held.extend(words(&[at << 22 | 0x214 | u32::from(own.is_some()) << 8, 0, 0]));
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
        rows.push(row(id, 0x1000_1309, held, texts));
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
