// SPDX-License-Identifier: MPL-2.0

//! The Rust schema writer: a save that also keeps a row per state primitive, in the schema file's format
//! ([`super::COLUMNS`]).
//!
//! [`Recorder`] is a [`Visitor`] that saves exactly as [`crate::Saver`] does and keeps a row per call, with the name
//! the visit gave ([`Visitor::name_field`], through `dyn Visitor`'s `field`). A name is **sticky**: it names every call
//! after it until the next name (a loop's elements, a derived struct's nested fields). A row that saves no bytes (a
//! `skip`) takes a name only when one was given right before it. A `mark` is named by its tag as a literal
//! (`0x43540001u`). [`record`] runs a registry's save with it.
//!
//! **How the rows differ from a reference schema.** `where` and `func` are empty: a Rust visit has no call site to
//! report without taxing every save. `cbytes` is what the Rust call knows: element width times count, an enum's width,
//! a fact table's length, 0 for a value (`same_*`, `mark`), and 8 for a fact (the width it is carried at). `nth`
//! counts earlier rows of the same name and kind in the section, not passes of a call site. A `skip` row's note is its
//! reason; [`Skip::Unused`] is the `unused` kind without `live=L cap=C`. The reference's `skip`, `unused` and `cover`
//! rows name struct members (pointers, callbacks) a Rust model need not have; they save nothing, and
//! [`super::Schema::layout`] leaves them out.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::visit::FIELD_NAMES;
use ngfxe_emu_core::{ResultCode, Skip, VisitError, Visitor};

use super::{Row, Schema};
use crate::registry::{Registry, SectionSource};

/// A saver that keeps a schema row per primitive call.
#[derive(Clone, Debug, Default)]
pub struct Recorder {
    buf: Vec<u8>,
    err: Option<VisitError>,
    section: String,
    version: u32,
    /// The current section's payload's first byte in `buf`.
    start: usize,
    /// Where `buf` sits in the file: the snapshot header's length.
    base: u64,
    label: &'static str,
    /// The label was given since the last row.
    fresh: bool,
    rows: Vec<Row>,
}

impl Recorder {
    /// A recorder appending to `buf`, whose first byte is at `base` in the file.
    #[must_use]
    pub fn new(buf: Vec<u8>, base: u64) -> Recorder {
        Recorder {
            buf,
            base,
            ..Recorder::default()
        }
    }

    /// Starts section `name` at version `version`: its payload begins at the buffer's end; its row comes first.
    pub fn begin(&mut self, name: &str, version: u32) {
        self.section = String::from(name);
        self.version = version;
        self.start = self.buf.len();
        self.label = "";
        self.fresh = false;
        let at = self.base + self.start as u64;
        self.rows.push(Row {
            section: self.section.clone(),
            version,
            offset: 0,
            length: 0,
            at,
            kind: String::from("section"),
            elem: 1,
            count: 0,
            cbytes: 0,
            name: self.section.clone(),
            site: String::new(),
            func: String::new(),
            nth: 0,
            note: String::new(),
            line: 0,
        });
    }

    /// Ends the current section: its row gets the payload's length.
    pub fn end(&mut self) {
        let len = (self.buf.len() - self.start) as u64;
        if let Some(r) = self
            .rows
            .iter_mut()
            .rev()
            .find(|r| r.is_section() && r.section == self.section)
        {
            r.length = len;
            r.count = len;
        }
    }

