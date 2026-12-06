// SPDX-License-Identifier: MPL-2.0

//! What each byte of a snapshot is: the snapshot schema file, read, checked against its snapshot, and used to name the
//! field a differing byte belongs to ([`crate::diff`]).
//!
//! The file (`<snapshot>.schema.tsv`, beside its snapshot): tab-separated, LF-terminated, one header line of the 14
//! [`COLUMNS`], then one row per state-primitive call in visit order, each section's `section` row first; numbers
//! decimal. A row saves `length` = `elem` × `count` bytes at `offset` in its section's payload (`at` in the file);
//! `skip`, `unused` and `cover` rows name bytes of a model's struct and save none. The rows that save bytes tile each
//! section exactly.
//!
//! Read the schema beside its snapshot, never another's: a section whose length varies (the NOR's changed chunks, the
//! scheduler's pending events, the poll detector's pages) has a different layout at each point.
//!
//! [`record`] writes one during a save, a row per primitive call, named through
//! [`ngfxe_emu_core::Visitor::name_field`]; it needs `ngfxe-emu-core`'s `schema-names` feature, which the web module
//! leaves out. `tests/tests/schema_rows.rs` compares [`Schema::layout`] at the boot's 16 points with
//! `tests/golden/schema/boot-layout.tsv`.
//!
//! Everything here works on bytes and text, never files.

mod record;

pub use record::{Recorder, record};

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::fmt::Write as _;

use crate::d4sn::{self, Section};

/// The header line's columns, in order; a new column goes at the end.
pub const COLUMNS: [&str; 14] = [
    "section", "version", "offset", "length", "at", "kind", "elem", "count", "cbytes", "name", "where", "func", "nth",
    "note",
];

/// The kinds that name bytes of a model's struct and save none.
pub const NAMING: [&str; 3] = ["skip", "unused", "cover"];

/// The kinds whose elements are signed.
pub const SIGNED: [&str; 6] = ["i8", "i16", "i32", "i64", "int", "i16s"];

/// One row of a schema.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Row {
    /// The registry entry the bytes are in.
    pub section: String,
    /// Its version.
    pub version: u32,
    /// The bytes' offset in the section's payload.
    pub offset: u64,
    /// How many bytes the row saves (`elem` × `count`; 0 for a naming row).
    pub length: u64,
    /// The first byte's offset in the file (the payload's own plus the 64-byte header).
    pub at: u64,
    /// The primitive that wrote them (`u8` … `mark`), `section` for a section's whole payload, or a naming kind.
    pub kind: String,
    /// One element's width on the wire.
    pub elem: u64,
    /// How many elements.
    pub count: u64,
    /// The size of the object the call names (0 for a value: `same_*`, `mark`).
    pub cbytes: u64,
    /// The expression the visit passed (`u->rtc.sec`), a leading `&` and enclosing parentheses dropped.
    pub name: String,
    /// The call's `file:line` from the source root (the `where` column).
    pub site: String,
    /// The visit function.
    pub func: String,
    /// Earlier rows of the same call site in the section: a loop's index when the loop has one call at that line.
    pub nth: u64,
    /// A fact's reason, a skip's reason, `live=L cap=C`, or a mark's tag.
    pub note: String,
    /// The row's line in the schema file (the header is line 1).
    pub line: usize,
}

impl Row {
    /// Whether it is a section's own row (its whole payload).
    #[must_use]
    pub fn is_section(&self) -> bool {
        self.kind == "section"
    }

    /// Whether it is a naming row ([`NAMING`]).
    #[must_use]
    pub fn is_naming(&self) -> bool {
        NAMING.contains(&self.kind.as_str())
    }

    /// Whether its elements are signed.
    #[must_use]
    pub fn is_signed(&self) -> bool {
        SIGNED.contains(&self.kind.as_str())
    }

    /// Whether its bytes are part of its section's tiling.
    #[must_use]
    pub fn saves_bytes(&self) -> bool {
        !self.is_section() && self.length != 0
    }

    /// Whether `offset` (of the section's payload) lies in the row's bytes.
    #[must_use]
    pub fn holds(&self, offset: u64) -> bool {
        self.offset <= offset && offset - self.offset < self.length
    }

    /// The index of the element that holds `offset` (a byte's index for a `bytes` row).
    #[must_use]
    pub fn element(&self, offset: u64) -> u64 {
        offset.saturating_sub(self.offset) / self.elem.max(1)
    }

