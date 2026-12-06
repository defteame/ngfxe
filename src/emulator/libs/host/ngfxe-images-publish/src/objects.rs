// SPDX-License-Identifier: MPL-2.0

//! Dies published to an object store (`docs/formats/images-manifest.md#the-object-store`). The public files' bucket
//! (`ngfxe-files` at `files.ngfxe.com`) holds each file content-addressed and immutable:
//!
//! ```text
//! files/<sha256>.nor.gz       a die's gzip member, named by its own SHA-256
//! files/<sha256>.stamp.json   the factory's stamp of it, likewise
//! ```
//!
//! No file has a `Content-Encoding`: a member is `application/gzip`, cached a year ([`IMMUTABLE`]). The private index
//! holds an entry per image, `<id>.json`, naming those keys.
//!
//! An image's files are written first and its index entry last, so an entry never names a missing file. A key already
//! taken must hold the local file's bytes (by its `x-amz-meta-sha256`, else its `ETag`, a single `PUT`'s MD5), or the
//! publish fails naming it (a squatted key); an index entry already there must name the same die. Each `PUT` (with
//! `If-None-Match: *`) follows a `HeadObject`: a store may answer `412` before reading the body and close the
//! connection under a large one. `If-None-Match` still guards a race, and a `PUT` cut short is checked by another
//! `HeadObject`. Nothing here writes an offer: the deploy builds one from the index entries.
//!
//! A machine without the key (a build server) uploads its published folder through presigned [`Links`] to a private
//! staging prefix ([`upload`]). A machine with the key reads it back ([`Folder`], [`staged`], [`load`]), checks every
//! byte as a client does, and publishes it here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ngfxe_digest::{Hex, md5};
use serde::{Deserialize, Serialize};

use crate::s3::{Bucket, Put, Wrote, put_presigned};
use ngfxe_images::manifest::{self, FILE_MAX, Image, MANIFEST_MAX, MANIFEST_NAME, Manifest, Remote, STAMP_MAX};
use ngfxe_images::verify;

/// The `Cache-Control` of a member and a stamp.
pub const IMMUTABLE: &str = "public, max-age=31536000, immutable";

/// The key of a die's gzip member whose SHA-256 is `sha256`.
#[must_use]
pub fn member_key(sha256: &str) -> String {
    format!("files/{sha256}.nor.gz")
}

/// The key of a factory stamp whose SHA-256 is `sha256`.
#[must_use]
pub fn stamp_key(sha256: &str) -> String {
    format!("files/{sha256}.stamp.json")
}

/// The key of image `id`'s index entry, under the index's prefix.
#[must_use]
pub fn index_key(id: &str) -> String {
    format!("{id}.json")
}

/// What became of one object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Written.
    Written,
    /// There already, with these bytes.
    Same,
    /// Not there: a dry run would write it.
    Wanted,
}

/// What a publish did to an image's objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    /// The image's id.
    pub id: String,
    /// Its member's key and fate.
    pub member: (String, Fate),
    /// Its stamp's, if it has one.
    pub stamp: Option<(String, Fate)>,
    /// Its index entry's.
    pub index: (String, Fate),
}

/// The index entry of `img`: the image as an offer lists it, its files named by their keys.
#[must_use]
pub fn indexed(img: &Image) -> Image {
    let mut e = img.clone();
    e.file = Remote {
        url: member_key(&img.file.sha256),
        ..img.file.clone()
    };
    e.stamp = img.stamp.as_ref().map(|s| Remote {
        url: stamp_key(&s.sha256),
        ..s.clone()
    });
    e
}

