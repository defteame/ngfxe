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
//! A die laid by a procedure with a pair of its own is a `flash-image/2` ([`KIND_MEDIA`]): after its `image`, each
//! other medium it has as a gzip member of role `medium`, named as its file beside the die (`final.nand`), then its
//! stamp, and the lay procedure that made it in `data.procedure`. A major of its own, because a reader of /1 would judge
//! such an entry by its one pair and leave any other medium out. A publisher keeps these entries in a part of their own
//! ([`media_part`]), whose `kinds` name this kind alone: a reader that does not read it never asks for the part. A
//! frontend reads them only with the lays it runs ([`Reads::lays`]), and is as such a reader without them.
//!
//! Either kind may bring the translator's profile made for its die, a gzip member of role `profile` marked optional
//! ([`Profile`]). It is worth speed alone: one that is not as this format says is left out, and its entry read as
//! without it.
//!
//! A part the index names ([`add_part`]) is read when it may hold flash images. Its entries' relative paths resolve
//! against the part, so they are rewritten against the index, where the downloads resolve them.
//!
//! [`entry_of`] goes the other way: an image as a registry entry.

use std::fmt;

use ngfxe_registry::{Blob, Entry, File, Index, IndexRead, Kind, PartRef, Requires, is_http, version_of};
use serde_json::{Map, Value, json};

use crate::manifest::{self, GZIP, Image, Manifest, Medium, Profile, Remote};
use crate::offer::Lay;

/// The kind of a die of one medium.
pub const KIND: &str = "flash-image/1";
/// The kind of a die laid by a procedure with a pair of its own, with its other media where it has any.
pub const KIND_MEDIA: &str = "flash-image/2";
/// The kind's name.
pub const KIND_NAME: &str = "flash-image";
/// The notice a flash image carries: whose the firmware is.
pub const NOTICE: &str = "Nokia's firmware, offered for use with ngfxe.";
/// This ngfxe's version (the workspace's), which `requires.ngfxe` is judged against.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a frontend reads of a registry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reads<'a> {
    /// Its ngfxe version, which `requires.ngfxe` is judged against.
    pub version: &'a str,
    /// The lay procedures with a pair of their own whose dies it runs: with none it reads no [`KIND_MEDIA`].
    pub lays: &'a [Lay],
}