    /// The row as `name #nth (kind, where, func) -- note`; `#nth` is the call site's pass (a loop's index), not an
    /// element. A row without a call site ([`record`]'s) reads `name #nth (kind)`.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut s = self.name.clone();
        if self.nth != 0 {
            s.push_str(&format!(" #{}", self.nth));
        }
        if self.site.is_empty() && self.func.is_empty() {
            s.push_str(&format!(" ({})", self.kind));
        } else {
            s.push_str(&format!(" ({}, {}, {})", self.kind, self.site, self.func));
        }
        if !self.note.is_empty() {
            s.push_str(" -- ");
            s.push_str(&self.note);
        }
        s
    }

    /// The row as a schema file line, without the line end; a tab or line break inside a text column becomes a space.
    #[must_use]
    pub fn to_line(&self) -> String {
        let text = |t: &str| t.replace(['\t', '\r', '\n'], " ");
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            text(&self.section),
            self.version,
            self.offset,
            self.length,
            self.at,
            text(&self.kind),
            self.elem,
            self.count,
            self.cbytes,
            text(&self.name),
            text(&self.site),
            text(&self.func),
            self.nth,
            text(&self.note)
        )
    }

    /// Whether the row is part of [`Schema::layout`]: every row but the naming ones.
    #[must_use]
    pub fn in_layout(&self) -> bool {
        !self.is_naming()
    }

    /// The row's layout columns, tab-separated: `section`, `version`, `offset`, `length`, `at`, `kind`, `elem`,
    /// `count`, `name`.
    #[must_use]
    pub fn layout(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.section,
            self.version,
            self.offset,
            self.length,
            self.at,
            self.kind,
            self.elem,
            self.count,
            self.name.replace(['\t', '\r', '\n'], " ")
        )
    }
}

/// A schema file that does not read.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SchemaError {
    /// The line (1 is the header).
    pub line: usize,
    /// Why.
    pub why: String,
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.why)
    }
}

impl core::error::Error for SchemaError {}

/// A whole schema: its rows in file order, indexed by section.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Schema {
    rows: Vec<Row>,
    /// Per section: its rows' indices, in file order.
    by_section: BTreeMap<String, Vec<usize>>,
    /// Per section: its byte-saving rows' indices, in file order (by offset when the schema tiles).
    saved: BTreeMap<String, Vec<usize>>,
}

fn int<T: core::str::FromStr>(v: &str, col: &str, line: usize) -> Result<T, SchemaError> {
    v.parse().map_err(|_| SchemaError {
        line,
        why: format!("column `{col}` is `{v}`, not a number"),
    })
}

impl Schema {
    /// Parses a schema file's text.
    ///
    /// # Errors
    ///
    /// A header that is not [`COLUMNS`], a row without 14 fields, a number column that is not a number.
    pub fn parse(text: &str) -> Result<Schema, SchemaError> {
        let mut lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
        if text.ends_with('\n') {
            lines.pop(); // the newline that ends the last row
        }
        let head: Vec<&str> = lines.first().copied().unwrap_or_default().split('\t').collect();
        if head != COLUMNS {
            return Err(SchemaError {
                line: 1,
                why: format!(
                    "not a schema file (header {:?}...)",
                    head.iter().take(4).collect::<Vec<_>>()
                ),
            });
        }
        let mut rows = Vec::with_capacity(lines.len().saturating_sub(1));
        for (k, raw) in lines.iter().enumerate().skip(1) {
            let line = k + 1;
            let c: Vec<&str> = raw.split('\t').collect();
            if c.len() != COLUMNS.len() {
                return Err(SchemaError {
                    line,
                    why: format!("{} fields, not {}", c.len(), COLUMNS.len()),
                });
            }
            rows.push(Row {
                section: c[0].to_owned(),
                version: int(c[1], "version", line)?,
                offset: int(c[2], "offset", line)?,
                length: int(c[3], "length", line)?,
                at: int(c[4], "at", line)?,
                kind: c[5].to_owned(),
                elem: int(c[6], "elem", line)?,
                count: int(c[7], "count", line)?,
                cbytes: int(c[8], "cbytes", line)?,
                name: c[9].to_owned(),
                site: c[10].to_owned(),
                func: c[11].to_owned(),
                nth: int(c[12], "nth", line)?,
                note: c[13].to_owned(),
                line,
            });
        }
        Ok(Schema::from_rows(rows))
    }