/// Writes one immutable file, or checks an object already at `key` against `bytes`; `dry_run` only looks.
fn file(files: &Bucket, key: &str, bytes: &[u8], content_type: &str, dry_run: bool) -> Result<Fate, String> {
    let sha = ngfxe_digest::sha256_hex(bytes).to_string();
    let same = |files: &Bucket| -> Result<Fate, String> {
        let h = files.head(key).map_err(|e| e.to_string())?;
        let Some(h) = h else {
            return Err(format!("{key}: the store reported it as present, then had none"));
        };
        let ok = match &h.sha256 {
            Some(s) => *s == sha,
            None => h.etag == Hex(&md5(bytes)).to_string(),
        };
        if ok && h.size == bytes.len() as u64 {
            Ok(Fate::Same)
        } else {
            Err(format!(
                "{key}: the store holds other bytes at this key (a squatted key): {} bytes, SHA-256 {}, where this \
                 file is {} bytes, SHA-256 {sha} -- nothing more is written for this image",
                h.size,
                h.sha256.as_deref().unwrap_or("unknown"),
                bytes.len()
            ))
        }
    };
    if files.head(key).map_err(|e| e.to_string())?.is_some() {
        return same(files);
    }
    if dry_run {
        return Ok(Fate::Wanted);
    }
    let how = Put {
        content_type,
        cache_control: Some(IMMUTABLE),
        if_absent: true,
    };
    match files.put(key, bytes, how) {
        Ok(Wrote::Written) => Ok(Fate::Written),
        Ok(Wrote::Exists) => same(files),
        // another writer got there first and the store closed the connection mid-body: look again
        Err(e) if e.status == 0 && matches!(files.head(key), Ok(Some(_))) => same(files),
        Err(e) => Err(e.to_string()),
    }
}

/// Publishes one image: `gz` (its member, from [`crate::publish::entry`]) and `stamp` into `files`, then its index
/// entry into `index`. `dry_run` reports what it would write and writes nothing.
///
/// # Errors
///
/// A store refused or did not answer; a key holds other bytes (a squatted key); the index names another die for this
/// image's id.
pub fn publish(
    files: &Bucket,
    index: &Bucket,
    img: &Image,
    gz: &[u8],
    stamp: Option<&[u8]>,
    dry_run: bool,
) -> Result<Published, String> {
    if ngfxe_digest::sha256_hex(gz).to_string() != img.file.sha256 {
        return Err(format!("{}: its member is not the one its entry names", img.id));
    }
    let entry = indexed(img);
    let member = (
        entry.file.url.clone(),
        file(files, &entry.file.url, gz, "application/gzip", dry_run)?,
    );
    let stamp = match (stamp, &entry.stamp) {
        (Some(bytes), Some(r)) => Some((r.url.clone(), file(files, &r.url, bytes, "application/json", dry_run)?)),
        _ => None,
    };
    let key = index_key(&img.id);
    let json = serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?;
    let at = format!("{}/{key}", index.name());
    let same_die = |index: &Bucket| -> Result<Fate, String> {
        let old = index.get(&key).map_err(|e| e.to_string())?;
        let old: Image = match old.as_deref().map(serde_json::from_slice) {
            Some(Ok(i)) => i,
            Some(Err(e)) => return Err(format!("{at}: not an image's entry: {e}")),
            None => return Err(format!("{at}: the store reported it as present, then had none")),
        };
        if old.file.sha256 == entry.file.sha256 && old.image.sha256 == entry.image.sha256 {
            Ok(Fate::Same)
        } else {
            Err(format!(
                "{at}: the index names another die for {} (its member {}, this one's {}) -- an image id is one die",
                img.id, old.file.sha256, entry.file.sha256
            ))
        }
    };
    let index_fate = if index.head(&key).map_err(|e| e.to_string())?.is_some() {
        same_die(index)?
    } else if dry_run {
        Fate::Wanted
    } else {
        let how = Put {
            content_type: "application/json",
            cache_control: None,
            if_absent: true,
        };
        match index.put(&key, &json, how).map_err(|e| e.to_string())? {
            Wrote::Written => Fate::Written,
            Wrote::Exists => same_die(index)?,
        }
    };
    Ok(Published {
        id: img.id.clone(),
        member,
        stamp,
        index: (key, index_fate),
    })
}

/// The files' bucket's CORS: any origin reads, with a `Range`, and sees the headers a resumed download needs. `*` is
/// valid because the core sends no credentials across origins.
#[cfg(feature = "stand-in")]
pub const FILES_CORS: &str = "<CORSConfiguration><CORSRule><AllowedOrigin>*</AllowedOrigin>\
<AllowedMethod>GET</AllowedMethod><AllowedMethod>HEAD</AllowedMethod><AllowedHeader>range</AllowedHeader>\
<ExposeHeader>Content-Range</ExposeHeader><ExposeHeader>ETag</ExposeHeader><ExposeHeader>Content-Length</ExposeHeader>\
<MaxAgeSeconds>86400</MaxAgeSeconds></CORSRule></CORSConfiguration>";

