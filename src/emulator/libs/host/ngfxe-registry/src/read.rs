// SPDX-License-Identifier: MPL-2.0

//! The index and its parts, read from their JSON values by hand so that a refusal or a skip names the field and its
//! place and nothing of the parser. The web's reader (`@ngfxe/core`'s `images/registry.ts`) gives the same messages,
//! held to them by the cases `ngfxe-images` makes.
//!
//! The order is fixed. The index: `schema`, the required fields (`name`, `updated`, `sequence`, `entries`), the
//! counts, the optional fields (dropped when wrong), the parts it names (a broken one skipped), then each entry. An
//! entry: `id`, `kind`, `title`, `files` (each file's fields in order), `licence`, `added`, `data`, then the optional
//! fields. A list field's broken items are dropped one by one, then the list is cut to its most.

use std::collections::BTreeSet;

use ngfxe_digest::sha256_hex;
use serde_json::{Map, Value};

use super::*;

type Obj = Map<String, Value>;

/// A field's value, `null` read as absent.
fn get<'a>(o: &'a Obj, name: &str) -> Option<&'a Value> {
    o.get(name).filter(|v| !v.is_null())
}

fn missing(name: &str) -> String {
    format!("missing field `{name}`")
}

/// A required string that passes `ok`, else why not.
fn req_str(o: &Obj, name: &str, ok: impl Fn(&str) -> bool, what: &str) -> Result<String, String> {
    let v = get(o, name).ok_or_else(|| missing(name))?;
    match v.as_str() {
        Some(s) if ok(s) => Ok(s.to_owned()),
        _ => Err(format!("the field `{name}` is not {what}")),
    }
}

/// An optional string that passes `ok`, else empty (dropped).
fn opt_str(o: &Obj, name: &str, ok: impl Fn(&str) -> bool) -> String {
    get(o, name)
        .and_then(Value::as_str)
        .filter(|s| ok(s))
        .map(str::to_owned)
        .unwrap_or_default()
}

/// An optional list of strings: the items that pass `ok`, at most `max`.
fn opt_words(o: &Obj, name: &str, ok: impl Fn(&str) -> bool, max: usize) -> Vec<String> {
    get(o, name)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .filter(|s| ok(s))
                .map(str::to_owned)
                .take(max)
                .collect()
        })
        .unwrap_or_default()
}

/// A whole number in `lo..=hi`.
fn whole(v: &Value, lo: u64, hi: u64) -> Option<u64> {
    v.as_u64().filter(|n| (lo..=hi).contains(n))
}

/// The major version of a schema id of `family`: `Ok(None)` when it is not of the family.
fn major_of(schema: &str, family: &str) -> Result<Option<u32>, String> {
    let Some(v) = schema.strip_prefix(family) else {
        return Ok(None);
    };
    v.parse::<u32>()
        .map(Some)
        .map_err(|_| format!("its schema `{schema}` has no major version"))
}

fn is_category(s: &str) -> bool {
    let n = s.split('/').count();
    (1..=3).contains(&n) && s.split('/').all(is_word)
}

fn is_takedown(s: &str) -> bool {
    is_https(s)
        || (s.len() <= MAILTO_MAX
            && s.strip_prefix("mailto:")
                .is_some_and(|a| a.contains('@') && !a.contains(' ')))
}