    /// A schema of these rows (in file order).
    #[must_use]
    pub fn from_rows(rows: Vec<Row>) -> Schema {
        let mut by_section: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut saved: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, r) in rows.iter().enumerate() {
            by_section.entry(r.section.clone()).or_default().push(i);
            if r.saves_bytes() {
                saved.entry(r.section.clone()).or_default().push(i);
            }
        }
        Schema {
            rows,
            by_section,
            saved,
        }
    }

    /// Every row, in file order.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The sections' own rows, in file order.
    pub fn sections(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.is_section())
    }

    /// Every row of `section`, in file order.
    pub fn section_rows<'a>(&'a self, section: &str) -> impl Iterator<Item = &'a Row> {
        self.by_section
            .get(section)
            .into_iter()
            .flatten()
            .map(|&i| &self.rows[i])
    }

    /// The rows of `section` that save bytes, in file order.
    pub fn saved_rows<'a>(&'a self, section: &str) -> impl Iterator<Item = &'a Row> {
        self.saved.get(section).into_iter().flatten().map(|&i| &self.rows[i])
    }

    /// The row that holds byte `offset` of `section`'s payload (a binary search of its byte-saving rows); `None` for a
    /// gap, past the end, or a section the schema lacks.
    #[must_use]
    pub fn field(&self, section: &str, offset: u64) -> Option<&Row> {
        let idx = self.saved.get(section)?;
        let k = idx.partition_point(|&i| self.rows[i].offset <= offset);
        let r = &self.rows[idx[k.checked_sub(1)?]];
        r.holds(offset).then_some(r)
    }

    /// The schema file's text, as [`Schema::parse`] reads it.
    #[must_use]
    pub fn to_tsv(&self) -> String {
        let mut s = COLUMNS.join("\t");
        s.push('\n');
        for r in &self.rows {
            s.push_str(&r.to_line());
            s.push('\n');
        }
        s
    }

    /// A [`Row::layout`] line per row in file order, the naming rows left out: what the bytes are, never what they
    /// hold.
    #[must_use]
    pub fn layout(&self) -> String {
        let mut s = String::new();
        for r in self.rows.iter().filter(|r| r.in_layout()) {
            let _ = writeln!(s, "{}", r.layout());
        }
        s
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The tiling check

/// Checks that `schema` describes `snap`; returns at most `limit` problems. The sections must be the file's (names,
/// versions, lengths, order and places). In each section the byte-saving rows must tile the payload in visit order,
/// with no gap or overlap. Each row's length must be `elem` × `count` and its `at` the section's start plus its offset;
/// a naming row must lie inside its section.
#[must_use]
pub fn check(snap: &d4sn::File<'_>, schema: &Schema, limit: usize) -> Vec<String> {
    let mut bad: Vec<String> = Vec::new();
    let mut say = |m: String| {
        if bad.len() < limit {
            bad.push(m);
        }
    };
    let secs: Vec<&Row> = schema.sections().collect();
    let same = secs.len() == snap.sections.len()
        && secs
            .iter()
            .zip(&snap.sections)
            .all(|(r, s)| r.section == s.name && r.version == s.version && r.length == s.length);
    if !same {
        let show_r: Vec<(&str, u64)> = secs.iter().take(6).map(|r| (r.section.as_str(), r.length)).collect();
        let show_s: Vec<(&str, u64)> = snap
            .sections
            .iter()
            .take(6)
            .map(|s| (s.name.as_str(), s.length))
            .collect();
        say(format!(
            "the schema's sections {show_r:?}... are not the file's {show_s:?}..."
        ));
        return bad;
    }
    for (r, s) in secs.iter().zip(&snap.sections) {
        if r.at != s.start || r.offset != 0 {
            say(format!(
                "{}: its payload is at {} in the file, the schema says {}",
                s.name, s.start, r.at
            ));
        }
    }
    // the rows in file order: each section's rows follow its section row
    let mut cur: Option<&Section> = None;
    for r in schema.rows() {
        if r.is_section() {
            cur = snap.section(&r.section);
            continue;
        }
        let Some(c) = cur.filter(|c| c.name == r.section) else {
            say(format!(
                "line {}: a row of {} outside its section's rows",
                r.line, r.section
            ));
            continue;
        };
        if r.at != c.start + r.offset {
            say(format!("line {}: at {}, not {} + {}", r.line, r.at, c.start, r.offset));
        }
        if r.is_naming() {
            if r.length != 0 || r.elem != 0 || r.count != 0 {
                say(format!("line {}: a {} row saves {} byte(s)", r.line, r.kind, r.length));
            }
            if r.offset > c.length {
                say(format!("line {}: a {} row past its section's end", r.line, r.kind));
            }
        } else if Some(r.length) != r.elem.checked_mul(r.count) {
            say(format!(
                "line {}: length {} is not {} x {}",
                r.line, r.length, r.elem, r.count
            ));
        }
    }
    for s in &snap.sections {
        let mut end = 0u64;
        for r in schema.saved_rows(&s.name) {
            if r.offset != end {
                let what = if r.offset > end { "a gap" } else { "an overlap" };
                say(format!(
                    "{}: {what} at offset {} ({} byte(s)) before line {}: {}",
                    s.name,
                    end.min(r.offset),
                    r.offset.abs_diff(end),
                    r.line,
                    r.describe()
                ));
            }
            end = end.max(r.offset.saturating_add(r.length));
        }
        if end != s.length {
            say(format!(
                "{}: the rows end at {end}, the payload at {}",
                s.name, s.length
            ));
        }
    }
    bad
}

// ---------------------------------------------------------------------------------------------------------------
// Values and differences

/// The value of the element of a row that holds a byte.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Value {
    /// One element of an integer row, little-endian at `width` bytes, sign-extended where the kind is signed.
    Int {
        /// Its index when the row has more than one.
        index: Option<u64>,
        /// The value.
        value: i128,
        /// The element's width in bytes (1, 2, 4 or 8).
        width: u8,
    },
    /// Up to 8 bytes from the byte on: a `bytes` row, a section's row, or an element width not 1, 2, 4 or 8.
    Bytes {
        /// Its index in a `bytes` row.
        index: Option<u64>,
        /// The bytes.
        bytes: Vec<u8>,
    },
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int { index, value, width } => {
                if let Some(k) = index {
                    write!(f, "[{k}] ")?;
                }
                let mask = if *width >= 16 {
                    u128::MAX
                } else {
                    (1u128 << (8 * u32::from(*width))) - 1
                };
                write!(f, "{value} (0x{:X})", (*value as u128) & mask)
            }
            Value::Bytes { index, bytes } => {
                if let Some(k) = index {
                    write!(f, "[{k}] ")?;
                }
                write!(f, "{}", ngfxe_bytes::hex::HexSpaced(bytes))
            }
        }
    }
}

