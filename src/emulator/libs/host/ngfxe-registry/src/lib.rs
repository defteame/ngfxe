// SPDX-License-Identifier: MPL-2.0

//! A registry's index (ngfxe.registry/1): entries read strictly, parts checked by SHA-256, deterministic writes,
//! signatures.
//!
//! A registry is a place the apps download content from: one JSON index at a URL (`registry.json` by convention)
//! listing entries, each with its files and their sizes and SHA-256 (`docs/architecture/registry.md`; the schema
//! `schemas/ngfxe.registry-1.schema.json`). Every entry has one core (an id, a kind such as `flash-image/1`, a title,
//! its files, its licence, when it was added) and a `data` block its kind defines. This crate reads the core of every
//! kind; the kind's own reader reads `data` (`ngfxe-images` reads `flash-image/1`).
//!
//! Reading ([`Index::read`]) refuses a whole document only when it is no index: more than 16 MiB, not JSON, no
//! `schema`, another family or major version (checked before any other field), or a required field of the index
//! missing or of the wrong type. An entry that breaks a rule is skipped and reported ([`Skipped`]), and the rest are
//! read; a wrong optional field is dropped; unknown fields are ignored. A part ([`PartRef`], [`read_part`]) is more
//! entries at a URL the index names with its size and SHA-256, so the index alone stands for everything it lists.
//!
//! An entry's identity ([`Entry::identity`]) is its kind's name and the SHA-256 of its first file's content (the
//! unpacked bytes when it is encoded): two registries offering the same bytes offer one thing.
//!
//! Writing ([`Index::to_json`]) is deterministic: the fields in the types' order, empty optional fields left out, the
//! entries sorted by id, two-space indentation, a trailing newline.
//!
//! Signatures ([`signed`], native only): an index may be signed by `<its URL>.sig` beside it (`ngfxe.sig/1`, Ed25519
//! over the index's exact bytes); the reader checks it against the keys it trusts and refuses an index whose
//! `sequence` is lower than the last it accepted from that registry.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod read;
#[cfg(not(target_arch = "wasm32"))]
pub mod signed;

pub use read::read_part;

/// The index's schema id this version reads and writes.
pub const SCHEMA: &str = "ngfxe.registry/1";
/// The index's schema family.
pub const FAMILY: &str = "ngfxe.registry/";
/// A part's schema id.
pub const PART_SCHEMA: &str = "ngfxe.registry.part/1";
/// A part's schema family.
pub const PART_FAMILY: &str = "ngfxe.registry.part/";
/// The major version read.
pub const MAJOR: u32 = 1;
/// The index's file name in a published folder.
pub const INDEX_NAME: &str = "registry.json";
/// The largest index or part read.
pub const DOC_MAX: u64 = 16 << 20;
/// The most parts an index names.
pub const PARTS_MAX: usize = 256;
/// The most kinds a part names (more are cut).
pub const KINDS_MAX: usize = 64;
/// The most products a part or an entry's `requires` names (more are cut).
pub const PRODUCTS_MAX: usize = 64;
/// The most entries an index and its parts hold together.
pub const ENTRIES_MAX: usize = 100_000;
/// The most files of an entry.
pub const FILES_MAX: usize = 64;
/// The largest file in the envelope (each kind narrower).
pub const FILE_MAX: u64 = 1 << 30;
/// The most further places of a file (`urls`).
pub const URLS_MAX: usize = 8;
/// The most previews of an entry.
pub const PREVIEWS_MAX: usize = 8;
/// The largest preview.
pub const PREVIEW_MAX: u64 = 2 << 20;
/// The most tags of an entry (more are cut).
pub const TAGS_MAX: usize = 16;
/// The most categories of an entry (more are cut).
pub const CATEGORIES_MAX: usize = 8;
/// The most links of an entry (more are cut).
pub const LINKS_MAX: usize = 32;
/// The longest name, title or short text.
pub const SHORT_MAX: usize = 80;
/// The longest description of an entry.
pub const DESCRIPTION_MAX: usize = 4000;
/// The longest description of an index.
pub const INDEX_DESCRIPTION_MAX: usize = 1000;
/// The longest notice.
pub const NOTICE_MAX: usize = 500;
/// The longest reference.
pub const REF_MAX: usize = 2048;
/// The longest `mailto:` takedown, in bytes.
pub const MAILTO_MAX: usize = 320;
/// The largest `sequence` (JSON's safe integers: 2^53 − 1).
pub const SEQUENCE_MAX: u64 = (1 << 53) - 1;

