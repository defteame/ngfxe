// SPDX-License-Identifier: MPL-2.0

//! The Internet Archive's item metadata (`archive.ia-meta`): the `_meta.sqlite` an S3 upload leaves beside an item, and
//! the `_meta.xml` item file.
//!
//! The SQLite database is read by an in-house leaf-page record carver (the file format is public, sqlite.org
//! `fileformat2.html`; no SQLite library, no licence to track): every page whose type byte is `0x0D` (a table b-tree
//! leaf) has its cells parsed (payload length and rowid varints, the local payload, the overflow chain) and each
//! record decoded (header varints, serial types). Walking leaves rather than the tree is what survives a truncated
//! database (the DCT-4 archive's is cut at 239 of 258 pages and fails `integrity_check`); on an intact one it yields
//! every row. The upload database's `s3api_per_key_metadata(s3key, headers, live_date, old_version_of)` rows carry each
//! uploaded file's request headers, from which [`IaFile`] keeps only what identifies and checks the file: `x-file-name`
//! (URI-decoded), `x-file-size`, the `ETag` (the MD5 of the object, measured: 314/314 files of the DCT-3 collection
//! equal theirs) and the upload date. The `authorization` header is a credential (secret): it is never kept, and
//! neither is any header this module does not name.
//!
//! The item XML (`<metadata>` with `identifier`, `title`, `mediatype`, `collection`, `subject`, …) carries no
//! per-file checksums; [`item`] reads its simple fields for the collection's identity (it is a non-registry input). The
//! uploader's address is personal data and is not read.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{be_u16, be_u32, be_u64};
use ngfxe_bytes::percent;
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::Entry;
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_all};
use ngfxe_fw_core::{Diagnostic, EntryOrigin, EntrySource, Error, FormatId, Gap, OpCtx, Outcome, Source};

/// `archive.ia-meta`.
pub const IA_META: FormatId = FormatId::new("archive.ia-meta");

/// The SQLite header string.
pub const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";
/// The upload database's per-key table.
pub const PER_KEY_TABLE: &str = "s3api_per_key_metadata";
/// The largest database read (681,984 bytes measured; generous).
const DB_MAX: u64 = 256 << 20;
/// The most overflow pages followed for one payload.
const OVERFLOW_MAX: usize = 4096;
/// The most columns decoded per record.
const COLUMNS_MAX: usize = 256;

/// A SQLite varint (1–9 bytes, big-endian 7-bit groups, the ninth byte whole): `(value, length)`.
#[must_use]
pub fn varint(b: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for i in 0..9 {
        let c = *b.get(i)?;
        if i == 8 {
            return Some(((v << 8) | u64::from(c), 9));
        }
        v = (v << 7) | u64::from(c & 0x7F);
        if c & 0x80 == 0 {
            return Some((v, i.saturating_add(1)));
        }
    }
    None
}

/// The database header's fields a carver needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DbHeader {
    /// The page size (512 … 65,536).
    pub page_size: u32,
    /// Reserved bytes at the end of each page.
    pub reserved: u8,
    /// The page count the header declares (0 in very old files).
    pub pages: u32,
}

/// Parses the 100-byte database header.
///
/// # Errors
/// `Error::Format` for a missing magic or an invalid page size.
pub fn db_header(b: &[u8]) -> Result<DbHeader, Error> {
    if b.get(..16) != Some(&SQLITE_MAGIC[..]) {
        return Err(bad(IA_META, 0, "SQLite magic"));
    }
    let raw = u16::from_be_bytes([*b.get(16).unwrap_or(&0), *b.get(17).unwrap_or(&0)]);
    let page_size = if raw == 1 { 65_536 } else { u32::from(raw) };
    if !(512..=65_536).contains(&page_size) || !page_size.is_power_of_two() {
        return Err(bad(IA_META, 16, "page size"));
    }
    let reserved = *b.get(20).unwrap_or(&0);
    if u32::from(reserved) >= page_size.saturating_sub(480) {
        return Err(bad(IA_META, 20, "reserved bytes per page"));
    }
    let pages = be_u32(b, 28).unwrap_or(0);
    Ok(DbHeader {
        page_size,
        reserved,
        pages,
    })
}