/// The value of the element of `row` that holds `offset`, read from `payload` (its section's).
#[must_use]
pub fn value(payload: &[u8], row: &Row, offset: u64) -> Value {
    let at = |o: u64| usize::try_from(o).unwrap_or(usize::MAX).min(payload.len());
    if row.kind == "bytes" || row.is_section() || !matches!(row.elem, 1 | 2 | 4 | 8) {
        let o = at(offset);
        let index = (row.kind == "bytes" && row.count > 1).then(|| row.element(offset));
        return Value::Bytes {
            index,
            bytes: payload[o..at(offset.saturating_add(8))].to_vec(),
        };
    }
    let k = row.element(offset);
    let o = at(row.offset + k * row.elem);
    let e = at(row.offset + k * row.elem + row.elem);
    let raw = &payload[o..e];
    let mut v: u64 = 0;
    for (i, b) in raw.iter().enumerate() {
        v |= u64::from(*b) << (8 * i);
    }
    let width = row.elem as u8;
    let value = if row.is_signed() && raw.len() == usize::from(width) {
        let shift = 64 - 8 * u32::from(width);
        i128::from(((v << shift) as i64) >> shift)
    } else {
        i128::from(v)
    };
    Value::Int {
        index: (row.count > 1).then_some(k),
        value,
        width,
    }
}

/// Test fixtures, shared with the diff's tests.
#[cfg(test)]
pub(crate) mod tests {
    use alloc::string::ToString;

    use super::*;
    use crate::d4sn::{SnapId, SnapInfo, write};

