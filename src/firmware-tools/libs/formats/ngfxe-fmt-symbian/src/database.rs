// SPDX-License-Identifier: MPL-2.0

//! A Symbian OS database: tables of rows in a permanent file store ([`crate::store`]), as the phone's contacts and its log
//! are.
//!
//! The store's first stream says the tables, their columns and each one's stream of rows; that names a chain of clusters of
//! up to sixteen rows. A row has its columns' values one after the other, a bit before each that may be missing, and a long
//! value in the row or in a stream of its own \[C:run: the contacts, the logs and the settings of a 7610 and a 6600\]. A row
//! that does not read is counted and left out, and so are those a table says it has and its chain does not hold.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::store::{Store, Values};

/// The most tables and columns read: a phone's databases have eight, of nineteen columns.
const MAX: u32 = 256;

/// A value of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A number, a bit, or a time in microseconds.
    Number(i64),
    /// A text.
    Text(String),
    /// Bytes.
    Bytes(Vec<u8>),
    /// A value that is there and does not read.
    Unread,
}

/// A column's type, by its number in the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Bit,
    /// A whole number of so many bytes, with a sign or without.
    Whole(usize, bool),
    /// A fraction, of so many bytes.
    Fraction(usize),
    Text8,
    Text16,
    Binary,
    Long8,
    Long16,
    LongBinary,
}

