// SPDX-License-Identifier: MPL-2.0

//! What a source offers: a registry index (`ngfxe.registry/1`, `ngfxe-registry`) with its `flash-image/1` entries read
//! as images, or an `ngfxe.images/1` manifest as it is. Either way the offer and the downloads see one [`Manifest`]; an
//! index also brings the registry's own facts and what it skipped.
//!
//! A flash image ([`flash_image`]) is a `flash-image/1` entry whose first file is the die as one gzip member (role
//! `image`; its `unpacked` size and SHA-256 are the die's), with at most one factory stamp (role `stamp`) and `data`
//! holding the manifest's facts by name (`product`, `model`, `firmware`, `firmware_date`, `build`, `board`,
//! `board_title`, `hwid`, `factory`, `machine_behaviour`, `made`). The first line of its description is the notes. The
//! image must then pass the manifest's checks ([`Image::check`]). Another kind, a newer major of this one, or an entry
//! that needs a newer ngfxe (`requires.ngfxe`) is skipped with its reason.
//!
//! A part the index names ([`add_part`]) is read when it may hold flash images. Its entries' relative paths resolve
//! against the part, so they are rewritten against the index, where the downloads resolve them.
//!
//! [`entry_of`] goes the other way: an image as a registry entry.

use std::fmt;

use ngfxe_registry::{Blob, Entry, File, Index, IndexRead, Kind, PartRef, Requires, is_http, version_of};
use serde_json::{Map, Value, json};

use crate::manifest::{self, GZIP, Image, Manifest, Remote};

/// The kind this crate reads and writes.
pub const KIND: &str = "flash-image/1";
/// The kind's name.
pub const KIND_NAME: &str = "flash-image";
/// The notice a flash image carries: whose the firmware is.
pub const NOTICE: &str = "Nokia's firmware, offered for use with ngfxe.";
/// This ngfxe's version (the workspace's), which `requires.ngfxe` is judged against.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a source offers: its flash images, and its index when it is a registry.
#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    /// Its flash images.
    pub manifest: Manifest,
    /// The registry index, when the source is one: its facts, its parts and its entries of every kind.
    pub index: Option<Index>,
    /// What was skipped (`id: why`).
    pub skipped: Vec<String>,
}

impl Listing {
    /// The parts still to read: those that may hold flash images.
    #[must_use]
    pub fn parts(&self) -> Vec<PartRef> {
        self.index.as_ref().map_or_else(Vec::new, |i| {
            i.parts.iter().filter(|p| p.may_hold(&[KIND])).cloned().collect()
        })
    }

    /// The registry's name, or empty for a manifest.
    #[must_use]
    pub fn name(&self) -> &str {
        self.index.as_ref().map_or("", |i| i.name.as_str())
    }
}

/// Why a source's listing was not read: the manifest's or the registry index's refusal, shown by its own `Display`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListingError {
    /// The manifest's.
    Manifest(manifest::ManifestError),
    /// The registry index's.
    Registry(ngfxe_registry::RegistryError),
}

impl fmt::Display for ListingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ListingError::Manifest(e) => write!(f, "{e}"),
            ListingError::Registry(e) => write!(f, "{e}"),
        }
    }
}

impl core::error::Error for ListingError {}

impl ListingError {
    /// Whether the text is not JSON at all.
    #[must_use]
    pub fn not_json(&self) -> bool {
        matches!(
            self,
            ListingError::Manifest(manifest::ManifestError::NotJson(_))
                | ListingError::Registry(ngfxe_registry::RegistryError::NotJson(_))
        )
    }
}

/// Reads what a source published: a registry index, else a manifest. `version` is the reader's ngfxe version.
///
/// # Errors
/// The index's or the manifest's refusal ([`ListingError`]).
pub fn read(bytes: &[u8], version: &str) -> Result<Listing, ListingError> {
    let schema = serde_json::from_slice::<Value>(bytes)
        .ok()
        .and_then(|v| ngfxe_registry::schema_of(&v).map(str::to_owned));
    if !schema.as_deref().is_some_and(ngfxe_registry::is_registry_schema) {
        return Manifest::read(bytes)
            .map(|manifest| Listing {
                manifest,
                index: None,
                skipped: Vec::new(),
            })
            .map_err(ListingError::Manifest);
    }
    let read = Index::read(bytes).map_err(ListingError::Registry)?;
    let producer = read.index.producer.clone().unwrap_or_default();
    let mut l = Listing {
        manifest: Manifest::new(&read.index.updated, producer),
        index: None,
        skipped: read.skipped.iter().map(ToString::to_string).collect(),
    };
    take(&mut l, &read.index.entries, version);
    l.index = Some(read.index);
    Ok(l)
}