    /// A registry buffer of `(name, version, payload)` sections.
    fn registry(secs: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&(secs.len() as u32).to_le_bytes());
        for (name, ver, payload) in secs {
            b.extend_from_slice(&(name.len() as u16).to_le_bytes());
            b.extend_from_slice(name.as_bytes());
            b.extend_from_slice(&ver.to_le_bytes());
            b.extend_from_slice(&(payload.len() as u64).to_le_bytes());
            b.extend_from_slice(payload);
        }
        b
    }

    pub(crate) fn file(steps: u64, secs: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let info = SnapInfo {
            id: SnapId {
                machine_config: 1,
                firmware: 2,
                options: 3,
                die: 4,
            },
            tick: steps + 16,
            steps,
            payload_len: 0,
        };
        write(&info, &registry(secs))
    }

    /// A schema for two sections, with call sites: `dev` (a u32 counter, a naming row, three i16s, eight bytes) and
    /// `cpu` (a u64).
    pub(crate) fn schema_text(at_dev: u64, at_cpu: u64) -> String {
        let mut s = COLUMNS.join("\t");
        s.push('\n');
        let rows = [
            format!("dev\t1\t0\t18\t{at_dev}\tsection\t1\t18\t0\tdev\t\t\t0\t"),
            format!("dev\t1\t0\t4\t{at_dev}\tu32\t4\t1\t4\td->count\tsrc/dev.c:10\tdev_state\t0\t"),
            format!(
                "dev\t1\t4\t0\t{}\tskip\t0\t0\t8\td->cb\tsrc/dev.c:11\tdev_state\t0\tWIRING",
                at_dev + 4
            ),
            format!(
                "dev\t1\t4\t6\t{}\ti16s\t2\t3\t6\td->level\tsrc/dev.c:12\tdev_state\t0\t",
                at_dev + 4
            ),
            format!(
                "dev\t1\t10\t8\t{}\tbytes\t1\t8\t8\td->fifo\tsrc/dev.c:13\tdev_state\t0\t",
                at_dev + 10
            ),
            format!("cpu\t4\t0\t8\t{at_cpu}\tsection\t1\t8\t0\tcpu\t\t\t0\t"),
            format!("cpu\t4\t0\t8\t{at_cpu}\tu64\t8\t1\t8\tc->cycles\tsrc/cpu.c:5\tcpu_state\t0\t"),
        ];
        for r in rows {
            s.push_str(&r);
            s.push('\n');
        }
        s
    }

    pub(crate) fn dev(count: u32, level: [i16; 3], fifo: [u8; 8]) -> Vec<u8> {
        let mut p = count.to_le_bytes().to_vec();
        for l in level {
            p.extend_from_slice(&l.to_le_bytes());
        }
        p.extend_from_slice(&fifo);
        p
    }

    /// Where the two sections' payloads land in the file: the header, the count, then each frame's name, version
    /// and length.
    pub(crate) fn ats() -> (u64, u64) {
        let dev_at = 64 + 4 + 2 + 3 + 4 + 8;
        let cpu_at = dev_at + 18 + 2 + 3 + 4 + 8;
        (dev_at, cpu_at)
    }

    #[test]
    fn parses_tiles_and_names() {
        let (da, ca) = ats();
        let sch = Schema::parse(&schema_text(da, ca)).unwrap();
        assert_eq!(sch.rows().len(), 7);
        assert_eq!(sch.sections().count(), 2);
        let d = dev(7, [-1, 2, 3], *b"abcdefgh");
        let c = 99u64.to_le_bytes();
        let f = file(10, &[("dev", 1, &d), ("cpu", 4, &c)]);
        let snap = d4sn::File::parse(&f, "t.snap").unwrap();
        assert_eq!(check(&snap, &sch, 20), Vec::<String>::new());
        assert_eq!(sch.field("dev", 0).unwrap().name, "d->count");
        assert_eq!(sch.field("dev", 5).unwrap().name, "d->level");
        assert_eq!(sch.field("dev", 17).unwrap().name, "d->fifo");
        assert!(sch.field("dev", 18).is_none(), "past the end");
        assert!(sch.field("nope", 0).is_none());
        // the section's wire shape, row by row, and a field found by its name
        let shape: Vec<(&str, u64, u64)> = sch
            .saved_rows("dev")
            .map(|r| (r.kind.as_str(), r.elem, r.count))
            .collect();
        assert_eq!(shape, [("u32", 4, 1), ("i16s", 2, 3), ("bytes", 1, 8)]);
        let fifo = sch.saved_rows("dev").find(|r| r.name == "d->fifo" && r.nth == 0);
        assert_eq!(fifo.unwrap().line, 6);
        let p = snap.payload(snap.section("dev").unwrap());
        assert_eq!(value(p, sch.field("dev", 4).unwrap(), 4).to_string(), "[0] -1 (0xFFFF)");
        assert_eq!(value(p, sch.field("dev", 1).unwrap(), 1).to_string(), "7 (0x7)");
        assert_eq!(
            value(p, sch.field("dev", 12).unwrap(), 12).to_string(),
            "[2] 63 64 65 66 67 68"
        );
    }

    #[test]
    fn the_tiling_check_finds_each_fault() {
        let (da, ca) = ats();
        let d = dev(7, [1, 2, 3], [0; 8]);
        let c = 5u64.to_le_bytes();
        let f = file(10, &[("dev", 1, &d), ("cpu", 4, &c)]);
        let snap = d4sn::File::parse(&f, "t").unwrap();
        let good = schema_text(da, ca);
        // a gap: the i16s row starts two bytes late
        let gap = good.replacen(
            &format!("dev\t1\t4\t6\t{}\ti16s", da + 4),
            &format!("dev\t1\t6\t6\t{}\ti16s", da + 6),
            1,
        );
        let got = check(&snap, &Schema::parse(&gap).unwrap(), 20);
        assert!(
            got.iter().any(|m| m.contains("dev: a gap at offset 4 (2 byte(s))")),
            "{got:?}"
        );
        // an overlap: the fifo row starts two bytes early
        let overlap = good.replacen(
            &format!("dev\t1\t10\t8\t{}\tbytes", da + 10),
            &format!("dev\t1\t8\t8\t{}\tbytes", da + 8),
            1,
        );
        let got = check(&snap, &Schema::parse(&overlap).unwrap(), 20);
        assert!(got.iter().any(|m| m.contains("dev: an overlap at offset 8")), "{got:?}");
        // length is not elem x count
        let len = good.replacen("\ti16s\t2\t3\t", "\ti16s\t2\t4\t", 1);
        let got = check(&snap, &Schema::parse(&len).unwrap(), 20);
        assert!(got.iter().any(|m| m.contains("length 6 is not 2 x 4")), "{got:?}");
        // a naming row that saves bytes
        let naming = good.replacen("\tskip\t0\t0\t", "\tskip\t1\t0\t", 1);
        let got = check(&snap, &Schema::parse(&naming).unwrap(), 20);
        assert!(got.iter().any(|m| m.contains("a skip row saves 0 byte(s)")), "{got:?}");
        // a wrong `at`
        let at = good.replacen(&format!("\t{ca}\tu64"), &format!("\t{}\tu64", ca + 1), 1);
        let got = check(&snap, &Schema::parse(&at).unwrap(), 20);
        assert!(
            got.iter().any(|m| m.contains(&format!("at {}, not {ca} + 0", ca + 1))),
            "{got:?}"
        );
        // another file's sections
        let other = file(10, &[("dev", 1, &d)]);
        let got = check(
            &d4sn::File::parse(&other, "o").unwrap(),
            &Schema::parse(&good).unwrap(),
            20,
        );
        assert!(got[0].starts_with("the schema's sections"), "{got:?}");
        // the limit
        assert_eq!(check(&snap, &Schema::parse(&gap).unwrap(), 1).len(), 1);
    }

    #[test]
    fn refuses_what_is_not_a_schema() {
        assert_eq!(Schema::parse("a\tb\n").unwrap_err().line, 1);
        let mut s = COLUMNS.join("\t");
        s.push_str("\nx\t1\t2\n");
        assert_eq!(Schema::parse(&s).unwrap_err().line, 2);
        let mut s = COLUMNS.join("\t");
        s.push_str("\nx\tone\t0\t0\t0\tu8\t1\t0\t0\tn\tw\tf\t0\t\n");
        let e = Schema::parse(&s).unwrap_err();
        assert!(e.why.contains("`version`"), "{e}");
        // CRLF lines read as LF lines; an empty schema is a header alone
        let crlf = schema_text(1, 2).replace('\n', "\r\n");
        assert_eq!(Schema::parse(&crlf).unwrap().rows().len(), 7);
        assert_eq!(Schema::parse(&COLUMNS.join("\t")).unwrap().rows().len(), 0);
    }
}