/// One file of an entry, `files[i]` or `previews[i]` (the caller's message says which).
fn file(v: &Value) -> Result<File, String> {
    let o = v.as_object().ok_or_else(|| "not an object".to_owned())?;
    let role = req_str(o, "role", is_role, "a role")?;
    let name = match get(o, "name") {
        None => String::new(),
        Some(n) => match n.as_str() {
            Some(s) if is_safe_name(s) => s.to_owned(),
            _ => return Err("the field `name` is not a safe name".to_owned()),
        },
    };
    let path = match get(o, "path") {
        None => String::new(),
        Some(p) => match p.as_str() {
            Some(s) if is_relative(s) => s.to_owned(),
            _ => return Err("the field `path` is not a relative path".to_owned()),
        },
    };
    let urls = match get(o, "urls") {
        None => Vec::new(),
        Some(u) => match u.as_array() {
            Some(a) if (1..=URLS_MAX).contains(&a.len()) && a.iter().all(|x| x.as_str().is_some_and(is_url)) => {
                a.iter().filter_map(Value::as_str).map(str::to_owned).collect()
            }
            _ => return Err(format!("the field `urls` is not a list of 1 to {URLS_MAX} URLs")),
        },
    };
    if path.is_empty() && urls.is_empty() {
        return Err("neither `path` nor `urls`".to_owned());
    }
    let size = whole(get(o, "size").ok_or_else(|| missing("size"))?, 0, FILE_MAX)
        .ok_or_else(|| "the field `size` is not a whole number of bytes up to 1 GiB".to_owned())?;
    let sha256 = req_str(o, "sha256", is_sha256, "64 lower-case hexadecimal digits")?;
    let media = req_str(o, "type", is_media_type, "a media type")?;
    let encoding = match get(o, "encoding") {
        None => String::new(),
        Some(e) if e.as_str() == Some("gzip") => "gzip".to_owned(),
        Some(_) => return Err("the field `encoding` is not `gzip`".to_owned()),
    };
    let unpacked = match get(o, "unpacked") {
        None => None,
        Some(u) => {
            let blob = u.as_object().and_then(|uo| {
                Some(Blob {
                    size: whole(get(uo, "size")?, 0, FILE_MAX)?,
                    sha256: get(uo, "sha256")?.as_str().filter(|s| is_sha256(s))?.to_owned(),
                })
            });
            Some(blob.ok_or_else(|| "the field `unpacked` is not a size and a SHA-256".to_owned())?)
        }
    };
    match (encoding.is_empty(), unpacked.is_none()) {
        (false, true) => return Err("`encoding` without `unpacked`".to_owned()),
        (true, false) => return Err("`unpacked` without `encoding`".to_owned()),
        _ => {}
    }
    let optional = match get(o, "optional") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("the field `optional` is not true or false".to_owned()),
    };
    Ok(File {
        role,
        name,
        path,
        urls,
        size,
        sha256,
        media,
        encoding,
        unpacked,
        optional,
    })
}

/// A preview: a file, a picture of at most [`PREVIEW_MAX`] bytes, not encoded.
fn preview(v: &Value) -> Option<File> {
    file(v).ok().filter(|f| {
        matches!(f.media.as_str(), "image/png" | "image/webp" | "image/jpeg")
            && f.size <= PREVIEW_MAX
            && f.encoding.is_empty()
    })
}

/// One entry, or why it is skipped.
fn entry(v: &Value) -> Result<Entry, String> {
    let o = v.as_object().ok_or_else(|| "not an object".to_owned())?;
    let id = req_str(o, "id", is_safe_name, "a safe name")?;
    let kind = req_str(o, "kind", |s| Kind::parse(s).is_some(), "a kind (`name/1`)")?;
    let title = req_str(o, "title", |s| is_short(s, SHORT_MAX), "short text")?;
    let files_v = get(o, "files").ok_or_else(|| missing("files"))?;
    let files_a = files_v
        .as_array()
        .filter(|a| (1..=FILES_MAX).contains(&a.len()))
        .ok_or_else(|| "the field `files` is not a list of 1 to 64 files".to_owned())?;
    let mut files = Vec::with_capacity(files_a.len());
    for (i, f) in files_a.iter().enumerate() {
        files.push(file(f).map_err(|why| format!("files[{i}]: {why}"))?);
    }
    let licence = req_str(o, "licence", is_licence, "an SPDX expression or NOASSERTION")?;
    let added = req_str(o, "added", is_time, "a time (YYYY-MM-DDTHH:MM:SSZ)")?;
    let data = get(o, "data").ok_or_else(|| missing("data"))?;
    if !data.is_object() {
        return Err("the field `data` is not an object".to_owned());
    }
    let previews = get(o, "previews")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(preview).take(PREVIEWS_MAX).collect())
        .unwrap_or_default();
    let requires = get(o, "requires")
        .and_then(Value::as_object)
        .map(|r| Requires {
            ngfxe: opt_str(r, "ngfxe", is_version),
            products: opt_words(r, "products", is_designator, PRODUCTS_MAX),
        })
        .unwrap_or_default();
    let links = get(o, "links")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|l| {
                    let lo = l.as_object()?;
                    Some(Link {
                        rel: get(lo, "rel")?.as_str().filter(|s| is_role(s))?.to_owned(),
                        id: get(lo, "id")?.as_str().filter(|s| is_safe_name(s))?.to_owned(),
                        registry: opt_str(lo, "registry", is_https),
                    })
                })
                .take(LINKS_MAX)
                .collect()
        })
        .unwrap_or_default();
    Ok(Entry {
        id,
        kind,
        title,
        version: opt_str(o, "version", |s| is_short(s, SHORT_MAX)),
        description: opt_str(o, "description", |s| is_plain(s, DESCRIPTION_MAX)),
        files,
        previews,
        licence,
        notice: opt_str(o, "notice", |s| is_line(s, NOTICE_MAX)),
        added,
        updated: opt_str(o, "updated", is_time),
        tags: opt_words(o, "tags", is_word, TAGS_MAX),
        categories: opt_words(o, "categories", is_category, CATEGORIES_MAX),
        requires,
        links,
        data: data.clone(),
    })
}

