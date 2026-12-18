// SPDX-License-Identifier: MPL-2.0

//! The manifest (`modules/ngfxe-assets/sounds/sounds.yaml`, schema [`SCHEMA`]) as data: a record per piece (the unit
//! of credit) and per stored file. A piece records the source file fetched, never the file: sources stay outside the
//! repository. Each output has one renderer here: the canonical text ([`Manifest::text`], `ngfxe-yaml`'s subset, its
//! paragraphs by width), the set's identity ([`Manifest::identity`]), the credits file ([`credits`]), the pages'
//! credits ([`web_credits`]) and the set's Rust ([`set_rs`]).
//!
//! `cargo xtask sounds check` holds the manifest to `docs/decisions.md#sound-licences`: an allowed licence, worldwide;
//! a CC BY piece's credit, page, changes and alternate; every file recorded.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ngfxe_yaml::{Strings, Value as Yaml};
use serde::{Deserialize, Serialize};

use crate::Codec;

/// The manifest's schema: its version, a whole number.
pub const SCHEMA: u32 = 1;
/// The folder, under the sounds' folder, that keeps each earlier manifest a set extends ([`Manifest::extends`]), byte
/// for byte, named by its SHA-256 (`history/<sha256>.json`): its identity's text ([`Manifest::identity`]), read by
/// [`Manifest::from_identity`].
pub const HISTORY: &str = "history";

/// The manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// [`SCHEMA`]. The identity's JSON names it `ngfxe.sounds/<n>` ([`Manifest::identity`]).
    #[serde(serialize_with = "schema_name")]
    pub schema: u32,
    /// What the folder is, in a sentence.
    pub about: String,
    /// The rules the set follows, as headings of `docs/decisions.md`.
    pub rules: Vec<String>,
    /// The earlier sets this one holds unchanged, oldest first, each by its identity (the SHA-256 of its manifest,
    /// lowercase hex, kept in [`HISTORY`]): every file an earlier set records is here with the same bytes and digests,
    /// and its decodings and frames too ([`additions_only`]), so a replay log that names it still replays. Absent from
    /// a set that extends none, so the earlier manifests keep their bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extends: Vec<String>,
    /// The pieces, each credited once however many files are made of it.
    pub pieces: Vec<Piece>,
    /// The stored files.
    pub items: Vec<Item>,
}

/// A piece: what is credited.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    /// Its id, which items name.
    pub id: String,
    /// Its title, as its source spells it.
    pub title: String,
    /// Its author, as its source names them.
    pub author: String,
    /// The work behind the recording when it is another's (a composer's), else empty.
    pub work: String,
    /// The source's identifier (an ISRC), else empty.
    pub isrc: String,
    /// Its page, where the licence is stated; empty for a sound the project made.
    pub page: String,
    /// The licence.
    pub licence: Licence,
    /// The credit its author asks for, verbatim, a line each; empty when none is asked.
    pub credit: Vec<String>,
    /// A public-domain or CC0 replacement should it be withdrawn, else empty.
    pub alternate: String,
    /// The file fetched; `None` for a sound the project made ([`Piece::made`]).
    pub source: Option<Source>,
    /// How the project made it, else empty.
    pub made: String,
}

/// A piece's licence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Licence {
    /// Its SPDX identifier (`CC-BY-4.0`, `CC0-1.0`, …).
    pub spdx: String,
    /// The licence's URL.
    pub url: String,
    /// The source's statement, in its own few words.
    pub words: String,
    /// Where it holds: `worldwide`, the only value the rules allow.
    #[serde(rename = "where")]
    pub where_: String,
    /// The day the statement was read at the piece's page.
    pub read: String,
}

/// A source file, as fetched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// Its URL.
    pub url: String,
    /// The day it was fetched.
    pub fetched: String,
    /// Its length in bytes.
    pub bytes: u64,
    /// Its SHA-256, lowercase hex.
    pub sha256: String,
    /// Its decoding as the tool read it: the samples a re-making starts from.
    pub decoded: Decoded,
}

/// A source's decoding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decoded {
    /// The decoder and its version.
    pub by: String,
    /// Samples a second.
    pub rate: u32,
    /// Channels.
    pub channels: u8,
    /// Samples per channel.
    pub samples: u64,
    /// The SHA-256 of its 16-bit little-endian samples, interleaved.
    pub sha256: String,
}