/// Each entry as an image, or a skip.
fn take(l: &mut Listing, entries: &[Entry], version: &str) {
    for e in entries {
        match flash_image(e, version) {
            Ok(img) => l.manifest.images.push(img),
            Err(why) => l.skipped.push(format!("{}: {why}", e.id)),
        }
    }
}

/// The folder a URL is in, with its `/`: a part's entries resolve their relative paths against it.
fn folder_of(url: &str) -> String {
    let host_at = if is_http(url) {
        url.find("://").map_or(0, |i| i + 3)
    } else {
        0
    };
    match url.get(host_at..).and_then(|r| r.rfind('/')) {
        Some(i) => url.get(..host_at + i + 1).unwrap_or_default().to_owned(),
        None if host_at > 0 => format!("{url}/"),
        None => String::new(),
    }
}

/// Reads a part the index names (`bytes` as they came) into the listing: its flash images after the index's, its
/// skips added.
///
/// # Errors
/// The part's refusal; the listing is left as it was.
pub fn add_part(l: &mut Listing, part: &PartRef, bytes: &[u8], version: &str) -> Result<(), String> {
    let Some(index) = l.index.take() else {
        return Err("a manifest has no parts".to_owned());
    };
    let from = index.entries.len();
    let mut read = IndexRead {
        index,
        skipped: Vec::new(),
    };
    let done = ngfxe_registry::read_part(bytes, part, &mut read);
    if let Err(e) = done {
        l.index = Some(read.index);
        return Err(e.to_string());
    }
    let base = folder_of(&part.url);
    for e in read.index.entries.iter_mut().skip(from) {
        for f in e.files.iter_mut().chain(e.previews.iter_mut()) {
            if !f.path.is_empty() {
                f.path = format!("{base}{}", f.path);
            }
            for u in &mut f.urls {
                if !is_http(u) {
                    *u = format!("{base}{u}");
                }
            }
        }
    }
    l.skipped.extend(read.skipped.iter().map(ToString::to_string));
    take(l, read.index.entries.get(from..).unwrap_or_default(), version);
    l.index = Some(read.index);
    Ok(())
}

/// A `data` field that is a string, or why not.
fn text(d: &Map<String, Value>, name: &str, required: bool) -> Result<String, String> {
    match d.get(name).filter(|v| !v.is_null()) {
        None if required => Err(format!("missing field `data.{name}`")),
        None => Ok(String::new()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(format!("the field `data.{name}` is not text")),
    }
}

/// A `data` field that is a whole number from 0 to 2^32 − 1, or why not.
fn number(d: &Map<String, Value>, name: &str) -> Result<u32, String> {
    let v = d
        .get(name)
        .filter(|v| !v.is_null())
        .ok_or_else(|| format!("missing field `data.{name}`"))?;
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| format!("the field `data.{name}` is not a whole number"))
}

/// A file as the manifest's [`Remote`]: its first place, the rest its mirrors.
fn remote(f: &File, encoding: Option<String>) -> Remote {
    let places = f.places();
    Remote {
        url: places.first().copied().unwrap_or_default().to_owned(),
        encoding,
        size: f.size,
        sha256: f.sha256.clone(),
        mirrors: places.iter().skip(1).map(|p| (*p).to_owned()).collect(),
    }
}

/// An entry as an image, or why not.
///
/// # Errors
/// Why it is skipped.
pub fn flash_image(e: &Entry, version: &str) -> Result<Image, String> {
    match e.kind() {
        Some(Kind {
            name: KIND_NAME,
            major: 1,
        }) => {}
        _ => return Err(format!("`{}` is a kind this ngfxe does not read", e.kind)),
    }
    if !e.requires.ngfxe.is_empty() && version_of(&e.requires.ngfxe) > version_of(version) {
        return Err(format!("needs ngfxe {} or later", e.requires.ngfxe));
    }
    let image = e
        .files
        .first()
        .filter(|f| f.role == "image")
        .ok_or_else(|| "its first file is not its `image`".to_owned())?;
    let Some(die) = image.unpacked.as_ref().filter(|_| image.encoding == GZIP) else {
        return Err("its `image` is not one gzip member (`encoding` `gzip`)".to_owned());
    };
    let mut stamps = e.files_of("stamp");
    let stamp = stamps.next();
    if stamps.next().is_some() {
        return Err("it has more than one `stamp`".to_owned());
    }
    if stamp.is_some_and(|s| !s.encoding.is_empty()) {
        return Err("its `stamp` is encoded: a stamp is served as it is".to_owned());
    }
    let d = e.data.as_object().cloned().unwrap_or_default();
    let product = text(&d, "product", true)?;
    if e.requires.products.is_empty() {
        return Err("its `requires.products` names no product".to_owned());
    }
    let hwid = match d.get("hwid") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err("the field `data.hwid` is not text".to_owned()),
    };
    let img = Image {
        id: e.id.clone(),
        build: text(&d, "build", true)?,
        product,
        model: text(&d, "model", true)?,
        firmware: text(&d, "firmware", true)?,
        firmware_date: text(&d, "firmware_date", false)?,
        board: text(&d, "board", true)?,
        board_title: text(&d, "board_title", false)?,
        hwid,
        factory: number(&d, "factory")?,
        machine_behaviour: number(&d, "machine_behaviour")?,
        made: text(&d, "made", false)?,
        image: die.clone(),
        file: remote(image, Some(GZIP.to_owned())),
        stamp: stamp.map(|s| remote(s, None)),
        notes: e
            .description
            .lines()
            .next()
            .filter(|l| manifest::is_notes(l))
            .unwrap_or_default()
            .to_owned(),
    };
    img.check()?;
    Ok(img)
}