/// One decoded value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `NULL`.
    Null,
    /// An integer.
    Int(i64),
    /// A real, as its IEEE-754 bits (kept as bits: no float formatting in `no_std`).
    Real(u64),
    /// Text.
    Text(Vec<u8>),
    /// A blob.
    Blob(Vec<u8>),
}

impl Value {
    /// Text or blob bytes.
    #[must_use]
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Text(b) | Value::Blob(b) => Some(b),
            _ => None,
        }
    }
}

/// One carved record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The page it was found on (1-based).
    pub page: u32,
    /// The rowid.
    pub rowid: u64,
    /// The columns.
    pub values: Vec<Value>,
}

/// What the carver found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carve {
    /// The records, in page and cell order.
    pub records: Vec<Record>,
    /// Table-leaf pages walked.
    pub leaf_pages: u32,
    /// Pages the file holds.
    pub pages: u32,
    /// Cells that did not decode (a payload past the file, a broken overflow chain, a bad record header).
    pub bad_cells: u32,
}

/// Decodes a record payload into its values.
fn record(payload: &[u8]) -> Option<Vec<Value>> {
    let (hlen, n) = varint(payload)?;
    let hlen = usize::try_from(hlen).ok()?;
    if hlen < n || hlen > payload.len() {
        return None;
    }
    let mut types = Vec::new();
    let mut p = n;
    while p < hlen {
        let (t, k) = varint(payload.get(p..hlen)?)?;
        types.push(t);
        p = p.saturating_add(k);
        if types.len() > COLUMNS_MAX {
            return None;
        }
    }
    let mut at = hlen;
    let mut values = Vec::with_capacity(types.len());
    for t in types {
        let int = |len: usize, at: usize| -> Option<i64> {
            let s = payload.get(at..at.checked_add(len)?)?;
            let mut v: i64 = if s.first().is_some_and(|&c| c & 0x80 != 0) {
                -1
            } else {
                0
            };
            for &c in s {
                v = (v << 8) | i64::from(c);
            }
            Some(v)
        };
        let (value, len) = match t {
            0 => (Value::Null, 0),
            1..=4 => {
                let len = usize::try_from(t).ok()?;
                (Value::Int(int(len, at)?), len)
            }
            5 => (Value::Int(int(6, at)?), 6),
            6 => (Value::Int(int(8, at)?), 8),
            7 => (Value::Real(be_u64(payload, at)?), 8),
            8 => (Value::Int(0), 0),
            9 => (Value::Int(1), 0),
            10 | 11 => return None,
            t => {
                let len = usize::try_from(t.saturating_sub(12) / 2).ok()?;
                let s = payload.get(at..at.checked_add(len)?)?.to_vec();
                (if t % 2 == 0 { Value::Blob(s) } else { Value::Text(s) }, len)
            }
        };
        values.push(value);
        at = at.checked_add(len)?;
    }
    Some(values)
}

/// Carves every table-leaf page of the database in `db`.
///
/// # Errors
/// As [`db_header`].
pub fn carve(db: &[u8]) -> Result<Carve, Error> {
    let h = db_header(db)?;
    let ps = h.page_size as usize;
    let usable = ps.saturating_sub(usize::from(h.reserved));
    let pages = u32::try_from(db.len().checked_div(ps).unwrap_or(0)).unwrap_or(u32::MAX);
    let mut out = Carve {
        pages,
        ..Carve::default()
    };
    // the payload rule for table b-tree leaf cells (fileformat2 §1.6)
    let max_local = usable.saturating_sub(35);
    let min_local = (usable.saturating_sub(12).saturating_mul(32) / 255).saturating_sub(23);
    for page in 1..=pages {
        let base = (page as usize).saturating_sub(1).saturating_mul(ps);
        let hdr = if page == 1 { base.saturating_add(100) } else { base };
        if db.get(hdr) != Some(&0x0D) {
            continue;
        }
        out.leaf_pages = out.leaf_pages.saturating_add(1);
        let cells = usize::from(u16::from_be_bytes([
            *db.get(hdr.saturating_add(3)).unwrap_or(&0),
            *db.get(hdr.saturating_add(4)).unwrap_or(&0),
        ]));
        for c in 0..cells {
            let ptr_at = hdr.saturating_add(8).saturating_add(c.saturating_mul(2));
            let Some(ptr) = be_u16(db, ptr_at).map(usize::from) else {
                out.bad_cells = out.bad_cells.saturating_add(1);
                continue;
            };
            match cell(
                db,
                base.saturating_add(ptr),
                base.saturating_add(usable),
                ps,
                usable,
                max_local,
                min_local,
                pages,
            ) {
                Some((rowid, payload)) => match record(&payload) {
                    Some(values) => out.records.push(Record { page, rowid, values }),
                    None => out.bad_cells = out.bad_cells.saturating_add(1),
                },
                None => out.bad_cells = out.bad_cells.saturating_add(1),
            }
        }
    }
    Ok(out)
}