/// A stored file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// Its id: its path under `modules/ngfxe-assets/sounds/` without `.opus`.
    pub id: String,
    /// The piece it is made of.
    pub piece: String,
    /// What it is for (a station, a number, the microphone).
    #[serde(rename = "use")]
    pub use_: String,
    /// How it is made from the piece.
    pub recipe: Recipe,
    /// What was changed, generated from the recipe ([`changes`]).
    pub changes: String,
    /// Its path under `modules/ngfxe-assets/sounds/`.
    pub file: String,
    /// Its length in bytes.
    pub bytes: u64,
    /// Its SHA-256, lowercase hex.
    pub sha256: String,
    /// The decodings the machine takes.
    pub forms: Vec<Form>,
    /// Its far end's frames.
    pub frames: Vec<Frames>,
}

/// How a stored file is made from its piece's source (or made outright).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// Where the cut starts in the source, milliseconds.
    pub from_ms: u32,
    /// How long it is, milliseconds; 0: to the source's end.
    pub length_ms: u32,
    /// The fade in, milliseconds.
    pub fade_in_ms: u32,
    /// The fade out, milliseconds.
    pub fade_out_ms: u32,
    /// The encoding's sample rate.
    pub rate: u32,
    /// Its channels.
    pub channels: u8,
    /// The target RMS level, dBFS.
    pub rms_dbfs: i32,
    /// The peak limit, dBFS.
    pub peak_dbfs: i32,
    /// The Opus bitrate, bits a second (constrained VBR).
    pub bitrate: u32,
    /// Music (Opus's audio application) or the telephone's sound (its VoIP one).
    pub music: bool,
    /// The codecs whose frames are made of it (`fr`, `amr122`, `amr102`, `amr795`, `amr475`).
    pub frames: Vec<Codec>,
}

/// A decoding the machine takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    /// Samples a second.
    pub rate: u32,
    /// Channels.
    pub channels: u8,
    /// Samples per channel.
    pub samples: u64,
    /// The SHA-256 of the samples.
    pub sha256: String,
}

/// An item's far-end frames in one codec.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frames {
    /// The codec ([`Codec::name`]).
    pub codec: Codec,
    /// Its path under `modules/ngfxe-assets/sounds/`.
    pub file: String,
    /// Its length in bytes.
    pub bytes: u64,
    /// Its SHA-256, lowercase hex.
    pub sha256: String,
    /// The frame count.
    pub count: u64,
    /// The encoder and its version.
    pub by: String,
}

/// The schema as the identity's JSON names it: `ngfxe.sounds/1`.
fn schema_name<S: serde::Serializer>(schema: &u32, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&format!("ngfxe.sounds/{schema}"))
}

/// A value of the YAML as JSON, for serde to read the records from.
fn json_of(v: &Yaml) -> serde_json::Value {
    match v {
        Yaml::Null => serde_json::Value::Null,
        Yaml::Bool(b) => serde_json::Value::Bool(*b),
        Yaml::Int(n) => serde_json::Value::from(*n),
        Yaml::Str(s) | Yaml::Text(s) => serde_json::Value::String(s.clone()),
        Yaml::Seq(items) => serde_json::Value::Array(items.iter().map(json_of).collect()),
        Yaml::Map(entries) => serde_json::Value::Object(entries.iter().map(|(k, v)| (k.clone(), json_of(v))).collect()),
    }
}

/// A JSON text read as the YAML's values, each object's keys in the text's order (the records' fields in theirs).
struct InOrder(Yaml);

impl<'de> Deserialize<'de> for InOrder {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(InOrderVisitor).map(InOrder)
    }
}

struct InOrderVisitor;

impl<'de> serde::de::Visitor<'de> for InOrderVisitor {
    type Value = Yaml;

    fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("null, a boolean, an integer, a string, a list or an object")
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Yaml, E> {
        Ok(Yaml::Null)
    }

    fn visit_bool<E: serde::de::Error>(self, b: bool) -> Result<Yaml, E> {
        Ok(Yaml::Bool(b))
    }