    /// The bytes saved so far.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.buf
    }

    /// The buffer, the rows and the first failure.
    #[must_use]
    pub fn into_parts(self) -> (Vec<u8>, Vec<Row>, Option<VisitError>) {
        (self.buf, self.rows, self.err)
    }

    /// Appends `bytes` and keeps their row, named by the current name (a no-op once failed).
    fn put(&mut self, kind: &str, elem: u64, count: u64, cbytes: u64, bytes: &[u8], note: String) {
        if self.err.is_some() {
            return;
        }
        let offset = (self.buf.len() - self.start) as u64;
        self.buf.extend_from_slice(bytes);
        let name = String::from(self.label);
        self.fresh = false;
        self.row(kind, offset, bytes.len() as u64, (elem, count, cbytes), name, note);
    }

    fn row(&mut self, kind: &str, offset: u64, length: u64, ecc: (u64, u64, u64), name: String, note: String) {
        self.rows.push(Row {
            section: self.section.clone(),
            version: self.version,
            offset,
            length,
            at: self.base + self.start as u64 + offset,
            kind: String::from(kind),
            elem: ecc.0,
            count: ecc.1,
            cbytes: ecc.2,
            name,
            site: String::new(),
            func: String::new(),
            nth: 0,
            note,
            line: 0,
        });
    }
}

/// A skip reason's note.
const fn skip_word(why: Skip) -> &'static str {
    match why {
        Skip::Wiring => "WIRING",
        Skip::Derived => "DERIVED",
        Skip::Transient => "TRANSIENT",
        Skip::Input => "INPUT",
        Skip::Unused => "UNUSED",
    }
}

macro_rules! scalar {
    ($($f:ident: $t:ty = $kind:literal),*) => {$(
        fn $f(&mut self, v: &mut $t) {
            let w = core::mem::size_of::<$t>() as u64;
            self.put($kind, w, 1, w, &v.to_le_bytes(), String::new());
        }
    )*};
}

macro_rules! array {
    ($($f:ident: $t:ty = $kind:literal),*) => {$(
        fn $f(&mut self, v: &mut [$t]) {
            let w = core::mem::size_of::<$t>() as u64;
            let mut b = Vec::with_capacity(v.len() * w as usize);
            for x in v.iter() {
                b.extend_from_slice(&x.to_le_bytes());
            }
            let n = v.len() as u64;
            self.put($kind, w, n, n * w, &b, String::new());
        }
    )*};
}

impl Visitor for Recorder {
    fn loading(&self) -> bool {
        false
    }
    fn error(&self) -> Option<&VisitError> {
        self.err.as_ref()
    }
    fn fail(&mut self, code: ResultCode, why: String) {
        if self.err.is_none() {
            self.err = Some(VisitError { code, why });
        }
    }
    fn section(&self) -> &str {
        &self.section
    }
    fn raw(&mut self, buf: &mut [u8]) {
        let n = buf.len() as u64;
        self.put("bytes", 1, n, n, buf, String::new());
    }
    fn rest(&mut self, buf: &mut Vec<u8>) {
        let n = buf.len() as u64;
        self.put("bytes", 1, n, n, buf, String::new());
    }
    fn skip(&mut self, why: Skip) {
        if self.err.is_some() {
            return;
        }
        let name = if self.fresh {
            String::from(self.label)
        } else {
            String::new()
        };
        self.fresh = false;
        let offset = (self.buf.len() - self.start) as u64;
        let (kind, note) = match why {
            Skip::Unused => ("unused", String::new()),
            other => ("skip", String::from(skip_word(other))),
        };
        self.row(kind, offset, 0, (0, 0, 0), name, note);
    }
    fn name_field(&mut self, name: &'static str) {
        self.label = name;
        self.fresh = true;
    }

    scalar!(
        u8: u8 = "u8", u16: u16 = "u16", u32: u32 = "u32", u64: u64 = "u64",
        i8: i8 = "i8", i16: i16 = "i16", i32: i32 = "i32", i64: i64 = "i64", int: i32 = "int",
        size: u64 = "size"
    );

    fn bool(&mut self, v: &mut bool) {
        self.put("bool", 1, 1, 1, &[u8::from(*v)], String::new());
    }

    fn bytes(&mut self, v: &mut [u8]) {
        let n = v.len() as u64;
        self.put("bytes", 1, n, n, v, String::new());
    }

    array!(u16s: u16 = "u16s", u32s: u32 = "u32s", u64s: u64 = "u64s", i16s: i16 = "i16s");

