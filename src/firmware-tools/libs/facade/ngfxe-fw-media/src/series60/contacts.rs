// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's contacts, from its database of them (`System/Data/Contacts.cdb`) \[C:run: the 7610's and the
//! 6600's\].
//!
//! A contact is a row that says its fields, and one text with what they hold, field after field. Its names and its e-mail
//! addresses are in tables of their own, and its picture is among bytes of its own, at a place its field says. What a field
//! is, its label with it, is said once, by the row 0 that every contact is made from: the labels are in the phone's
//! language. The 9500's row 0 has none: its application has them, and here a company and a job title are called as a
//! business card's are \[C:run\]. A number that came in a business card or by a synchronisation is a field of kinds of its own, which it says
//! itself as the row 0 does; its label is still that of the row 0's field it goes by \[C:run\].

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use alloc::{format, vec};

use ngfxe_fmt_symbian::database::{Database, Row, Value};
use ngfxe_fmt_symbian::store::Values;
use ngfxe_media::personal::{Contact, Number, NumberKind};

use super::kept::{Kept, plain};

/// The kinds of row: a contact, and the one they are made from. Others are groups of contacts.
const CONTACT: i64 = 0x1000_1309;
const MADE_FROM: i64 = 0x1000_130B;

/// What a field may be, as the phone numbers it.
mod is {
    pub(super) const HOME: u32 = 0x1000_39DB;
    pub(super) const WORK: u32 = 0x1000_39DA;
    pub(super) const FAX: u32 = 0x1000_39DE;
    pub(super) const MOBILE: u32 = 0x1000_3E71;
    pub(super) const NUMBER: u32 = 0x1000_402A;
    pub(super) const EMAIL: u32 = 0x1000_4020;
    pub(super) const WEB: u32 = 0x1000_402D;
    pub(super) const NAME: u32 = 0x1000_402E;
    pub(super) const COMPANY: u32 = 0x1000_4026;
    pub(super) const JOB_TITLE: u32 = 0x1000_402C;
    pub(super) const NOTE: u32 = 0x1000_4025;
    pub(super) const TONE: u32 = 0x1000_6517;
    pub(super) const PICTURE: u32 = 0x1000_4027;
    /// The parts of an address, as an envelope has them: the whole of it, the box, the extension, the street, the postal
    /// code, the city, the state, the country.
    pub(super) const ADDRESS: [u32; 8] = [
        0x1000_4022,
        0x1000_4DEA,
        0x1000_4DEB,
        0x1000_401D,
        0x1000_4DEE,
        0x1000_4DEC,
        0x1000_4DED,
        0x1000_4DEF,
    ];
}

/// A field as the row 0 says it.
#[derive(Debug)]
struct Field {
    label: String,
    is: Vec<u32>,
    /// How it is kept.
    kept: u32,
}

/// A field's first word says how it is kept, the number of the row 0's field it goes by, whether that one says what it is,
/// or how many kinds after the first are here, and whether its label is after it.
const KEPT: u32 = 0x3000;
/// A text, among the row's texts, and bytes, at a place among the row's bytes. A date is neither.
const TEXT: u32 = 0;
const BYTES: u32 = 0x1000;
const FROM_ROW_0: u32 = 0x200;
const LABEL: u32 = 0x100;

/// A label, after the number of its characters.
fn label(v: &mut Values<'_>) -> Option<String> {
    if v.u32()? == 0 { Some(String::new()) } else { v.text() }
}

/// What the field with the first word `flags` says of itself: its number among those of its row, and what it is.
fn kinds(v: &mut Values<'_>, flags: u32) -> Option<(u32, Vec<u32>)> {
    let number = v.u32()?.wrapping_shr(22);
    // what it is, and up to fifteen more
    let is = (0..=flags.wrapping_shr(18) & 0xF)
        .map(|_| v.u32())
        .collect::<Option<_>>()?;
    Some((number, is))
}