    fn visit_i64<E: serde::de::Error>(self, n: i64) -> Result<Yaml, E> {
        Ok(Yaml::Int(n))
    }

    fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<Yaml, E> {
        i64::try_from(n)
            .map(Yaml::Int)
            .map_err(|_| E::custom("an integer out of range"))
    }

    fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Yaml, E> {
        Ok(Yaml::Str(s.into()))
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut a: A) -> Result<Yaml, A::Error> {
        let mut items = Vec::new();
        while let Some(InOrder(v)) = a.next_element()? {
            items.push(v);
        }
        Ok(Yaml::Seq(items))
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut a: A) -> Result<Yaml, A::Error> {
        let mut entries = Vec::new();
        while let Some((k, InOrder(v))) = a.next_entry::<String, InOrder>()? {
            entries.push((k, v));
        }
        Ok(Yaml::Map(entries))
    }
}

impl Manifest {
    /// Parses `text`, the manifest's YAML.
    ///
    /// # Errors
    /// The reader's message, or the field that is missing, unknown or of another type.
    pub fn parse(text: &str) -> Result<Manifest, String> {
        let v = ngfxe_yaml::parse(text)?;
        serde_json::from_value(json_of(&v)).map_err(|e| e.to_string())
    }

    /// Its canonical text: `ngfxe-yaml`'s subset, its fields in the records' order, a string a paragraph where its line
    /// would be wider than 120 columns ([`Strings::ByWidth`]).
    #[must_use]
    pub fn text(&self) -> String {
        let mut v = serde_json::from_str::<InOrder>(&self.identity()).map_or(Yaml::Null, |v| v.0);
        // the YAML names its schema by its number
        if let Yaml::Map(entries) = &mut v
            && let Some((_, schema)) = entries.iter_mut().find(|(k, _)| k == "schema")
        {
            *schema = Yaml::Int(i64::from(self.schema));
        }
        ngfxe_yaml::emit_with(&v, Strings::ByWidth)
    }

    /// The text the set's identity is the SHA-256 of ([`crate::SET_SHA256`], which a replay log's header names): the
    /// records as pretty JSON, two spaces, a newline at the end, the schema named `ngfxe.sounds/<n>`. It is byte for
    /// byte the manifest as it was written when it was JSON (`sounds.json`), so the identity outlived the change of
    /// format.
    #[must_use]
    pub fn identity(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).unwrap_or_default();
        s.push('\n');
        s
    }

    /// Reads `text`, a set's identity ([`Manifest::identity`]): the JSON an earlier set's manifest is kept as in
    /// [`HISTORY`], its schema named `ngfxe.sounds/<n>`.
    ///
    /// # Errors
    /// The JSON reader's message, a schema not so named, or the field that is missing, unknown or of another type.
    pub fn from_identity(text: &str) -> Result<Manifest, String> {
        let mut v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let named = v.get("schema").and_then(serde_json::Value::as_str).unwrap_or_default();
        let Some(n) = named.strip_prefix("ngfxe.sounds/").and_then(|n| n.parse::<u32>().ok()) else {
            return Err(format!("the schema `{named}` is not `ngfxe.sounds/<n>`"));
        };
        v["schema"] = serde_json::Value::from(n);
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    /// The piece of `id`.
    #[must_use]
    pub fn piece(&self, id: &str) -> Option<&Piece> {
        self.pieces.iter().find(|p| p.id == id)
    }
}

/// Whether `now` holds everything `earlier` records, unchanged and in its place: each item's file with its bytes and
/// SHA-256, its decodings (rate, channels, samples, SHA-256) and its frames files (codec, file, bytes, SHA-256, count,
/// encoder) first in their lists, in their order, any new ones after them. What a replay log of the earlier set asks
/// for is then in `now` by the same SHA-256, and what is read by its place (a call's far end loops by an item's first
/// frames file) reads the same. Pieces and words may change.
///
/// # Errors
/// The first earlier file that changed, went or moved, by its path.
pub fn additions_only(earlier: &Manifest, now: &Manifest) -> Result<(), String> {
    for e in &earlier.items {
        let Some(n) = now.items.iter().find(|n| n.id == e.id) else {
            return Err(format!("{}: the earlier set's item is gone", e.file));
        };
        if (&n.file, n.bytes, &n.sha256) != (&e.file, e.bytes, &e.sha256) {
            return Err(format!("{}: the earlier set's file changed", e.file));
        }
        if n.forms.get(..e.forms.len()) != Some(e.forms.as_slice()) {
            return Err(format!(
                "{}: the earlier set's decodings changed, went or moved",
                e.file
            ));
        }
        if let Some((_, f)) = e.frames.iter().enumerate().find(|(k, f)| n.frames.get(*k) != Some(*f)) {
            return Err(format!("{}: the earlier set's frames changed, went or moved", f.file));
        }
    }
    Ok(())
}