impl Reads<'_> {
    /// The images of one medium, at this ngfxe's version.
    pub const ONE: Reads<'static> = Reads {
        version: VERSION,
        lays: &[],
    };

    /// The kinds it reads.
    #[must_use]
    pub fn kinds(&self) -> &'static [&'static str] {
        if self.lays.is_empty() {
            &[KIND]
        } else {
            &[KIND, KIND_MEDIA]
        }
    }
}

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
    /// The parts still to read: those that may hold flash images `reads` reads.
    #[must_use]
    pub fn parts(&self, reads: Reads<'_>) -> Vec<PartRef> {
        self.index.as_ref().map_or_else(Vec::new, |i| {
            i.parts.iter().filter(|p| p.may_hold(reads.kinds())).cloned().collect()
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

/// Reads what a source published: a registry index, else a manifest. `reads` is what the reader takes of it.
///
/// # Errors
/// The index's or the manifest's refusal ([`ListingError`]).
pub fn read(bytes: &[u8], reads: Reads<'_>) -> Result<Listing, ListingError> {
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
    take(&mut l, &read.index.entries, reads);
    l.index = Some(read.index);
    Ok(l)
}

/// Each entry as an image, or a skip.
fn take(l: &mut Listing, entries: &[Entry], reads: Reads<'_>) {
    for e in entries {
        match flash_image(e, reads) {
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
pub fn add_part(l: &mut Listing, part: &PartRef, bytes: &[u8], reads: Reads<'_>) -> Result<(), String> {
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
    take(l, read.index.entries.get(from..).unwrap_or_default(), reads);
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

/// A [`KIND_MEDIA`] entry's other media (none or more) and its lay, or why not. Its files are its image, its other media
/// and its stamp, all of them needed; a file of a role this ngfxe does not know is left out where it is marked optional, and refuses
/// the entry where it is not, so one it needs is never left out unseen.
fn media_of(e: &Entry, d: &Map<String, Value>, lays: &[Lay]) -> Result<(Vec<Medium>, String), String> {
    for (i, f) in e.files.iter().enumerate() {
        let known = i == 0 || matches!(f.role.as_str(), "image" | "medium" | "stamp");
        if known && f.optional {
            return Err(format!(
                "its `{}` is marked optional: a die is never laid without it",
                f.role
            ));
        }
        if i > 0 && f.role == "image" {
            return Err("it has more than one `image`".to_owned());
        }
        if !known && !f.optional {
            return Err(format!(
                "it needs a file of role `{}`, which this ngfxe does not know",
                f.role
            ));
        }
    }
    let media = e
        .files_of("medium")
        .map(|f| {
            let image = f
                .unpacked
                .as_ref()
                .filter(|_| f.encoding == GZIP)
                .ok_or_else(|| format!("its medium `{}` is not one gzip member (`encoding` `gzip`)", f.name))?;
            Ok(Medium {
                name: f.name.clone(),
                image: image.clone(),
                file: remote(f, Some(GZIP.to_owned())),
            })
        })
        .collect::<Result<Vec<Medium>, String>>()?;
    let procedure = text(d, "procedure", true)?;
    if !lays.iter().any(|l| l.procedure == procedure) {
        return Err(format!("its lay `{procedure}` is none this ngfxe runs"));
    }
    Ok((media, procedure))
}

/// The translator's profile an entry brings: its one file of role `profile`, marked optional (a reader that does not
/// know the role leaves it out) and as [`Profile::check`] wants it. `None` for any other: the die is as good without.
fn profile_of(e: &Entry) -> Option<Profile> {
    let mut files = e.files_of("profile");
    let f = files.next().filter(|f| f.optional && f.encoding == GZIP)?;
    let profile = Profile {
        image: f.unpacked.clone()?,
        file: remote(f, Some(GZIP.to_owned())),
    };
    (files.next().is_none() && profile.check().is_ok()).then_some(profile)
}

/// An entry as an image, or why not.
///
/// # Errors
/// Why it is skipped.
pub fn flash_image(e: &Entry, reads: Reads<'_>) -> Result<Image, String> {
    let of_media = match e.kind() {
        Some(Kind {
            name: KIND_NAME,
            major: 1,
        }) => false,
        Some(Kind {
            name: KIND_NAME,
            major: 2,
        }) if !reads.lays.is_empty() => true,
        _ => return Err(format!("`{}` is a kind this ngfxe does not read", e.kind)),
    };
    if !e.requires.ngfxe.is_empty() && version_of(&e.requires.ngfxe) > version_of(reads.version) {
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
    let (media, procedure) = if of_media {
        media_of(e, &d, reads.lays)?
    } else {
        (Vec::new(), String::new())
    };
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
        media,
        procedure,
        profile: profile_of(e),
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

/// The part of a registry that holds its dies of a lay of its own (`entries`, all of them [`KIND_MEDIA`]): its
/// document, and how the index names it. It is named by its SHA-256, so a reader's cache never gives an older one, and
/// its `kinds` name this kind alone, so a reader that does not read it never asks for it. `None` for no entries: an
/// index without such an image is as it is without this kind.
#[must_use]
pub fn media_part(entries: &[Entry]) -> Option<(PartRef, String)> {
    if entries.is_empty() {
        return None;
    }
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    let doc = json!({"schema": ngfxe_registry::PART_SCHEMA, "entries": sorted});
    let mut text = serde_json::to_string_pretty(&doc).unwrap_or_default();
    text.push('\n');
    let sha256 = ngfxe_digest::sha256_hex(text.as_bytes()).to_string();
    let part = PartRef {
        url: format!("part-{sha256}.json"),
        size: text.len() as u64,
        sha256,
        kinds: vec![KIND_MEDIA.to_owned()],
        count: Some(sorted.len() as u64),
        ..PartRef::default()
    };
    Some((part, text))
}

/// An image as a registry entry, added at `added` (UTC) when the image does not say when it was made.
#[must_use]
pub fn entry_of(img: &Image, added: &str) -> Entry {
    let mut files = vec![file_of("image", &img.file, "application/gzip", Some(img.image.clone()))];
    files.extend(img.media.iter().map(|m| File {
        name: m.name.clone(),
        ..file_of("medium", &m.file, "application/gzip", Some(m.image.clone()))
    }));
    if let Some(s) = &img.stamp {
        files.push(file_of("stamp", s, "application/json", None));
    }
    files.extend(img.profile.iter().map(|p| File {
        optional: true,
        ..file_of("profile", &p.file, "application/gzip", Some(p.image.clone()))
    }));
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
        ("procedure", &img.procedure),
    ] {
        if !v.is_empty() {
            data[k] = json!(v);
        }
    }
    Entry {
        id: img.id.clone(),
        kind: if img.of_own_lay() { KIND_MEDIA } else { KIND }.to_owned(),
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
    use crate::manifest::tests::{image, profile, two_media};
    use crate::offer::This;

    fn example() -> &'static str {
        include_str!("../../../../../../schemas/examples/registry.json")
    }

    #[test]
    fn the_example_index_lists_nine_flash_images() {
        let l = read(example().as_bytes(), Reads::ONE).unwrap();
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
        let l = read(example().as_bytes(), Reads::ONE).unwrap();
        for img in &l.manifest.images {
            let e = entry_of(img, "2026-11-10T09:00:00Z");
            assert_eq!(flash_image(&e, Reads::ONE).as_ref(), Ok(img));
        }
        let mut idx = l.index.clone().unwrap();
        idx.entries = l.manifest.images.iter().map(|i| entry_of(i, "x")).collect();
        let again = read(idx.to_json().as_bytes(), Reads::ONE).unwrap();
        assert_eq!(again.manifest.images, l.manifest.images);
    }

    #[test]
    fn a_manifest_of_todays_format_reads_as_it_is() {
        let l = read(example().as_bytes(), Reads::ONE).unwrap();
        let text = l.manifest.to_json();
        let m = read(text.as_bytes(), Reads::ONE).unwrap();
        assert!(m.index.is_none());
        assert_eq!(m.manifest.images.len(), 9);
        assert!(
            read(b"{\"schema\": \"ngfxe.images/2\"}", Reads::ONE)
                .unwrap_err()
                .to_string()
                .contains("ngfxe.images/2")
        );
        assert!(
            read(b"{\"schema\": \"ngfxe.registry/2\"}", Reads::ONE)
                .unwrap_err()
                .to_string()
                .contains("ngfxe.registry/2")
        );
    }

    #[test]
    fn what_is_no_flash_image_this_ngfxe_reads_is_skipped_in_words() {
        let l = read(example().as_bytes(), Reads::ONE).unwrap();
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
        let r = read(idx.to_json().as_bytes(), Reads::ONE).unwrap();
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
        let l = read(example().as_bytes(), Reads::ONE).unwrap();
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
        let mut l = read(idx.to_json().as_bytes(), Reads::ONE).unwrap();
        assert!(l.manifest.images.is_empty());
        assert_eq!(l.parts(Reads::ONE), std::slice::from_ref(&pref));
        add_part(&mut l, &pref, part.as_bytes(), Reads::ONE).unwrap();
        assert_eq!(l.manifest.images.len(), 1);
        assert_eq!(l.manifest.images[0].file.url, format!("parts/{}", img.file.url));
        let mut wrong = pref.clone();
        wrong.size += 1;
        assert!(
            add_part(&mut l, &wrong, part.as_bytes(), Reads::ONE)
                .unwrap_err()
                .contains("the index says")
        );
        assert!(l.index.is_some(), "a refused part leaves the listing as it was");
    }

    fn lays() -> Vec<Lay> {
        vec![Lay {
            procedure: "test-lay".into(),
            by: This {
                factory: 3,
                machine_behaviour: 2,
            },
        }]
    }

    /// The example's index with a die of two media in its part; the part's document and the image.
    fn with_media() -> (Index, PartRef, String, Image) {
        let img = two_media("ab12-0200");
        let (part, text) = media_part(&[entry_of(&img, "2026-11-10T09:00:00Z")]).unwrap();
        let mut idx = read(example().as_bytes(), Reads::ONE).unwrap().index.unwrap();
        idx.parts = vec![part.clone()];
        (idx, part, text, img)
    }

    /// A reader without the lay (an ngfxe that does not run its machine, or one from before this kind) reads the index
    /// exactly as it does without the part: the same images, nothing asked for, nothing said. With it, the part's image
    /// joins them.
    #[test]
    fn a_die_of_two_media_is_read_only_where_its_lay_runs() {
        let (idx, part, text, img) = with_media();
        let plain = read(example().as_bytes(), Reads::ONE).unwrap();
        let mut one = read(idx.to_json().as_bytes(), Reads::ONE).unwrap();
        assert_eq!(one.manifest, plain.manifest);
        assert!(one.parts(Reads::ONE).is_empty() && one.skipped.is_empty());
        let lays = lays();
        let all = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        assert_eq!(one.parts(all), std::slice::from_ref(&part));
        add_part(&mut one, &part, text.as_bytes(), all).unwrap();
        assert_eq!(one.manifest.images.len(), plain.manifest.images.len() + 1);
        assert_eq!(one.manifest.find(&img.id), Some(&img), "as it was published");
        assert!(one.skipped.is_empty(), "{:?}", one.skipped);
        // the index holds the part's hash: one byte of the part changed (a medium's SHA-256, say) and it is refused
        let mut l = read(idx.to_json().as_bytes(), all).unwrap();
        let changed = text.replacen(&"e".repeat(64), &format!("f{}", "e".repeat(63)), 1);
        assert_ne!(changed, text);
        let e = add_part(&mut l, &part, changed.as_bytes(), all).unwrap_err();
        assert!(e.contains("its SHA-256 is not the index's"), "{e}");
    }

    /// Why a die of two media is a kind of its own: the same files as a `flash-image/1` read as a die of one medium.
    #[test]
    fn the_first_major_would_leave_the_other_medium_out() {
        let mut e = entry_of(&two_media("ab12-0200"), "2026-11-10T09:00:00Z");
        assert_eq!(e.kind, KIND_MEDIA);
        KIND.clone_into(&mut e.kind);
        assert!(flash_image(&e, Reads::ONE).unwrap().media.is_empty());
    }

    #[test]
    fn a_die_of_two_media_that_breaks_its_kind_is_skipped_in_words() {
        let lays = lays();
        let all = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        let why = |f: &dyn Fn(&mut Entry)| {
            let mut e = entry_of(&two_media("ab12-0200"), "2026-11-10T09:00:00Z");
            f(&mut e);
            flash_image(&e, all).unwrap_err()
        };
        assert_eq!(
            why(&|e| e.files[1].role = "later".into()),
            "it needs a file of role `later`, which this ngfxe does not know"
        );
        assert_eq!(
            why(&|e| e.files[1].role = "image".into()),
            "it has more than one `image`"
        );
        for (i, role) in ["image", "medium", "stamp"].into_iter().enumerate() {
            assert_eq!(
                why(&|e| e.files[i].optional = true),
                format!("its `{role}` is marked optional: a die is never laid without it")
            );
        }
        assert_eq!(
            why(&|e| (e.files[1].encoding, e.files[1].unpacked) = (String::new(), None)),
            "its medium `final.nand` is not one gzip member (`encoding` `gzip`)"
        );
        assert_eq!(
            why(&|e| e.files[1].name = "final.nor".into()),
            "medium `final.nor` is not a name beside the die (`final.nand`)"
        );
        assert_eq!(
            why(&|e| e.data["procedure"] = Value::Null),
            "missing field `data.procedure`"
        );
        assert_eq!(
            why(&|e| e.data["procedure"] = json!("other-lay")),
            "its lay `other-lay` is none this ngfxe runs"
        );
        assert_eq!(
            why(&|e| drop(e.files.pop())),
            "it has no stamp: a die of a lay of its own has one"
        );
        assert_eq!(media_part(&[]), None);
    }

    /// A die of one medium laid by a procedure with a pair of its own is the same kind: read with its lay where the lay
    /// runs, as it was published, and asked for by no reader without it. Its medium taken out of a die of two leaves
    /// such a die.
    #[test]
    fn a_die_of_a_lay_of_its_own_is_read_only_where_its_lay_runs() {
        let mut own = two_media("ab12-0200");
        own.media.clear();
        let e = entry_of(&own, "2026-11-10T09:00:00Z");
        assert_eq!(e.kind, KIND_MEDIA);
        let lays = lays();
        let all = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        assert_eq!(flash_image(&e, all), Ok(own.clone()));
        let mut two = entry_of(&two_media("ab12-0200"), "2026-11-10T09:00:00Z");
        two.files.remove(1);
        assert_eq!(flash_image(&two, all), Ok(own.clone()));
        let (part, text) = media_part(std::slice::from_ref(&e)).unwrap();
        let mut idx = read(example().as_bytes(), Reads::ONE).unwrap().index.unwrap();
        idx.parts = vec![part.clone()];
        let one = read(idx.to_json().as_bytes(), Reads::ONE).unwrap();
        assert!(one.parts(Reads::ONE).is_empty() && one.skipped.is_empty());
        let mut l = read(idx.to_json().as_bytes(), all).unwrap();
        add_part(&mut l, &part, text.as_bytes(), all).unwrap();
        assert_eq!(l.manifest.find(&own.id), Some(&own));
    }

    /// A die's translator profile is read as it was published, with a die of one medium and with one of a lay of its own.
    /// One that is not as the format says (its mark, its size, its encoding, its hash, a second one) is left out and the
    /// die is read as without it; only one that says it is needed refuses the entry, as every ngfxe that does not know
    /// the role does.
    #[test]
    fn a_profile_is_read_or_left_out_and_never_costs_the_image() {
        let lays = lays();
        let all = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        for plain in [image("ab12-0100"), two_media("ab12-0200")] {
            let mut img = plain.clone();
            img.profile = Some(profile(&img.id));
            let e = entry_of(&img, "2026-11-10T09:00:00Z");
            let last = e.files.len() - 1;
            assert_eq!((e.files[last].role.as_str(), e.files[last].optional), ("profile", true));
            assert_eq!(flash_image(&e, all), Ok(img.clone()));
            let left_out: [&dyn Fn(&mut Entry); 7] = [
                &|e| e.files[last].role = "later".into(),
                &|e| e.files[last].unpacked = None,
                &|e| e.files[last].encoding = String::new(),
                &|e| e.files[last].size = manifest::FILE_MAX + 1,
                &|e| e.files[last].unpacked.as_mut().unwrap().size = manifest::PROFILE_MAX + 1,
                &|e| e.files[last].sha256 = "x".into(),
                &|e| e.files.push(e.files[last].clone()),
            ];
            for (i, f) in left_out.iter().enumerate() {
                let mut e = e.clone();
                f(&mut e);
                assert_eq!(flash_image(&e, all), Ok(plain.clone()), "{} {i}", plain.id);
            }
        }
        let mut e = entry_of(&two_media("ab12-0200"), "2026-11-10T09:00:00Z");
        e.files.push(File {
            role: "profile".into(),
            ..File::default()
        });
        assert_eq!(
            flash_image(&e, all).unwrap_err(),
            "it needs a file of role `profile`, which this ngfxe does not know"
        );
    }

    /// A file of a role this ngfxe does not know: marked optional, it is left out and the image is the one the entry is
    /// without it (the same files to fetch, the same checks); not marked, or marked `false`, the entry is refused by its
    /// role. A publisher that keeps the entry keeps the mark.
    #[test]
    fn a_file_it_does_not_know_is_left_out_only_where_it_is_optional() {
        let lays = lays();
        let all = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        let img = two_media("ab12-0200");
        let mut e = entry_of(&img, "2026-11-10T09:00:00Z");
        e.files.push(File {
            role: "state".into(),
            path: "ab12-0200.state.gz".into(),
            size: 1 << 20,
            sha256: "9".repeat(64),
            media: "application/gzip".into(),
            optional: true,
            ..File::default()
        });
        assert_eq!(flash_image(&e, all).unwrap(), img);
        // between the others too
        e.files.swap(1, 3);
        assert_eq!(flash_image(&e, all).unwrap(), img);
        e.files.swap(1, 3);
        let (part, text) = media_part(std::slice::from_ref(&e)).unwrap();
        let mut idx = read(example().as_bytes(), Reads::ONE).unwrap().index.unwrap();
        idx.parts = vec![part.clone()];
        let mut back = read(idx.to_json().as_bytes(), all).unwrap();
        add_part(&mut back, &part, text.as_bytes(), all).unwrap();
        assert_eq!(back.manifest.find(&img.id), Some(&img));
        let kept = back.index.as_ref().unwrap().entries.iter().find(|x| x.id == img.id);
        assert!(kept.is_some_and(|x| x.files[3].optional), "the mark is kept");
        e.files[3].optional = false;
        assert_eq!(
            flash_image(&e, all).unwrap_err(),
            "it needs a file of role `state`, which this ngfxe does not know"
        );
        // a die of one medium: as every reader of it has, unknown files ignored and the mark not read
        let mut one = e.clone();
        KIND.clone_into(&mut one.kind);
        assert!(flash_image(&one, Reads::ONE).is_ok());
    }
}