/// The fields a contact may have, by their numbers, from the row 0's.
fn fields(row: &Row) -> Option<BTreeMap<u32, Field>> {
    let mut v = Values::new(row.bytes("CM_Header")?);
    v.u32()?;
    let mut out = BTreeMap::new();
    for _ in 0..v.count()? {
        let flags = v.u32()?;
        v.take(8)?;
        let (number, is) = kinds(&mut v, flags)?;
        let label = label(&mut v)?;
        let kept = flags & KEPT;
        out.insert(number, Field { label, is, kept });
    }
    (v.left() == 0).then_some(out)
}

/// A field a contact has: what it is, its label, the person's own if they gave it one, and its text.
#[derive(Debug)]
struct Held {
    is: Vec<u32>,
    label: String,
    text: String,
}

/// The bytes at the place `at` of the row's.
fn bytes_at(row: &Row, at: u32) -> Option<&[u8]> {
    let mut v = Values::new(row.bytes("CM_TextBlob")?);
    v.take(usize::try_from(at).ok()?)?;
    let len = v.u32()?;
    let said = len.checked_mul(2)?.checked_add(1)?;
    v.count().filter(|n| *n == said)?;
    v.take(usize::try_from(len).ok()?)
}

/// The fields of the contact `row` that hold a text, and its picture.
fn held(row: &Row, fields: &BTreeMap<u32, Field>) -> Option<(Vec<Held>, Vec<u8>)> {
    let texts = match row.value("CM_SearchableText") {
        None => "",
        Some(Value::Text(t)) => t,
        Some(_) => return None,
    };
    let mut texts = texts.split_terminator('\0');
    let mut v = Values::new(row.bytes("CM_Header")?);
    v.u32()?;
    let (mut out, mut picture) = (Vec::new(), Vec::new());
    for _ in 0..v.count()? {
        let flags = v.u32()?;
        // where its bytes are, or its date
        let rest = v.take(8)?;
        let by = fields.get(&flags.wrapping_shr(22));
        let is = if flags & FROM_ROW_0 == 0 {
            kinds(&mut v, flags)?.1
        } else {
            by.filter(|f| f.kept == flags & KEPT)?.is.clone()
        };
        let label = if flags & LABEL == 0 {
            by.map(|f| f.label.clone()).unwrap_or_default()
        } else {
            plain(&label(&mut v)?)
        };
        let kept = flags & KEPT;
        if kept == TEXT {
            let text = plain(texts.next().filter(|_| *rest == [0; 8])?);
            out.push(Held { is, label, text });
        } else if kept == BYTES && is.contains(&is::PICTURE) {
            let at = u32::from_le_bytes(*rest.last_chunk()?);
            // the phone fills its picture up with zeros; one that does not read costs the contact nothing else
            let bytes = bytes_at(row, at).unwrap_or_default();
            let len = bytes
                .iter()
                .rposition(|b| *b != 0)
                .map_or(0, |last| last.saturating_add(1));
            picture = bytes.get(..len)?.to_vec();
        }
    }
    (v.left() == 0 && texts.next().is_none()).then_some((out, picture))
}

/// What the number in a field that `is` these is.
fn number_kind(is: &[u32]) -> NumberKind {
    let kinds = [
        (is::FAX, NumberKind::Fax),
        (is::MOBILE, NumberKind::Mobile),
        (is::HOME, NumberKind::Home),
        (is::WORK, NumberKind::Work),
    ];
    let of = kinds.iter().find(|(k, _)| is.contains(k));
    of.map_or(NumberKind::General, |(_, kind)| *kind)
}

/// The database's rows a contact is made of.
struct Tables {
    fields: BTreeMap<u32, Field>,
    names: BTreeMap<i64, Row>,
    /// The e-mail addresses, by contact and number.
    emails: BTreeMap<(i64, i64), String>,
}