/// Who publishes a registry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Publisher {
    /// For people.
    pub name: String,
    /// Their page (HTTPS); empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
}

/// Who wrote an index: informational.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Producer {
    /// The program (`ngfxe`).
    pub name: String,
    /// Its version.
    pub version: String,
}

/// How an index is signed: the scheme and the key the publisher states (a reader trusts only keys it pinned).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Signing {
    /// `ed25519`.
    pub scheme: String,
    /// The public key, lower-case hexadecimal.
    pub key: String,
}

/// A part the index names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PartRef {
    /// Where: resolved against the index.
    pub url: String,
    /// Its size, bytes.
    pub size: u64,
    /// Its SHA-256.
    pub sha256: String,
    /// For people; empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The kinds of its entries (`flash-image/1`); empty: any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    /// The products its entries are for; empty: any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub products: Vec<String>,
    /// How many entries it holds; informational.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
}

impl PartRef {
    /// Whether the part may hold an entry of a kind this reader reads (its `kinds` lists one, or none at all).
    #[must_use]
    pub fn may_hold(&self, kinds: &[&str]) -> bool {
        self.kinds.is_empty() || self.kinds.iter().any(|k| kinds.contains(&k.as_str()))
    }
}

/// A size and a SHA-256.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    /// Bytes.
    pub size: u64,
    /// Lower-case hexadecimal.
    pub sha256: String,
}

/// One file of an entry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct File {
    /// What it is to its kind (`image`, `stamp`).
    pub role: String,
    /// Its name where it is installed; empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// A relative path, tried first; empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// Further places with the same bytes, tried in order after `path`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
    /// The bytes as they come down.
    pub size: u64,
    /// Their SHA-256.
    pub sha256: String,
    /// Its media type.
    #[serde(rename = "type")]
    pub media: String,
    /// `gzip`, or empty: as it comes down.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub encoding: String,
    /// The unpacked bytes, when it is encoded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unpacked: Option<Blob>,
    /// A reader that does not know its role may leave it out; false: the entry needs it. Each kind says whether its
    /// readers go by it.
    #[serde(skip_serializing_if = "core::ops::Not::not")]
    pub optional: bool,
}

impl File {
    /// Every place it may come from, in order: `path`, then `urls`.
    #[must_use]
    pub fn places(&self) -> Vec<&str> {
        let mut v: Vec<&str> = Vec::with_capacity(1 + self.urls.len());
        if !self.path.is_empty() {
            v.push(&self.path);
        }
        v.extend(self.urls.iter().map(String::as_str));
        v
    }

    /// The SHA-256 of its content: the unpacked bytes' when encoded.
    #[must_use]
    pub fn content_sha256(&self) -> &str {
        self.unpacked.as_ref().map_or(&self.sha256, |u| &u.sha256)
    }
}

/// What an entry needs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Requires {
    /// The oldest ngfxe that reads it fully (`0.4.0`); empty: any.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ngfxe: String,
    /// The type designators it is for; empty: any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub products: Vec<String>,
}

impl Requires {
    fn is_empty(&self) -> bool {
        self.ngfxe.is_empty() && self.products.is_empty()
    }
}

/// A link to another entry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Link {
    /// `needs`, `replaces`, `related`.
    pub rel: String,
    /// The other entry's id.
    pub id: String,
    /// The other registry's index; empty: this one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub registry: String,
}

/// One entry: the envelope's core and its kind's `data`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    /// Unique in the registry.
    pub id: String,
    /// Its kind and the kind's major version: `flash-image/1`.
    pub kind: String,
    /// What a list shows.
    pub title: String,
    /// The content's own version; empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// Plain text; empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Its files, in its kind's order.
    pub files: Vec<File>,
    /// Pictures of it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<File>,
    /// An SPDX expression, or `NOASSERTION`.
    pub licence: String,
    /// Whose it is, or the credit asked for; empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub notice: String,
    /// When it was added, UTC.
    pub added: String,
    /// When it last changed, UTC; empty when never.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub updated: String,
    /// Words to search by.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Paths to browse by.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// What it needs.
    #[serde(skip_serializing_if = "Requires::is_empty")]
    pub requires: Requires,
    /// Other entries it points at.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    /// Its kind's fields.
    pub data: Value,
}