/// The files' bucket's policy: anyone reads a key under `files/`, `offer-` (an offer's copies), `catalogue-` (older
/// copies of an offer) and `manifest` (the pointers). Nothing lists the bucket, and nothing else is public.
#[cfg(feature = "stand-in")]
#[must_use]
pub fn files_policy(files: &Bucket) -> String {
    let at = |k: &str| format!("\"arn:aws:s3:::{}/{}{k}\"", files.name(), files.prefix());
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\"*\",\
         \"Action\":[\"s3:GetObject\"],\"Resource\":[{},{},{},{}]}}]}}",
        at("files/*"),
        at("offer-*"),
        at("catalogue-*"),
        at("manifest*")
    )
}

/// A local stand-in made like the hosted buckets: `files` (public as [`files_policy`] says, [`FILES_CORS`]) and
/// `index` (private), each made if missing.
///
/// # Errors
///
/// The store refused, or did not answer.
#[cfg(feature = "stand-in")]
pub fn stand_in(files: &Bucket, index: &Bucket) -> Result<(), String> {
    files.create().map_err(|e| e.to_string())?;
    if index.name() != files.name() {
        index.create().map_err(|e| e.to_string())?;
    }
    files
        .configure("cors", FILES_CORS.as_bytes(), "application/xml")
        .map_err(|e| e.to_string())?;
    files
        .configure("policy", files_policy(files).as_bytes(), "application/json")
        .map_err(|e| e.to_string())
}

/// The schema of a set of presigned links.
pub const LINKS_SCHEMA: &str = "ngfxe.links/1";

/// The longest a presigned link lasts: Signature Version 4's week.
pub const LINK_MAX: u32 = 604_800;

/// Presigned links (`ngfxe.links/1`): one per file of a published folder, each for `method` until `until`. A link is
/// a bearer credential until then: give it only to the machine that uses it, and never log it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Links {
    /// [`LINKS_SCHEMA`].
    pub schema: String,
    /// `PUT` or `GET`.
    pub method: String,
    /// When they stop working, `YYYY-MM-DDTHH:MM:SSZ`.
    pub until: String,
    /// The links, by file name.
    pub links: BTreeMap<String, String>,
}

impl Links {
    /// Links for `names` in `at` (each a plain file name), `method` for `expires` seconds from `unix`.
    ///
    /// # Errors
    ///
    /// Not `PUT` or `GET`; a name that is not a plain file name; `expires` past [`LINK_MAX`].
    pub fn new(at: &Bucket, method: &str, names: &[String], unix: u64, expires: u32) -> Result<Links, String> {
        if !matches!(method, "PUT" | "GET") {
            return Err(format!("{method}: a link is for PUT or GET"));
        }
        if expires == 0 || expires > LINK_MAX {
            return Err(format!("{expires} s: a link lasts 1 s to a week ({LINK_MAX} s)"));
        }
        let mut links = BTreeMap::new();
        for n in names {
            if !manifest::is_safe_name(n) {
                return Err(format!("{n}: not a plain file name"));
            }
            links.insert(n.clone(), at.presigned(method, n, expires));
        }
        Ok(Links {
            schema: LINKS_SCHEMA.to_owned(),
            method: method.to_owned(),
            until: ngfxe_host::clock::Utc(unix.saturating_add(u64::from(expires))).to_string(),
            links,
        })
    }

    /// Reads a set of links, its schema checked.
    ///
    /// # Errors
    ///
    /// Not JSON of this schema; a name that is not a plain file name.
    pub fn read(bytes: &[u8]) -> Result<Links, String> {
        let l: Links = serde_json::from_slice(bytes).map_err(|e| format!("not {LINKS_SCHEMA}: {e}"))?;
        if l.schema != LINKS_SCHEMA {
            return Err(format!("its schema is {}, not {LINKS_SCHEMA}", l.schema));
        }
        if let Some(n) = l.links.keys().find(|n| !manifest::is_safe_name(n)) {
            return Err(format!("{n}: not a plain file name"));
        }
        Ok(l)
    }
}

/// A file's `Content-Type` by its name: a member's, a stamp's or a manifest's.
fn content_type(name: &str) -> Option<&'static str> {
    if name.ends_with(".nor.gz") {
        Some("application/gzip")
    } else if name.ends_with(".json") {
        Some("application/json")
    } else {
        None
    }
}