/// A level as text: `−20 dBFS`.
fn db(v: i32) -> String {
    if v < 0 {
        format!("\u{2212}{} dBFS", -v)
    } else {
        format!("{v} dBFS")
    }
}

/// Milliseconds as text: `40 s`, `1.5 s`, `250 ms`.
fn ms(v: u32) -> String {
    if v.is_multiple_of(1000) {
        format!("{} s", v / 1000)
    } else if v >= 1000 {
        format!("{}.{} s", v / 1000, (v % 1000) / 100)
    } else {
        format!("{v} ms")
    }
}

/// The `changes` text for `item`, generated from its recipe so the two always match.
#[must_use]
pub fn changes(item: &Item, made: bool) -> String {
    let r = &item.recipe;
    let mut w: Vec<String> = Vec::new();
    if made {
        w.push(String::from("made by the project's tool"));
    } else if r.from_ms == 0 && r.length_ms == 0 {
        w.push(String::from("the whole piece"));
    } else if r.length_ms == 0 {
        w.push(format!("from {} to its end", ms(r.from_ms)));
    } else if r.from_ms == 0 {
        w.push(format!("its first {}", ms(r.length_ms)));
    } else {
        w.push(format!("{} from {}", ms(r.length_ms), ms(r.from_ms)));
    }
    if r.fade_in_ms != 0 {
        w.push(format!("faded in over {}", ms(r.fade_in_ms)));
    }
    if r.fade_out_ms != 0 {
        w.push(format!("faded out over {}", ms(r.fade_out_ms)));
    }
    w.push(format!(
        "level set (RMS {}, peaks under {})",
        db(r.rms_dbfs),
        db(r.peak_dbfs)
    ));
    w.push(format!(
        "{}, {} Hz",
        if r.channels == 1 { "mono" } else { "stereo" },
        r.rate
    ));
    w.push(format!("Opus at {} kbit/s", r.bitrate / 1000));
    if !r.frames.is_empty() {
        let names: Vec<&str> = r
            .frames
            .iter()
            .map(|c| match c {
                Codec::Fr => "GSM full rate",
                Codec::Amr12_2 => "AMR 12.2 kbit/s",
                Codec::Amr10_2 => "AMR 10.2 kbit/s",
                Codec::Amr7_95 => "AMR 7.95 kbit/s",
                Codec::Amr4_75 => "AMR 4.75 kbit/s",
            })
            .collect();
        w.push(format!("coded into speech frames ({})", names.join(", ")));
    }
    let mut s = w.join("; ");
    s.push('.');
    if let Some(first) = s.get(..1) {
        let up = first.to_uppercase();
        s.replace_range(..1, &up);
    }
    s
}

/// The last line of the credits file and the pages' credits; the project's own sounds are not credited.
pub const OTHERS: &str = "Every other built-in sound is generated by ngfxe itself.";

/// Whether `p` is credited: it has a source, fetched from its author. The project's own sounds stay in the manifest
/// (for the set's identity and the checks) but are never credited.
#[must_use]
pub fn credited(p: &Piece) -> bool {
    p.source.is_some()
}