/// A kind's name and major version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind<'a> {
    /// `flash-image`.
    pub name: &'a str,
    /// `1`.
    pub major: u32,
}

impl Kind<'_> {
    /// A kind id read: `name/N`, the name `[a-z][a-z0-9-]*` of at most 40, the major 1 to 999.
    #[must_use]
    pub fn parse(id: &str) -> Option<Kind<'_>> {
        let (name, major) = id.split_once('/')?;
        let nb = name.as_bytes();
        let name_ok = !nb.is_empty()
            && nb.len() <= 40
            && nb.first().is_some_and(u8::is_ascii_lowercase)
            && nb
                .iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-');
        let major_ok = !major.is_empty()
            && major.len() <= 3
            && !major.starts_with('0')
            && major.bytes().all(|c| c.is_ascii_digit());
        (name_ok && major_ok).then(|| Kind {
            name,
            major: major.parse().unwrap_or(0),
        })
    }
}

impl Entry {
    /// Its kind, read.
    #[must_use]
    pub fn kind(&self) -> Option<Kind<'_>> {
        Kind::parse(&self.kind)
    }

    /// Its identity: its kind's name and the SHA-256 of its first file's content.
    #[must_use]
    pub fn identity(&self) -> Option<(&str, &str)> {
        Some((self.kind()?.name, self.files.first()?.content_sha256()))
    }

    /// Its files of a role, in order.
    pub fn files_of<'a>(&'a self, role: &'a str) -> impl Iterator<Item = &'a File> + 'a {
        self.files.iter().filter(move |f| f.role == role)
    }
}

/// A registry's index.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Index {
    /// [`SCHEMA`].
    pub schema: String,
    /// Its name, as the apps show it.
    pub name: String,
    /// What it offers; empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Who publishes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<Publisher>,
    /// Its page (HTTPS); empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub homepage: String,
    /// On what terms its files are offered (HTTPS); empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub terms: String,
    /// Where a rights holder asks for a file's removal (HTTPS or `mailto:`); empty when none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub takedown: String,
    /// When it was written, UTC.
    pub updated: String,
    /// Increasing from one publication to the next (the publish time in seconds): a reader refuses a signed index whose
    /// sequence is lower than the last it accepted.
    pub sequence: u64,
    /// Who wrote it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub producer: Option<Producer>,
    /// How it is signed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signing: Option<Signing>,
    /// Its parts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartRef>,
    /// Its entries.
    pub entries: Vec<Entry>,
}

/// An entry not read: where (its id, else its place) and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// The entry's id, or its place (`entries[3]`, `part parts/a.json entries[3]`).
    pub at: String,
    /// Why.
    pub why: String,
}

impl fmt::Display for Skipped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.at, self.why)
    }
}

/// An index read: its entries that hold, and what was skipped.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexRead {
    /// The index, its entries all valid by the envelope.
    pub index: Index,
    /// The entries skipped, in order.
    pub skipped: Vec<Skipped>,
}

/// Why an index or a part was refused whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryError {
    /// Larger than [`DOC_MAX`].
    TooLarge(u64),
    /// Not JSON: the parser's words.
    NotJson(String),
    /// JSON, but no registry's index: why.
    NotARegistry(String),
    /// An index of another major version: its schema.
    Version(String),
    /// A required field is not what the format says: why.
    Invalid(String),
    /// A part: its URL, and why.
    Part(String, String),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegistryError::TooLarge(n) => write!(f, "the registry's index is {n} bytes: more than an index can be"),
            RegistryError::NotJson(e) => write!(f, "the registry's index is not JSON: {e}"),
            RegistryError::NotARegistry(why) => write!(f, "not a registry's index ({SCHEMA}): {why}"),
            RegistryError::Version(s) => write!(
                f,
                "the registry's index is `{s}`; this ngfxe reads `{SCHEMA}` (a newer ngfxe reads it)"
            ),
            RegistryError::Invalid(why) => write!(f, "the registry's index: {why}"),
            RegistryError::Part(url, why) => write!(f, "the registry's part `{url}`: {why}"),
        }
    }
}