/// A part the index names, or why it is skipped.
fn part_ref(v: &Value) -> Result<PartRef, String> {
    let o = v.as_object().ok_or_else(|| "not an object".to_owned())?;
    let url = req_str(o, "url", is_url, "a URL")?;
    let size = whole(get(o, "size").ok_or_else(|| missing("size"))?, 1, DOC_MAX)
        .ok_or_else(|| "the field `size` is not a whole number of bytes up to 16 MiB".to_owned())?;
    let sha256 = req_str(o, "sha256", is_sha256, "64 lower-case hexadecimal digits")?;
    Ok(PartRef {
        url,
        size,
        sha256,
        title: opt_str(o, "title", |s| is_short(s, SHORT_MAX)),
        kinds: opt_words(o, "kinds", |s| Kind::parse(s).is_some(), KINDS_MAX),
        products: opt_words(o, "products", is_designator, PRODUCTS_MAX),
        count: get(o, "count").and_then(Value::as_u64),
    })
}

/// The entries of a document's list into `read`: each read, an id seen before skipped.
fn entries(list: &[Value], place: &str, read: &mut IndexRead, seen: &mut BTreeSet<String>) {
    for (i, v) in list.iter().enumerate() {
        let at = || {
            v.get("id")
                .and_then(Value::as_str)
                .filter(|s| is_safe_name(s))
                .map_or_else(|| format!("{place}entries[{i}]"), str::to_owned)
        };
        match entry(v) {
            Ok(e) if seen.contains(&e.id) => read.skipped.push(Skipped {
                at: e.id,
                why: "its id is listed twice".to_owned(),
            }),
            Ok(e) => {
                seen.insert(e.id.clone());
                read.index.entries.push(e);
            }
            Err(why) => read.skipped.push(Skipped { at: at(), why }),
        }
    }
}