/// Uploads the published folder `dir` through `PUT` `links`: every file its manifest names, then the manifest. Each
/// needs a link, and no link may name another file. Returns the names and sizes in the order sent.
///
/// # Errors
///
/// A link missing or left over; a file not read; the store refused one.
pub fn upload(dir: &Path, links: &Links) -> Result<Vec<(String, u64)>, String> {
    if links.method != "PUT" {
        return Err(format!("the links are for {}, not PUT", links.method));
    }
    let bytes = std::fs::read(dir.join(MANIFEST_NAME)).map_err(|e| format!("{}: {e}", dir.display()))?;
    let m = Manifest::read(&bytes).map_err(|e| format!("{MANIFEST_NAME}: {e}"))?;
    let mut names: Vec<String> = Vec::new();
    for img in &m.images {
        names.push(img.file.url.clone());
        names.extend(img.stamp.as_ref().map(|s| s.url.clone()));
    }
    if let Some(n) = names.iter().find(|n| !links.links.contains_key(*n)) {
        return Err(format!("no link for {n}, which {MANIFEST_NAME} names"));
    }
    names.push(MANIFEST_NAME.to_owned());
    if let Some(n) = links.links.keys().find(|n| !names.contains(n)) {
        return Err(format!(
            "a link for {n}, which the folder's {MANIFEST_NAME} does not name"
        ));
    }
    let mut sent = Vec::new();
    for n in names {
        let ty = content_type(&n).ok_or_else(|| format!("{n}: not a member, a stamp or a manifest"))?;
        let body = std::fs::read(dir.join(&n)).map_err(|e| format!("{n}: {e}"))?;
        let url = links.links.get(&n).ok_or_else(|| format!("no link for {n}"))?;
        put_presigned(url, &body, ty).map_err(|e| format!("{n}: {e}"))?;
        sent.push((n, body.len() as u64));
    }
    Ok(sent)
}

/// Where a published folder is: on disk, or a prefix of a bucket (a build server's staging).
#[derive(Debug)]
pub enum Folder {
    /// A folder on disk.
    Dir(PathBuf),
    /// A bucket's prefix.
    Store(Box<Bucket>),
}

impl Folder {
    /// Where it is, for people.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Folder::Dir(d) => d.display().to_string(),
            Folder::Store(b) => b.url(),
        }
    }

    /// The file `name` (a plain name beside the manifest), at most `limit` bytes; `None` when it is not there.
    ///
    /// # Errors
    ///
    /// Not read; larger than `limit`.
    pub fn read(&self, name: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        if !manifest::is_safe_name(name) {
            return Err(format!(
                "{name}: a published folder's files are plain names beside its manifest"
            ));
        }
        let got = match self {
            Folder::Dir(d) => match std::fs::read(d.join(name)) {
                Ok(b) => Some(b),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(format!("{name}: {e}")),
            },
            Folder::Store(b) => b.get(name).map_err(|e| e.to_string())?,
        };
        match got {
            Some(b) if b.len() as u64 > limit => Err(format!("{name}: {} bytes, more than {limit}", b.len())),
            g => Ok(g),
        }
    }
}

/// The manifest of a published folder.
///
/// # Errors
///
/// None there; not read; not a manifest of this format.
pub fn staged(from: &Folder) -> Result<Manifest, String> {
    let bytes = from
        .read(MANIFEST_NAME, MANIFEST_MAX)?
        .ok_or_else(|| format!("{}: no {MANIFEST_NAME}", from.describe()))?;
    Manifest::read(&bytes).map_err(|e| format!("{}: {e}", from.describe()))
}

/// The die of `img` in a published folder and its stamp's bytes, checked as a client checks a download ([`verify`]):
/// the member, the inflated die and the stamp against the entry.
///
/// # Errors
///
/// A file missing or not the entry's; the stamp not this die's.
pub fn load(from: &Folder, img: &Image) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    let gz = from
        .read(&img.file.url, FILE_MAX)?
        .ok_or_else(|| format!("{}: no {}", img.id, img.file.url))?;
    let die = verify::open_image(img, &gz).map_err(|e| format!("{}: {e}", img.id))?;
    let stamp = match &img.stamp {
        Some(r) => {
            let s = from
                .read(&r.url, STAMP_MAX)?
                .ok_or_else(|| format!("{}: no {}", img.id, r.url))?;
            verify::check_stamp(img, &s).map_err(|e| format!("{}: {e}", img.id))?;
            Some(s)
        }
        None => None,
    };
    Ok((die, stamp))
}