/// What in `text` cites the project's internal records (`ngfxe:N…`, a section mark, `plan NNNN`, `WP X.Y`), which no
/// page or credit may name; `None` when nothing does.
#[must_use]
pub fn internal_citation(text: &str) -> Option<&'static str> {
    if text.contains("ngfxe:N") {
        return Some("a note (`ngfxe:N…`)");
    }
    if text.contains('\u{a7}') {
        return Some("a section mark");
    }
    let bytes = text.as_bytes();
    let after = |k: usize, m: &str| bytes.get(k + m.len()..).unwrap_or_default();
    let plan = text.match_indices("plan ").any(|(k, m)| {
        let rest = after(k, m);
        rest.len() >= 4 && rest.iter().take(4).all(u8::is_ascii_digit)
    });
    if plan {
        return Some("a plan (`plan NNNN`)");
    }
    let package = text.match_indices("WP ").any(|(k, m)| {
        let rest = after(k, m);
        rest.first().is_some_and(u8::is_ascii_uppercase) && rest.iter().take(4).any(|b| *b == b'.')
    });
    if package {
        return Some("a work package (`WP X.Y`)");
    }
    None
}

/// The credits file (`modules/ngfxe-assets/sounds/CREDITS.md`): per [`credited`] piece, its author's credit verbatim,
/// its page and licence, and each file made of it with its use and changes; then [`OTHERS`].
#[must_use]
pub fn credits(m: &Manifest) -> String {
    let mut s = String::from(
        "<!-- Generated by `cargo xtask sounds credits` from sounds.yaml (`sounds check` holds it); do not edit. -->\n\n\
         # The built-in sounds: credits\n\n\
         The music among the emulator's built-in sounds (the FM radio's stations, a call's hold music, and the tune \
         a call's far end plays) and its licences. It is not under the code's licence (MPL-2.0): each piece is \
         under its own licence, named below with the credit its author asks for. Whoever passes the sounds on \
         passes this file with them.\n",
    );
    let list: Vec<&Piece> = m.pieces.iter().filter(|p| credited(p)).collect();
    if !list.is_empty() {
        s.push_str("\n## Music\n");
    }
    for p in list {
        s.push_str(&format!("\n### {}\n\n", p.title));
        if !p.credit.is_empty() {
            s.push_str("```\n");
            for l in &p.credit {
                s.push_str(l);
                s.push('\n');
            }
            s.push_str("```\n\n");
        }
        if !p.work.is_empty() {
            s.push_str(&format!("- The work: {}\n", p.work));
        }
        if !p.page.is_empty() {
            s.push_str(&format!("- Its page: <{}>\n", p.page));
        }
        s.push_str(&format!(
            "- Licence: {} (`{}`), <{}> — read at its page on {}\n",
            p.licence.words, p.licence.spdx, p.licence.url, p.licence.read
        ));
        if let Some(src) = &p.source {
            s.push_str(&format!("- Fetched: <{}> on {}\n", src.url, src.fetched));
        }
        for i in m.items.iter().filter(|i| i.piece == p.id) {
            s.push_str(&format!("- `{}` ({}): {}\n", i.file, i.use_, i.changes));
        }
    }
    s.push('\n');
    s.push_str(OTHERS);
    s.push('\n');
    s
}