/// One table-leaf cell at `at` (bounded by the page's usable end): the rowid and the whole payload, following the
/// overflow chain.
#[allow(clippy::too_many_arguments)]
fn cell(
    db: &[u8],
    at: usize,
    page_end: usize,
    ps: usize,
    usable: usize,
    max_local: usize,
    min_local: usize,
    pages: u32,
) -> Option<(u64, Vec<u8>)> {
    let (plen, a) = varint(db.get(at..page_end)?)?;
    let (rowid, b) = varint(db.get(at.saturating_add(a)..page_end)?)?;
    let plen = usize::try_from(plen).ok()?;
    // a payload cannot be longer than the file that holds it: refused before anything is reserved (a declared length
    // near 2^62 made AddressSanitizer abort in the fuzz leg)
    if plen > db.len() {
        return None;
    }
    let start = at.saturating_add(a).saturating_add(b);
    let local = if plen <= max_local {
        plen
    } else {
        let k = min_local.saturating_add(
            plen.saturating_sub(min_local)
                .checked_rem(usable.saturating_sub(4))
                .unwrap_or(0),
        );
        if k <= max_local { k } else { min_local }
    };
    let mut payload = Vec::new();
    payload.try_reserve_exact(plen).ok()?;
    payload.extend_from_slice(db.get(start..start.checked_add(local)?.min(page_end))?);
    if payload.len() != local {
        return None;
    }
    if local < plen {
        let mut next = be_u32(db, start.saturating_add(local))?;
        let mut hops = 0usize;
        while payload.len() < plen {
            if next == 0 || next > pages || hops > OVERFLOW_MAX {
                return None;
            }
            let base = (next as usize).saturating_sub(1).saturating_mul(ps);
            next = be_u32(db, base)?;
            let take = plen.saturating_sub(payload.len()).min(usable.saturating_sub(4));
            payload.extend_from_slice(db.get(base.saturating_add(4)..base.saturating_add(4).saturating_add(take))?);
            hops = hops.saturating_add(1);
        }
    }
    Some((rowid, payload))
}

/// One uploaded file as its upload record describes it (public: names, sizes, digests, dates).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IaFile {
    /// The S3 key (the file's name in the item).
    pub key: String,
    /// `x-file-name`, URI-decoded.
    pub name: Option<String>,
    /// `x-file-size`.
    pub size: Option<u64>,
    /// The `ETag`: the object's MD5.
    pub md5: Option<[u8; 16]>,
    /// `x-upload-date`.
    pub upload_date: Option<String>,
}

/// Decodes `%XX` escapes, a bad one kept as it is (bytes kept as Latin-1 when they are not UTF-8).
fn uri_decode(s: &str) -> String {
    match String::from_utf8(percent::decode_lenient(s)) {
        Ok(s) => s,
        Err(e) => e.into_bytes().iter().map(|&c| char::from(c)).collect(),
    }
}

/// `uri(…)` around a header value, as the uploader wrote it.
fn unwrap_uri(v: &str) -> &str {
    v.strip_prefix("uri(").and_then(|x| x.strip_suffix(')')).unwrap_or(v)
}