impl std::error::Error for RegistryError {}

/// The schema id a document names, when it is an object with a string `schema`: tells an index from another format
/// before reading it.
#[must_use]
pub fn schema_of(v: &Value) -> Option<&str> {
    v.get("schema").and_then(Value::as_str)
}

/// Whether `schema` is of this family (an index), any major.
#[must_use]
pub fn is_registry_schema(schema: &str) -> bool {
    schema.starts_with(FAMILY)
}

impl Index {
    /// An empty index.
    #[must_use]
    pub fn new(name: &str, updated: &str, sequence: u64) -> Index {
        Index {
            schema: SCHEMA.to_owned(),
            name: name.to_owned(),
            description: String::new(),
            publisher: None,
            homepage: String::new(),
            terms: String::new(),
            takedown: String::new(),
            updated: updated.to_owned(),
            sequence,
            producer: None,
            signing: None,
            parts: Vec::new(),
            entries: Vec::new(),
        }
    }

    /// Reads an index, skipping the entries that break a rule.
    ///
    /// # Errors
    /// [`RegistryError`], for the document as a whole.
    pub fn read(bytes: &[u8]) -> Result<IndexRead, RegistryError> {
        read::index(bytes)
    }

    /// The index as its file holds it, written deterministically.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut i = self.clone();
        i.entries.sort_by(|a, b| a.id.cmp(&b.id));
        let mut s = serde_json::to_string_pretty(&i).unwrap_or_default();
        s.push('\n');
        s
    }

    /// The entry of an id.
    #[must_use]
    pub fn find(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// Adds an entry, replacing the one with its id.
    pub fn upsert(&mut self, e: Entry) {
        match self.entries.iter_mut().find(|x| x.id == e.id) {
            Some(old) => *old = e,
            None => self.entries.push(e),
        }
        self.entries.sort_by(|a, b| a.id.cmp(&b.id));
    }
}

// ---- the field rules; the public ones serve other readers too ----

/// Whether `s` may name a file or a folder (an id): 1 to 80 ASCII letters, digits, `.`, `_` and `-`, starting with a
/// letter or a digit.
#[must_use]
pub fn is_safe_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= SHORT_MAX
        && b.first().is_some_and(u8::is_ascii_alphanumeric)
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

/// Whether `s` is 64 lower-case hexadecimal digits.
#[must_use]
pub fn is_sha256(s: &str) -> bool {
    ngfxe_digest::is_lower_hex(s, 64)
}

/// Whether `s` is short text: 1 to `max` characters, not only whitespace, none a control character.
#[must_use]
pub fn is_short(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control)
}

/// Whether `s` is one line of at most `max` characters (no control character; may be empty).
#[must_use]
pub(crate) fn is_line(s: &str, max: usize) -> bool {
    s.chars().count() <= max && !s.chars().any(char::is_control)
}

/// Whether `s` is plain text of at most `max` characters: lines, no other control character.
#[must_use]
pub(crate) fn is_plain(s: &str, max: usize) -> bool {
    s.chars().count() <= max && !s.chars().any(|c| c.is_control() && c != '\n')
}

/// Whether `s` is a UTC time to the second, `YYYY-MM-DDTHH:MM:SSZ`.
#[must_use]
pub fn is_time(s: &str) -> bool {
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<u32> {
        let d = b.get(r)?;
        d.iter()
            .all(u8::is_ascii_digit)
            .then(|| d.iter().fold(0u32, |n, c| n * 10 + u32::from(c - b'0')))
    };
    b.len() == 20
        && b.get(4) == Some(&b'-')
        && b.get(7) == Some(&b'-')
        && b.get(10) == Some(&b'T')
        && b.get(13) == Some(&b':')
        && b.get(16) == Some(&b':')
        && b.get(19) == Some(&b'Z')
        && num(0..4).is_some()
        && num(5..7).is_some_and(|m| (1..=12).contains(&m))
        && num(8..10).is_some_and(|d| (1..=31).contains(&d))
        && num(11..13).is_some_and(|h| h <= 23)
        && num(14..16).is_some_and(|m| m <= 59)
        && num(17..19).is_some_and(|s| s <= 59)
}