    fn bools(&mut self, v: &mut [bool]) {
        let b: Vec<u8> = v.iter().map(|x| u8::from(*x)).collect();
        let n = v.len() as u64;
        self.put("bools", 1, n, n, &b, String::new());
    }

    fn enum_bits(&mut self, v: &mut u32, width: u8) {
        if !matches!(width, 1 | 2 | 4) {
            let why = format!("section {}: an enum of {} bytes", self.section, width);
            self.fail(ResultCode::ErrUnsupported, why);
            return;
        }
        self.put("enum", 4, 1, u64::from(width), &v.to_le_bytes(), String::new());
    }

    fn same_u64(&mut self, live: u64, what: &str) {
        self.put("same_u64", 8, 1, 0, &live.to_le_bytes(), String::from(what));
    }

    fn same_u32(&mut self, live: u32, what: &str) {
        self.put("same_u32", 4, 1, 0, &live.to_le_bytes(), String::from(what));
    }

    fn fact(&mut self, live: u64, what: &str) {
        self.put("fact", 8, 1, 8, &live.to_le_bytes(), String::from(what));
    }

    fn fact_bytes(&mut self, bytes: &[u8], what: &str) {
        let mut b = (bytes.len() as u64).to_le_bytes().to_vec();
        b.extend_from_slice(&ngfxe_digest::fnv::fnv1a64_of(bytes).to_le_bytes());
        self.put("fact_bytes", 8, 2, bytes.len() as u64, &b, String::from(what));
    }

    fn mark(&mut self, tag: u32) {
        // named by its tag, written as the literal; the current name is left for the fields after it
        if self.err.is_some() {
            return;
        }
        let offset = (self.buf.len() - self.start) as u64;
        self.buf.extend_from_slice(&tag.to_le_bytes());
        let (name, note) = (format!("0x{tag:08X}u"), format!("0x{tag:08X}"));
        self.row("mark", offset, 4, (4, 1, 0), name, note);
    }
}

/// Saves `m` through `reg` and returns [`Registry::save`]'s buffer with its schema: per section a `section` row, then
/// a row per primitive call, each placed for a file header of `base` bytes ([`crate::d4sn::HEADER_BYTES`] for D4SN).
///
/// # Errors
///
/// The first visit's failure, as [`Registry::save`] words it; UNSUPPORTED in a build without field names
/// ([`ngfxe_emu_core::visit::FIELD_NAMES`], the web module).
pub fn record<S: SectionSource + ?Sized>(
    reg: &Registry,
    m: &mut S,
    base: u64,
) -> Result<(Vec<u8>, Schema), VisitError> {
    if !FIELD_NAMES {
        return Err(VisitError {
            code: ResultCode::ErrUnsupported,
            why: String::from(
                "a schema names every field, and this build keeps no field names (ngfxe-emu-core's schema-names)",
            ),
        });
    }
    let mut rec = Recorder::new(Vec::new(), base);
    let mut rows = Vec::new();
    // the registry's framing around each section
    let buf = reg.framed(Vec::new(), |i, e, buf| {
        rec.buf = buf;
        rec.begin(&e.name, e.version);
        m.visit_section(i, &mut rec);
        rec.end();
        rows.append(&mut rec.rows);
        (core::mem::take(&mut rec.buf), rec.err.take())
    })?;
    number(&mut rows);
    Ok((buf, Schema::from_rows(rows)))
}

/// Each row's `nth` (the rows of its name and kind before it in its section) and its line in the file (the header is
/// line 1).
fn number(rows: &mut [Row]) {
    let mut seen: BTreeMap<(String, String, String), u64> = BTreeMap::new();
    for (i, r) in rows.iter_mut().enumerate() {
        r.line = i + 2;
        if r.is_section() {
            continue;
        }
        let n = seen
            .entry((r.section.clone(), r.name.clone(), r.kind.clone()))
            .or_insert(0);
        r.nth = *n;
        *n += 1;
    }
}