/// The per-file facts of one `s3api_per_key_metadata` record: `(s3key, headers, …)`. Only the named headers are
/// read; `authorization` and every other header are dropped where they are read.
#[must_use]
pub fn per_key_file(r: &Record) -> Option<IaFile> {
    let key = r.values.first()?.bytes()?;
    let headers = r.values.get(1)?.bytes()?;
    let text = core::str::from_utf8(headers).ok()?;
    if !text.contains("x-file-name:") && !text.contains("ETag:") {
        return None;
    }
    let mut f = IaFile {
        key: uri_decode(core::str::from_utf8(key).ok()?),
        name: None,
        size: None,
        md5: None,
        upload_date: None,
    };
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "x-file-name" => f.name = Some(uri_decode(unwrap_uri(v))),
            "x-file-size" => f.size = v.parse().ok(),
            "etag" => f.md5 = ngfxe_digest::unhex::<16>(v.trim_matches('"')),
            "x-upload-date" => f.upload_date = Some(String::from(v)),
            _ => {} // authorization (secret) and every other header: never kept
        }
    }
    Some(f)
}

/// The collection's upload database, carved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IaMeta {
    /// The carve.
    pub carve: Carve,
    /// The uploaded files, in record order.
    pub files: Vec<IaFile>,
}

impl IaMeta {
    /// Carves `db` and reads the per-key records.
    ///
    /// # Errors
    /// As [`carve`].
    pub fn parse(db: &[u8]) -> Result<IaMeta, Error> {
        let carve = carve(db)?;
        let files = carve.records.iter().filter_map(per_key_file).collect();
        Ok(IaMeta { carve, files })
    }

    /// The upload record of the file named `name` (its S3 key).
    #[must_use]
    pub fn file(&self, name: &str) -> Option<&IaFile> {
        self.files.iter().find(|f| f.key == name)
    }
}

// ---- the item XML -------------------------------------------------------------------------------------------------

/// The `_meta.xml` item fields (all public).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IaItem {
    /// `identifier`.
    pub identifier: Option<String>,
    /// `title`.
    pub title: Option<String>,
    /// `mediatype`.
    pub mediatype: Option<String>,
    /// Every `collection`.
    pub collections: Vec<String>,
    /// Every `subject`.
    pub subjects: Vec<String>,
    /// `publicdate`.
    pub publicdate: Option<String>,
}

/// Replaces the five predefined XML entities.
fn xml_text(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Reads the item file's simple fields: each `<tag>text</tag>` directly under `<metadata>`.
///
/// # Errors
/// `Error::Format` when there is no `<metadata>` element.
pub fn item(xml: &[u8]) -> Result<IaItem, Error> {
    let text = core::str::from_utf8(xml).map_err(|_| bad(IA_META, 0, "item XML (not UTF-8)"))?;
    let start = text.find("<metadata>").ok_or_else(|| bad(IA_META, 0, "<metadata>"))?;
    let body = text.get(start.saturating_add("<metadata>".len())..).unwrap_or_default();
    let body = body.split("</metadata>").next().unwrap_or(body);
    let mut out = IaItem::default();
    let mut rest = body;
    while let Some(open) = rest.find('<') {
        let after = rest.get(open.saturating_add(1)..).unwrap_or_default();
        let Some(close) = after.find('>') else {
            break;
        };
        let tag = after.get(..close).unwrap_or_default();
        let content_start = after.get(close.saturating_add(1)..).unwrap_or_default();
        let end_tag = alloc::format!("</{tag}>");
        let Some(end) = content_start.find(end_tag.as_str()) else {
            rest = content_start;
            continue;
        };
        let value = xml_text(content_start.get(..end).unwrap_or_default().trim());
        match tag {
            "identifier" => out.identifier = Some(value),
            "title" => out.title = Some(value),
            "mediatype" => out.mediatype = Some(value),
            "collection" => out.collections.push(value),
            "subject" => out.subjects.push(value),
            "publicdate" => out.publicdate = Some(value),
            _ => {} // the uploader's address (personal data) and the free text are not read
        }
        rest = content_start
            .get(end.saturating_add(end_tag.len())..)
            .unwrap_or_default();
    }
    Ok(out)
}

// ---- the container and the format ---------------------------------------------------------------------------------

/// An opened upload database: no entries, the carve's state only ([`IaMeta::parse`] reads its files).
struct IaMetaContainer {
    meta: IaMeta,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for IaMetaContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("IaMetaContainer")
            .field("files", &self.meta.files.len())
            .field("bad_cells", &self.meta.carve.bad_cells)
            .finish_non_exhaustive()
    }
}