/// Whether `r` starts with `http://` or `https://` (any case).
#[must_use]
pub fn is_http(r: &str) -> bool {
    let lower = r.get(..8).map(str::to_ascii_lowercase).unwrap_or_default();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Whether `r` is a relative path of plain segments — ASCII letters, digits, `.`, `_`, `~`, `+` and `-`, never `.` or
/// `..`, no leading `/`, no `\`, no query or fragment — of at most [`REF_MAX`] bytes.
#[must_use]
pub(crate) fn is_relative(r: &str) -> bool {
    !r.is_empty()
        && r.len() <= REF_MAX
        && !is_http(r)
        && r.split('/').all(|seg| {
            !seg.is_empty()
                && seg != "."
                && seg != ".."
                && seg
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'~' | b'+' | b'-'))
        })
}

/// Whether `r` is an absolute `http(s)://` URL with a host, printable ASCII, at most [`REF_MAX`] bytes.
#[must_use]
pub(crate) fn is_absolute(r: &str) -> bool {
    let rest = r.split_once("://").map_or("", |(_, rest)| rest);
    r.len() <= REF_MAX
        && is_http(r)
        && !rest.is_empty()
        && !rest.starts_with('/')
        && r.bytes().all(|c| c.is_ascii_graphic())
}

/// Whether `r` is a URL an index may hold: relative or absolute.
#[must_use]
pub fn is_url(r: &str) -> bool {
    is_relative(r) || is_absolute(r)
}

/// Whether `r` is an `https://` URL with a host.
#[must_use]
pub(crate) fn is_https(r: &str) -> bool {
    is_absolute(r) && r.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"))
}

/// Whether `s` is a type designator: `RH-20`, `NHL-4JX`.
#[must_use]
pub(crate) fn is_designator(s: &str) -> bool {
    let Some((a, b)) = s.split_once('-') else {
        return false;
    };
    (2..=4).contains(&a.len())
        && a.bytes().all(|c| c.is_ascii_uppercase())
        && (1..=5).contains(&b.len())
        && b.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// Whether `s` may be a licence: an SPDX expression's characters (`CC-BY-4.0`, `LicenseRef-x`, `MIT OR Apache-2.0`)
/// or `NOASSERTION`, 1 to 200 of them.
#[must_use]
pub(crate) fn is_licence(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 200
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b':' | b'(' | b')' | b' ' | b'-'))
}

/// Whether `s` is a media type: `type/subtype`.
#[must_use]
pub(crate) fn is_media_type(s: &str) -> bool {
    let Some((t, sub)) = s.split_once('/') else {
        return false;
    };
    !t.is_empty()
        && t.bytes().all(|c| c.is_ascii_lowercase())
        && !sub.is_empty()
        && sub.len() <= 127
        && sub
            .bytes()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && sub
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'+' | b'-'))
}

/// Whether `s` is a version `X.Y.Z` (whole numbers, no leading zero).
#[must_use]
pub(crate) fn is_version(s: &str) -> bool {
    version_of(s).is_some()
}

/// A version `X.Y.Z` as numbers.
#[must_use]
pub fn version_of(s: &str) -> Option<(u32, u32, u32)> {
    let mut it = s.split('.');
    let mut n = || -> Option<u32> {
        let p = it.next()?;
        (!p.is_empty() && p.len() <= 5 && (p == "0" || !p.starts_with('0')) && p.bytes().all(|c| c.is_ascii_digit()))
            .then(|| p.parse().ok())
            .flatten()
    };
    let v = (n()?, n()?, n()?);
    it.next().is_none().then_some(v)
}

/// Whether `s` is a word of a list (`[a-z0-9][a-z0-9-]*`, at most 32).
#[must_use]
pub(crate) fn is_word(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 32
        && b.first().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// Whether `s` is a role (`[a-z][a-z0-9-]*`, at most 32).
#[must_use]
pub(crate) fn is_role(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_lowercase) && is_word(s)
}

#[cfg(test)]
mod tests;