/// A file of an entry from a manifest's [`Remote`]: a relative reference its `path`, an absolute one its first URL.
fn file_of(role: &str, r: &Remote, media: &str, unpacked: Option<Blob>) -> File {
    let (path, mut urls) = if is_http(&r.url) {
        (String::new(), vec![r.url.clone()])
    } else {
        (r.url.clone(), Vec::new())
    };
    urls.extend(r.mirrors.iter().cloned());
    File {
        role: role.to_owned(),
        path,
        urls,
        size: r.size,
        sha256: r.sha256.clone(),
        media: media.to_owned(),
        encoding: if unpacked.is_some() {
            GZIP.to_owned()
        } else {
            String::new()
        },
        unpacked,
        ..File::default()
    }
}

/// An image as a registry entry, added at `added` (UTC) when the image does not say when it was made.
#[must_use]
pub fn entry_of(img: &Image, added: &str) -> Entry {
    let mut files = vec![file_of("image", &img.file, "application/gzip", Some(img.image.clone()))];
    if let Some(s) = &img.stamp {
        files.push(file_of("stamp", s, "application/json", None));
    }
    let mut data = json!({
        "board": img.board,
        "build": img.build,
        "factory": img.factory,
        "firmware": img.firmware,
        "hwid": img.hwid,
        "machine_behaviour": img.machine_behaviour,
        "model": img.model,
        "product": img.product,
    });
    for (k, v) in [
        ("board_title", &img.board_title),
        ("firmware_date", &img.firmware_date),
        ("made", &img.made),
    ] {
        if !v.is_empty() {
            data[k] = json!(v);
        }
    }
    Entry {
        id: img.id.clone(),
        kind: KIND.to_owned(),
        title: format!("{} ({}), V {}", img.model, img.product, img.firmware),
        version: img.firmware.clone(),
        description: img.notes.clone(),
        files,
        previews: Vec::new(),
        licence: "NOASSERTION".to_owned(),
        notice: NOTICE.to_owned(),
        added: if ngfxe_registry::is_time(&img.made) {
            img.made.clone()
        } else {
            added.to_owned()
        },
        updated: String::new(),
        tags: Vec::new(),
        categories: Vec::new(),
        requires: Requires {
            ngfxe: String::new(),
            products: vec![img.product.clone()],
        },
        links: Vec::new(),
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> &'static str {
        include_str!("../../../../../../schemas/examples/registry.json")
    }

    #[test]
    fn the_example_index_lists_nine_flash_images() {
        let l = read(example().as_bytes(), VERSION).unwrap();
        assert!(l.skipped.is_empty(), "{:?}", l.skipped);
        assert_eq!(l.manifest.images.len(), 9);
        assert_eq!(l.name(), "ngfxe");
        // an image as its entry's data says it (the example's first entry)
        let ex: Value = serde_json::from_str(example()).unwrap();
        let entry = &ex["entries"][0];
        let img = l.manifest.find(entry["id"].as_str().unwrap()).unwrap();
        let data = &entry["data"];
        assert_eq!(
            (img.product.as_str(), img.firmware.as_str(), img.board.as_str()),
            (
                data["product"].as_str().unwrap(),
                data["firmware"].as_str().unwrap(),
                data["board"].as_str().unwrap()
            )
        );
        assert!(img.file.url.starts_with("files/") && img.file.url.ends_with(".nor.gz"));
        assert_eq!(img.file.encoding.as_deref(), Some(GZIP));
        assert!(img.stamp.is_some());
        assert!(l.manifest.check().is_ok());
    }

    #[test]
    fn an_image_written_as_an_entry_reads_back_as_itself() {
        let l = read(example().as_bytes(), VERSION).unwrap();
        for img in &l.manifest.images {
            let e = entry_of(img, "2026-11-10T09:00:00Z");
            assert_eq!(flash_image(&e, VERSION).as_ref(), Ok(img));
        }
        let mut idx = l.index.clone().unwrap();
        idx.entries = l.manifest.images.iter().map(|i| entry_of(i, "x")).collect();
        let again = read(idx.to_json().as_bytes(), VERSION).unwrap();
        assert_eq!(again.manifest.images, l.manifest.images);
    }

    #[test]
    fn a_manifest_of_todays_format_reads_as_it_is() {
        let l = read(example().as_bytes(), VERSION).unwrap();
        let text = l.manifest.to_json();
        let m = read(text.as_bytes(), VERSION).unwrap();
        assert!(m.index.is_none());
        assert_eq!(m.manifest.images.len(), 9);
        assert!(
            read(b"{\"schema\": \"ngfxe.images/2\"}", VERSION)
                .unwrap_err()
                .to_string()
                .contains("ngfxe.images/2")
        );
        assert!(
            read(b"{\"schema\": \"ngfxe.registry/2\"}", VERSION)
                .unwrap_err()
                .to_string()
                .contains("ngfxe.registry/2")
        );
    }

    #[test]
    fn what_is_no_flash_image_this_ngfxe_reads_is_skipped_in_words() {
        let l = read(example().as_bytes(), VERSION).unwrap();
        let base = entry_of(&l.manifest.images[0], "2026-11-10T09:00:00Z");
        let mut idx = l.index.unwrap();
        let mut newer = base.clone();
        newer.id = "newer".into();
        newer.kind = "flash-image/2".into();
        let mut tune = base.clone();
        tune.id = "tune".into();
        tune.kind = "ringtone/1".into();
        let mut needs = base.clone();
        needs.id = "needs".into();
        needs.requires.ngfxe = "99.0.0".into();
        let mut two_stamps = base.clone();
        two_stamps.id = "two-stamps".into();
        let s = two_stamps.files[1].clone();
        two_stamps.files.push(s);
        let mut no_product = base.clone();
        no_product.id = "no-product".into();
        no_product.data.as_object_mut().unwrap().remove("product");
        let mut bad_build = base.clone();
        bad_build.id = "bad-build".into();
        bad_build.data["build"] = json!("a b");
        idx.entries = vec![newer, tune, needs, two_stamps, no_product, bad_build];
        let r = read(idx.to_json().as_bytes(), VERSION).unwrap();
        assert!(r.manifest.images.is_empty());
        assert_eq!(
            r.skipped,
            [
                "bad-build: build `a b` is not a safe name",
                "needs: needs ngfxe 99.0.0 or later",
                "newer: `flash-image/2` is a kind this ngfxe does not read",
                "no-product: missing field `data.product`",
                "tune: `ringtone/1` is a kind this ngfxe does not read",
                "two-stamps: it has more than one `stamp`",
            ]
        );
    }

    #[test]
    fn a_parts_entries_resolve_against_the_part() {
        assert_eq!(folder_of("parts/a.json"), "parts/");
        assert_eq!(folder_of("a.json"), "");
        assert_eq!(folder_of("https://h.example/r/p.json"), "https://h.example/r/");
        assert_eq!(folder_of("https://h.example"), "https://h.example/");
        let l = read(example().as_bytes(), VERSION).unwrap();
        let img = &l.manifest.images[0];
        let part = format!(
            "{{\"schema\": \"ngfxe.registry.part/1\", \"entries\": [{}]}}",
            serde_json::to_string(&entry_of(img, "2026-11-10T09:00:00Z")).unwrap()
        );
        let mut idx = l.index.clone().unwrap();
        idx.entries.clear();
        let pref = PartRef {
            url: "parts/flash.json".into(),
            size: part.len() as u64,
            sha256: ngfxe_digest::sha256_hex(part.as_bytes()).to_string(),
            kinds: vec![KIND.into()],
            ..PartRef::default()
        };
        idx.parts = vec![pref.clone()];
        let mut l = read(idx.to_json().as_bytes(), VERSION).unwrap();
        assert!(l.manifest.images.is_empty());
        assert_eq!(l.parts(), std::slice::from_ref(&pref));
        add_part(&mut l, &pref, part.as_bytes(), VERSION).unwrap();
        assert_eq!(l.manifest.images.len(), 1);
        assert_eq!(l.manifest.images[0].file.url, format!("parts/{}", img.file.url));
        let mut wrong = pref.clone();
        wrong.size += 1;
        assert!(
            add_part(&mut l, &wrong, part.as_bytes(), VERSION)
                .unwrap_err()
                .contains("the index says")
        );
        assert!(l.index.is_some(), "a refused part leaves the listing as it was");
    }
}