pub(crate) fn index(bytes: &[u8]) -> Result<IndexRead, RegistryError> {
    if bytes.len() as u64 > DOC_MAX {
        return Err(RegistryError::TooLarge(bytes.len() as u64));
    }
    let v: Value = serde_json::from_slice(bytes).map_err(|e| RegistryError::NotJson(e.to_string()))?;
    let Some(o) = v.as_object() else {
        return Err(RegistryError::NotARegistry("it is not an object".to_owned()));
    };
    let Some(schema) = get(o, "schema").and_then(Value::as_str) else {
        return Err(RegistryError::NotARegistry("it has no `schema`".to_owned()));
    };
    match major_of(schema, FAMILY).map_err(RegistryError::NotARegistry)? {
        None => return Err(RegistryError::NotARegistry(format!("its schema is `{schema}`"))),
        Some(MAJOR) => {}
        Some(_) => return Err(RegistryError::Version(schema.to_owned())),
    }
    let invalid = RegistryError::Invalid;
    let name = req_str(o, "name", |s| is_short(s, SHORT_MAX), "short text").map_err(invalid)?;
    let updated = req_str(o, "updated", is_time, "a time (YYYY-MM-DDTHH:MM:SSZ)").map_err(invalid)?;
    let sequence = whole(
        get(o, "sequence").ok_or_else(|| invalid(missing("sequence")))?,
        1,
        SEQUENCE_MAX,
    )
    .ok_or_else(|| {
        invalid(format!(
            "the field `sequence` is not a whole number from 1 to {SEQUENCE_MAX}"
        ))
    })?;
    let list = get(o, "entries")
        .ok_or_else(|| invalid(missing("entries")))?
        .as_array()
        .ok_or_else(|| invalid("the field `entries` is not a list".to_owned()))?;
    let parts_v: &[Value] = get(o, "parts").and_then(Value::as_array).map_or(&[], Vec::as_slice);
    if parts_v.len() > PARTS_MAX {
        return Err(invalid(format!("more than {PARTS_MAX} parts")));
    }
    if list.len() > ENTRIES_MAX {
        return Err(invalid(format!("more than {ENTRIES_MAX} entries")));
    }
    let publisher = get(o, "publisher").and_then(Value::as_object).and_then(|p| {
        let name = opt_str(p, "name", |s| is_short(s, SHORT_MAX));
        (!name.is_empty()).then(|| Publisher {
            name,
            url: opt_str(p, "url", is_https),
        })
    });
    let producer = get(o, "producer").and_then(Value::as_object).and_then(|p| {
        let name = opt_str(p, "name", |s| is_short(s, SHORT_MAX));
        let version = opt_str(p, "version", |s| is_short(s, SHORT_MAX));
        (!name.is_empty() && !version.is_empty()).then_some(Producer { name, version })
    });
    let signing = get(o, "signing").and_then(Value::as_object).and_then(|s| {
        let scheme = opt_str(s, "scheme", |x| x == "ed25519");
        let key = opt_str(s, "key", |k| ngfxe_signing::PublicKey::parse(k).is_ok());
        (!scheme.is_empty() && !key.is_empty()).then_some(Signing { scheme, key })
    });
    let mut read = IndexRead {
        index: Index {
            schema: schema.to_owned(),
            name,
            description: opt_str(o, "description", |s| is_plain(s, INDEX_DESCRIPTION_MAX)),
            publisher,
            homepage: opt_str(o, "homepage", is_https),
            terms: opt_str(o, "terms", is_https),
            takedown: opt_str(o, "takedown", is_takedown),
            updated,
            sequence,
            producer,
            signing,
            parts: Vec::new(),
            entries: Vec::with_capacity(list.len()),
        },
        skipped: Vec::new(),
    };
    for (i, p) in parts_v.iter().enumerate() {
        match part_ref(p) {
            Ok(r) => read.index.parts.push(r),
            Err(why) => read.skipped.push(Skipped {
                at: format!("parts[{i}]"),
                why,
            }),
        }
    }
    let mut seen = BTreeSet::new();
    entries(list, "", &mut read, &mut seen);
    Ok(read)
}

/// Reads a part the index names into `read`: its entries after the index's, an id the index or an earlier part holds
/// skipped as listed twice.
///
/// # Errors
/// [`RegistryError::Part`]: its size or SHA-256 not the index's, not JSON, not a part, another major version, no list
/// of entries, or more entries than an index and its parts may hold together.
pub fn read_part(bytes: &[u8], part: &PartRef, read: &mut IndexRead) -> Result<(), RegistryError> {
    let bad = |why: String| RegistryError::Part(part.url.clone(), why);
    if bytes.len() as u64 != part.size {
        return Err(bad(format!(
            "it is {} bytes; the index says {}",
            bytes.len(),
            part.size
        )));
    }
    if sha256_hex(bytes).as_str() != part.sha256 {
        return Err(bad("its SHA-256 is not the index's".to_owned()));
    }
    let v: Value = serde_json::from_slice(bytes).map_err(|e| bad(format!("not JSON: {e}")))?;
    let o = v.as_object().ok_or_else(|| bad("it is not an object".to_owned()))?;
    let schema = get(o, "schema")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("it has no `schema`".to_owned()))?;
    match major_of(schema, PART_FAMILY).map_err(&bad)? {
        None => return Err(bad(format!("its schema is `{schema}`"))),
        Some(MAJOR) => {}
        Some(_) => return Err(bad(format!("it is `{schema}`; this ngfxe reads `{PART_SCHEMA}`"))),
    }
    let list = get(o, "entries")
        .ok_or_else(|| bad(missing("entries")))?
        .as_array()
        .ok_or_else(|| bad("the field `entries` is not a list".to_owned()))?;
    if read.index.entries.len() + list.len() > ENTRIES_MAX {
        return Err(bad(format!("more than {ENTRIES_MAX} entries with the index's")));
    }
    let mut seen: BTreeSet<String> = read.index.entries.iter().map(|e| e.id.clone()).collect();
    entries(list, &format!("{} ", part.url), read, &mut seen);
    Ok(())
}