impl Kind {
    const fn of(n: u8) -> Option<Kind> {
        Some(match n {
            0 => Kind::Bit,
            1 => Kind::Whole(1, true),
            2 => Kind::Whole(1, false),
            3 => Kind::Whole(2, true),
            4 => Kind::Whole(2, false),
            5 => Kind::Whole(4, true),
            6 => Kind::Whole(4, false),
            7 | 10 => Kind::Whole(8, true),
            8 => Kind::Fraction(4),
            9 => Kind::Fraction(8),
            11 => Kind::Text8,
            12 => Kind::Text16,
            13 => Kind::Binary,
            14 => Kind::Long8,
            15 => Kind::Long16,
            16 => Kind::LongBinary,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
struct Column {
    name: Arc<str>,
    kind: Kind,
    /// Every row has it.
    always: bool,
}

#[derive(Clone, Debug)]
struct Table {
    name: String,
    columns: Vec<Column>,
    /// The number of its stream of rows.
    rows: u32,
}

/// A database's tables. It borrows the file.
#[derive(Clone, Debug)]
pub struct Database<'a> {
    store: Store<'a>,
    tables: Vec<Table>,
}

/// A table's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    /// Those that read.
    pub rows: Vec<Row>,
    /// How many more the table has.
    pub lost: usize,
}

/// A row: its values by their columns' names, those that are missing left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row(Vec<(Arc<str>, Value)>);

impl Row {
    /// The value of `column`; `None` where the row has none.
    #[must_use]
    pub fn value(&self, column: &str) -> Option<&Value> {
        self.0.iter().find(|(name, _)| **name == *column).map(|(_, v)| v)
    }

    /// The number in `column`.
    #[must_use]
    pub fn number(&self, column: &str) -> Option<i64> {
        match self.value(column)? {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// The text in `column`.
    #[must_use]
    pub fn text(&self, column: &str) -> Option<&str> {
        match self.value(column)? {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }

    /// The bytes in `column`.
    #[must_use]
    pub fn bytes(&self, column: &str) -> Option<&[u8]> {
        match self.value(column)? {
            Value::Bytes(b) => Some(b),
            _ => None,
        }
    }
}

/// A row's bits, a byte of them at a time, the lowest first.
#[derive(Default)]
struct Bits {
    byte: u8,
    left: u8,
}

impl Bits {
    fn next(&mut self, v: &mut Values<'_>) -> Option<bool> {
        if self.left == 0 {
            (self.byte, self.left) = (v.u8()?, 8);
        }
        let bit = self.byte & 1 == 1;
        self.byte = self.byte.wrapping_shr(1);
        self.left = self.left.saturating_sub(1);
        Some(bit)
    }
}

/// The table `v` is at.
fn table(v: &mut Values<'_>) -> Option<Table> {
    let name = v.text()?;
    let mut columns = Vec::new();
    for _ in 0..v.count().filter(|n| *n <= MAX)? {
        let name = v.text()?.into();
        let kind = Kind::of(v.u8()?)?;
        let always = v.u8()? & 1 == 1;
        if matches!(kind, Kind::Text8 | Kind::Text16 | Kind::Binary) {
            // the most it holds
            v.u8()?;
        }
        columns.push(Column { name, kind, always });
    }
    v.count()?;
    let rows = v.u32()?;
    // its indexes
    for _ in 0..v.count().filter(|n| *n <= MAX)? {
        v.text()?;
        v.take(2)?;
        for _ in 0..v.count().filter(|n| *n <= MAX)? {
            v.text()?;
            v.take(2)?;
        }
        v.u32()?;
    }
    Some(Table { name, columns, rows })
}

impl<'a> Database<'a> {
    /// The database in `file`; `None` where it is none, or what says its tables does not read.
    #[must_use]
    pub fn open(file: &'a [u8]) -> Option<Database<'a>> {
        let store = Store::open(file)?;
        let first = store.stream(store.root())?;
        let mut v = Values::new(&first);
        // its type, its version, and a stream's number
        v.take(9)?;
        let mut tables = Vec::new();
        for _ in 0..v.count().filter(|n| *n <= MAX)? {
            tables.push(table(&mut v)?);
        }
        Some(Database { store, tables })
    }

    /// The rows of `table`; `None` where the database has no such table, or where its rows are does not read.
    #[must_use]
    pub fn rows(&self, table: &str) -> Option<Rows> {
        let table = self.tables.iter().find(|t| t.name == table)?;
        let head = self.store.stream(table.rows)?;
        let mut v = Values::new(&head);
        let (first, _, said) = (v.u32()?, v.u32()?, v.count()?);
        let mut rows = Vec::new();
        let (mut next, mut met) = (first, BTreeSet::new());
        // no two rows have the same bytes, so all together they are no more than the file
        let mut left = self.store.len();
        // nor are there more values than bytes, though a bit is one
        let mut values = left;
        while next != 0 && met.insert(next) {
            let Some(cluster) = self.store.stream(next) else { break };
            let Some(rest) = left.checked_sub(cluster.len()) else {
                break;
            };
            left = rest;
            let mut v = Values::new(&cluster);
            let (Some(after), Some(used)) = (v.u32(), v.u16()) else {
                break;
            };
            let lengths: Option<Vec<usize>> = (0..used.count_ones())
                .map(|_| usize::try_from(v.count()?).ok())
                .collect();
            for len in lengths.unwrap_or_default() {
                let Some(bytes) = v.take(len) else { break };
                rows.extend(self.row(table, bytes, &mut left, &mut values));
            }
            next = after;
        }
        let lost = usize::try_from(said).ok()?.saturating_sub(rows.len());
        Some(Rows { rows, lost })
    }

    /// The row in `bytes`. A value in a stream of its own takes its bytes of the `left` ones, and each is one of `values`.
    fn row(&self, table: &Table, bytes: &[u8], left: &mut usize, values: &mut usize) -> Option<Row> {
        let mut v = Values::new(bytes);
        v.length()?;
        let mut bits = Bits::default();
        let mut row = Vec::new();
        for c in &table.columns {
            // a row ends with its last value
            if v.left() == 0 && bits.left == 0 && !c.always {
                break;
            }
            if !c.always && !bits.next(&mut v)? {
                continue;
            }
            *values = values.checked_sub(1)?;
            row.push((c.name.clone(), self.value(c.kind, &mut v, &mut bits, left)?));
        }
        (v.left() == 0).then_some(Row(row))
    }

    fn value(&self, kind: Kind, v: &mut Values<'_>, bits: &mut Bits, left: &mut usize) -> Option<Value> {
        let long = matches!(kind, Kind::Long8 | Kind::Long16 | Kind::LongBinary);
        if long && !bits.next(v)? {
            let number = u32::try_from(v.length()?).ok()?;
            // the number's highest bits come first
            let number = number.wrapping_shr(4) | number.wrapping_shl(24) & 0x0F00_0000;
            let len = v.length()?;
            let Some(bytes) = self.store.stream(number) else {
                return Some(Value::Unread);
            };
            let Some(rest) = left.checked_sub(bytes.len()) else {
                return Some(Value::Unread);
            };
            *left = rest;
            return Some(match kind {
                Kind::LongBinary if bytes.len() == len => Value::Bytes(bytes.into_owned()),
                // compressed as a short one is; the length is that of its two-byte characters [C:run: notes of 420 letters
                // of a 7610 and a 6600]
                Kind::Long16 if len.is_multiple_of(2) => crate::scsu::expand(&bytes, Some(len.wrapping_shr(1)))
                    .filter(|(_, taken)| *taken == bytes.len())
                    .map_or(Value::Unread, |(text, _)| Value::Text(text)),
                // an eight-bit one has not been seen
                _ => Value::Unread,
            });
        }
        let latin = |b: &[u8]| Value::Text(b.iter().copied().map(char::from).collect());
        Some(match kind {
            Kind::Bit => Value::Number(i64::from(bits.next(v)?)),
            Kind::Whole(1, true) => Value::Number(i64::from(i8::from_le_bytes([v.u8()?]))),
            Kind::Whole(1, false) => Value::Number(i64::from(v.u8()?)),
            Kind::Whole(2, true) => Value::Number(i64::from(i16::from_le_bytes(v.u16()?.to_le_bytes()))),
            Kind::Whole(2, false) => Value::Number(i64::from(v.u16()?)),
            Kind::Whole(4, true) => Value::Number(i64::from(i32::from_le_bytes(v.u32()?.to_le_bytes()))),
            Kind::Whole(4, false) => Value::Number(i64::from(v.u32()?)),
            Kind::Whole(..) => Value::Number(i64::from_le_bytes(v.u64()?.to_le_bytes())),
            Kind::Fraction(n) => Value::Bytes(v.take(n)?.to_vec()),
            Kind::Text8 | Kind::Long8 => latin(short(v)?),
            Kind::Binary | Kind::LongBinary => Value::Bytes(short(v)?.to_vec()),
            Kind::Text16 | Kind::Long16 => {
                let n = v.length()?;
                Value::Text(crate::scsu::expand(v.take(n)?, None)?.0)
            }
        })
    }
}

/// Bytes after one that says how many.
fn short<'b>(v: &mut Values<'b>) -> Option<&'b [u8]> {
    let n = v.u8()?;
    v.take(usize::from(n))
}