/// The contact in `row`, whole; `None` where something in it is not understood.
fn contact(row: &Row, tables: &Tables) -> Option<Contact> {
    let id = row.number("CM_Id")?;
    let named = tables.names.get(&id)?;
    let name = |column: &str| match named.value(column) {
        None => Some(String::new()),
        Some(Value::Text(t)) => Some(plain(t)),
        Some(_) => None,
    };
    let (first, last, company) = (name("CM_FirstName")?, name("CM_LastName")?, name("CM_CompanyName")?);
    let (held, picture) = held(row, &tables.fields)?;
    let mut out = Contact {
        location: u16::try_from(id).ok()?,
        picture,
        ..Contact::default()
    };
    // what a name has before the two in the table, between them and after them, as a title: a contact's fields say its
    // text, and of the table's a blank
    let (mut around, mut tabled): ([Vec<String>; 3], usize) = Default::default();
    // at home, at work, and of no said place: each one's parts in an envelope's order
    let mut addresses: [Vec<(usize, String)>; 3] = Default::default();
    for Held { is: kinds, label, text } in held {
        let is = |kind: u32| kinds.contains(&kind);
        let text = if is(is::NAME) {
            if text.trim().is_empty() {
                tabled = tabled.saturating_add(1).min(2);
            } else {
                around.get_mut(tabled)?.push(text);
            }
            continue;
        } else if is(is::EMAIL) {
            plain(tables.emails.get(&(id, text.parse().ok()?))?)
        } else if is(is::COMPANY) {
            company.clone()
        } else {
            text
        };
        if text.is_empty() {
            continue;
        }
        let part = is::ADDRESS.iter().position(|k| is(*k));
        if let Some(part) = part {
            let place = if is(is::HOME) {
                0
            } else if is(is::WORK) {
                1
            } else {
                2
            };
            addresses.get_mut(place)?.push((part, text));
        } else if is(is::NUMBER) {
            out.numbers.push(Number {
                kind: number_kind(&kinds),
                number: text,
            });
        } else if is(is::EMAIL) {
            out.emails.push(text);
        } else if is(is::WEB) {
            out.urls.push(text);
        } else if is(is::NOTE) {
            out.notes.push(text);
        } else {
            let label = match label.as_str() {
                "" if is(is::COMPANY) => "Company",
                "" if is(is::JOB_TITLE) => "Job title",
                said => said,
            };
            // the phone names a tone by its file
            let text = match text.rsplit_once('\\') {
                Some((_, file)) if is(is::TONE) => file,
                _ => &text,
            };
            out.notes.push(if label.is_empty() {
                text.to_string()
            } else {
                format!("{label}: {text}")
            });
        }
    }
    let [before, between, after] = around;
    let name: Vec<String> = [before, vec![first], between, vec![last], after].concat();
    let name: Vec<&str> = name.iter().map(|n| n.trim()).filter(|n| !n.is_empty()).collect();
    out.name = name.join(" ");
    for mut parts in addresses.into_iter().filter(|p| !p.is_empty()) {
        parts.sort_by_key(|(part, _)| *part);
        let parts: Vec<String> = parts.into_iter().map(|(_, text)| text).collect();
        out.addresses.push(parts.join(", "));
    }
    Some(out)
}

/// The contacts in `file`; `None` where it does not read as a database of them.
pub(super) fn read(file: &[u8]) -> Option<Kept<Contact>> {
    let db = Database::open(file)?;
    let rows = db.rows("CONTACTS")?;
    let of = |kind: i64| rows.rows.iter().filter(move |r| r.number("CM_Type") == Some(kind));
    let tables = Tables {
        fields: of(MADE_FROM).find_map(fields)?,
        names: db
            .rows("IDENTITYTABLE")?
            .rows
            .into_iter()
            .filter_map(|r| Some((r.number("Parent_CMID")?, r)))
            .collect(),
        emails: db
            .rows("EMAILTABLE")?
            .rows
            .iter()
            .filter_map(|r| {
                let of = (r.number("EmailParent_CMID")?, r.number("EMail_FieldID")?);
                Some((of, r.text("EMailAddress")?.to_string()))
            })
            .collect(),
    };
    Some(Kept::of(of(CONTACT).map(|r| contact(r, &tables)), rows.lost))
}