/// [`credits`] as data, in the manifest's order, for the app's and the site's *Credits and notices*
/// (`src/emulator/libs/app/ngfxe-core/src/generated/sound-credits.json`, `cargo xtask gen ts`).
#[must_use]
pub fn web_credits(m: &Manifest) -> String {
    let pieces: Vec<serde_json::Value> = m
        .pieces
        .iter()
        .filter(|p| credited(p))
        .map(|p| {
            serde_json::json!({
                "title": p.title,
                "author": p.author,
                "page": p.page,
                "licence": {
                    "spdx": p.licence.spdx,
                    "url": p.licence.url,
                    "words": p.licence.words,
                    "read": p.licence.read,
                },
                "credit": p.credit,
                "uses": m.items.iter().filter(|i| i.piece == p.id).map(|i| serde_json::json!({
                    "file": i.file,
                    "use": i.use_,
                    "changes": i.changes,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let v = serde_json::json!({
        "_comment": "@generated by cargo xtask gen ts from modules/ngfxe-assets/sounds/sounds.yaml; do not edit. \
                     The built-in sounds' credits.",
        "pieces": pieces,
        "others": OTHERS,
    });
    let mut s = serde_json::to_string_pretty(&v).unwrap_or_default();
    s.push('\n');
    s
}

/// A name in the set's Rust for an item's id: `radio/sneaky-snitch` → `RADIO_SNEAKY_SNITCH`.
#[must_use]
pub fn const_name(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect()
}

/// A hex string as a Rust byte-array literal.
fn bytes_lit(hex: &str) -> String {
    let mut parts = Vec::new();
    let b = hex.as_bytes();
    let mut k = 0;
    while k + 1 < b.len() {
        parts.push(format!("0x{}{}", char::from(b[k]), char::from(b[k + 1])));
        k += 2;
    }
    format!("[{}]", parts.join(", "))
}

/// The set's Rust (`src/emulator/libs/sound/ngfxe-sounds/src/set.rs`, `cargo xtask gen sounds`): [`SET_SHA256`] from
/// `set_sha256` (lowercase hex SHA-256 of [`Manifest::identity`]), a static per item, then [`ITEMS`] in the manifest's
/// order.
///
/// [`ITEMS`]: crate::ITEMS
/// [`SET_SHA256`]: crate::SET_SHA256
#[must_use]
pub fn set_rs(m: &Manifest, set_sha256: &str) -> String {
    let mut s = String::from(
        "// SPDX-License-Identifier: MPL-2.0\n\
         // @generated by cargo xtask gen sounds from modules/ngfxe-assets/sounds/sounds.yaml; do not edit.\n\n\
         //! The set: every stored file of `modules/ngfxe-assets/sounds/`, with the decodings the machine takes and the frames it \
         sends.\n\n",
    );
    s.push_str(if m.items.iter().any(|i| !i.frames.is_empty()) {
        "use crate::{Codec, Form, Frames, Item};\n"
    } else {
        "use crate::Item;\n"
    });
    s.push_str(&format!(
        "\n/// The set's identity: the SHA-256 of the manifest's records as JSON (`manifest::Manifest::identity`), what a replay log's header names.\n\
         #[rustfmt::skip]\npub const SET_SHA256: [u8; 32] = {};\n",
        bytes_lit(set_sha256)
    ));
    s.push_str(
        "\n/// The earlier sets this one holds unchanged (the manifest's `extends`, oldest first): a replay log that names \
         one still replays.\n#[rustfmt::skip]\npub const EXTENDS: &[[u8; 32]] = &[\n",
    );
    for e in &m.extends {
        s.push_str(&format!("    {},\n", bytes_lit(e)));
    }
    s.push_str("];\n");
    let mut names = Vec::new();
    for i in &m.items {
        let name = const_name(&i.id);
        s.push_str(&format!(
            "\n/// `{}`: {}.\n#[rustfmt::skip]\npub static {name}: Item = Item {{\n",
            i.file, i.use_
        ));
        s.push_str(&format!("    id: \"{}\",\n    file: \"{}\",\n", i.id, i.file));
        let (title, author) = m
            .piece(&i.piece)
            .map_or(("", ""), |p| (p.title.as_str(), p.author.as_str()));
        s.push_str(&format!("    title: {title:?},\n    author: {author:?},\n"));
        s.push_str(&format!(
            "    bytes: {},\n    sha256: {},\n",
            i.bytes,
            bytes_lit(&i.sha256)
        ));
        s.push_str("    forms: &[\n");
        for f in &i.forms {
            s.push_str(&format!(
                "        Form {{ rate: {}, channels: {}, samples: {}, sha256: {} }},\n",
                f.rate,
                f.channels,
                f.samples,
                bytes_lit(&f.sha256)
            ));
        }
        s.push_str("    ],\n    frames: &[\n");
        for f in &i.frames {
            s.push_str(&format!(
                "        Frames {{ codec: Codec::{:?}, file: \"{}\", bytes: {}, sha256: {}, count: {} }},\n",
                f.codec,
                f.file,
                f.bytes,
                bytes_lit(&f.sha256),
                f.count
            ));
        }
        s.push_str("    ],\n};\n");
        names.push(name);
    }
    s.push_str("\n/// Every item, in the manifest's order.\n#[rustfmt::skip]\npub static ITEMS: &[&Item] = &[\n");
    for n in &names {
        s.push_str(&format!("    &{n},\n"));
    }
    s.push_str("];\n");
    s
}