impl IaMetaContainer {
    /// Opens the database in `src`.
    ///
    /// # Errors
    /// `Error::Limit` for a database above 256 MiB; as [`IaMeta::parse`].
    fn open(src: &Source) -> Result<IaMetaContainer, Error> {
        let db = read_all(src, DB_MAX, "IA metadata database")?;
        let meta = IaMeta::parse(&db)?;
        let mut diags = Vec::new();
        if meta.carve.bad_cells > 0 {
            diags.push(codes::IO0001.diag(alloc::format!(
                "{} cells did not decode (a truncated database)",
                meta.carve.bad_cells
            )));
        }
        Ok(IaMetaContainer { meta, diags })
    }
}

impl Container for IaMetaContainer {
    fn entries(&self) -> &[Entry] {
        &[]
    }

    fn open_entry(&self, _i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        Err(Error::NotFound)
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    fn outcome(&self) -> Outcome {
        if self.meta.carve.bad_cells > 0 {
            Outcome::Partial {
                missing: alloc::vec![Gap {
                    what: "carved records".into(),
                }],
            }
        } else {
            Outcome::Supported
        }
    }
}

/// The `archive.ia-meta` format: a SQLite database whose schema names the upload table within the probe's head (the
/// collection's schema spans several pages: page 1 is the schema's interior page and the table's `CREATE` statement
/// sits on page 9 of the measured database, 1 KiB pages).
#[derive(Clone, Copy, Debug, Default)]
pub struct IaMetaFormat;

impl Format for IaMetaFormat {
    fn id(&self) -> FormatId {
        IA_META
    }

    /// Transport, as the rest of the family: it describes an item's uploaded files (their names, sizes and MD5s)
    /// rather than being one of them, and it opens with no entries, so a walk that descends it finds nothing.
    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if db_header(p.head).is_err() {
            return;
        }
        let names_table = p
            .head
            .windows(PER_KEY_TABLE.len())
            .any(|w| w == PER_KEY_TABLE.as_bytes());
        if names_table {
            out.push(
                Candidate::new(IA_META, 90, ProbeFit::Exact)
                    .because("SQLite header", Some(0..16))
                    .because("a schema naming s3api_per_key_metadata", None),
            );
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Ok(Box::new(IaMetaContainer::open(src)?))
    }
}

#[cfg(test)]
mod tests {
    use super::{Value, item, record, uri_decode, varint};

    #[test]
    fn varints() {
        assert_eq!(varint(&[0x7F]), Some((0x7F, 1)));
        assert_eq!(varint(&[0x81, 0x00]), Some((0x80, 2)));
        assert_eq!(varint(&[0xFF; 9]), Some((u64::MAX, 9)));
        assert_eq!(varint(&[0x80]), None);
    }

    #[test]
    fn records_decode_every_serial_type() {
        // header: len 6, types NULL, int8, text "ab", blob [1,2], one (9)
        let payload = [6u8, 0, 1, 17, 16, 9, 0xFE, b'a', b'b', 1, 2];
        let v = record(&payload).unwrap();
        assert_eq!(
            v,
            [
                Value::Null,
                Value::Int(-2),
                Value::Text(b"ab".to_vec()),
                Value::Blob(alloc::vec![1, 2]),
                Value::Int(1)
            ]
        );
        assert_eq!(record(&[6, 0, 1, 17, 16, 9, 0xFE, b'a']), None);
    }

    #[test]
    fn uris_and_items() {
        assert_eq!(uri_decode("a%20b%5B1%5D.exe"), "a b[1].exe");
        assert_eq!(uri_decode("100%"), "100%");
        assert_eq!(uri_decode("%C3%A9t%C3%A9 %zz"), "été %zz");
        assert_eq!(uri_decode("%E9t%E9"), "été", "not UTF-8: each byte a Latin-1 letter");
        assert_eq!(
            uri_decode("a%+5b"),
            "a%+5b",
            "an escape's digits take no sign: kept as it is"
        );
        let x = b"<?xml version=\"1.0\"?>\n<metadata>\n  <identifier>x_y</identifier>\n  <subject>a</subject>\n  <subject>b &amp; c</subject>\n  <uploader>someone@example.org</uploader>\n</metadata>\n";
        let it = item(x).unwrap();
        assert_eq!(it.identifier.as_deref(), Some("x_y"));
        assert_eq!(it.subjects, ["a", "b & c"]);
        assert!(item(b"<x/>").is_err());
    }
}
