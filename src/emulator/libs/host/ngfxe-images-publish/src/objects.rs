// SPDX-License-Identifier: MPL-2.0

//! Dies published to an object store (`docs/formats/images-manifest.md#the-object-store`). The public files' bucket
//! (`ngfxe-files` at `files.ngfxe.com`) holds each file content-addressed and immutable:
//!
//! ```text
//! files/<sha256>.nor.gz       a die's gzip member, named by its own SHA-256
//! files/<sha256>.nand.gz      an additional member under its own extension
//! files/<sha256>.stamp.json   the factory's stamp of it, likewise
//! files/<sha256>.xlp.gz       the translator's profile that goes with it, where it has one
//! ```
//!
//! No file has a `Content-Encoding`: a member is `application/gzip`, cached a year ([`IMMUTABLE`]). The private index
//! holds an entry per image, `<id>.json`, naming those keys. A profile has an entry of its own beside it,
//! `<id>.profile.json` ([`publish_profile`]): the image's never moves, while a better profile takes an older one's place.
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

pub(crate) mod stage;

pub use stage::{staged_with, upload_with};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ngfxe_digest::{Hex, md5};
use serde::{Deserialize, Serialize};

use crate::s3::{Bucket, Put, Wrote};
use ngfxe_images::manifest::{self, FILE_MAX, Image, Manifest, PROFILE_MAX, Profile, Remote, STAMP_MAX};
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

/// The key of a translator's profile whose gzip member's SHA-256 is `sha256`.
#[must_use]
pub fn profile_key(sha256: &str) -> String {
    format!("files/{sha256}.xlp.gz")
}

/// The key of image `id`'s index entry, under the index's prefix.
#[must_use]
pub fn index_key(id: &str) -> String {
    format!("{id}.json")
}

/// The key of the index's entry for image `id`'s profile ([`Profile`]), beside the image's own.
#[must_use]
pub fn profile_index_key(id: &str) -> String {
    format!("{id}.profile.json")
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
    /// Its other media by their names beside the die (`final.nand`), in the order of the entry: this is printed, and a
    /// file's key is its address, which is for the index alone to give.
    pub media: Vec<(String, Fate)>,
    /// Its stamp's, if it has one.
    pub stamp: Option<(String, Fate)>,
    /// Its index entry's.
    pub index: (String, Fate),
    /// Its profile's file and entry, where [`publish_profile`] was asked for one.
    pub profile: Vec<(String, Fate)>,
}

/// The index entry of `img`: the image as an offer lists it, its files named by their keys, its profile left to the
/// entry beside it.
#[must_use]
pub fn indexed(img: &Image) -> Image {
    let mut e = img.clone();
    e.file = Remote {
        url: member_key(&img.file.sha256),
        ..img.file.clone()
    };
    for m in &mut e.media {
        m.file.url = format!("files/{}.{}.gz", m.file.sha256, m.ext());
    }
    e.stamp = img.stamp.as_ref().map(|s| Remote {
        url: stamp_key(&s.sha256),
        ..s.clone()
    });
    e.profile = None;
    e
}

/// The index's entry for the profile `p`: its file named by its key.
#[must_use]
pub fn indexed_profile(p: &Profile) -> Profile {
    let mut p = p.clone();
    p.file.url = profile_key(&p.file.sha256);
    p
}

/// Publishes `img`'s profile, once the image is there: `gz` (from [`crate::publish::add_profile`]) into `files`, then
/// its entry into `index`, in place of an earlier one. `dry_run` reports what it would write and writes nothing.
///
/// # Errors
/// `gz` is not the profile `img` names, or a store's error as [`publish`]'s.
pub fn publish_profile(
    files: &Bucket,
    index: &Bucket,
    img: &Image,
    gz: &[u8],
    dry_run: bool,
) -> Result<Vec<(String, Fate)>, String> {
    let p = img
        .profile
        .as_ref()
        .ok_or_else(|| format!("{}: it names no profile", img.id))?;
    verify::open_profile(p, gz).map_err(|e| format!("{}: {e}", img.id))?;
    let entry = indexed_profile(p);
    let stored = file(files, &entry.file.url, gz, "application/gzip", dry_run)?;
    let key = profile_index_key(&img.id);
    let json = serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?;
    let there = index.get(&key).map_err(|e| e.to_string())?;
    let indexed = if there.as_deref() == Some(json.as_slice()) {
        Fate::Same
    } else if dry_run {
        Fate::Wanted
    } else {
        let how = Put {
            content_type: "application/json",
            cache_control: None,
            if_absent: false,
        };
        index.put(&key, &json, how).map_err(|e| e.to_string())?;
        Fate::Written
    };
    Ok(vec![(entry.file.url, stored), (key, indexed)])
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
    publish_set(files, index, img, &[gz], stamp, dry_run)
}

/// Publishes all members in the entry's order. Check the complete set before the first write. The index entry
/// is written only after all members and the stamp have reached the files bucket.
///
/// # Errors
/// A missing or different member or stamp, or any error of [`publish`].
pub fn publish_set(
    files: &Bucket,
    index: &Bucket,
    img: &Image,
    members: &[&[u8]],
    stamp: Option<&[u8]>,
    dry_run: bool,
) -> Result<Published, String> {
    img.check()?;
    if members.len() != 1 + img.media.len() {
        return Err(format!("{}: wrong number of members", img.id));
    }
    for (f, gz) in std::iter::once(&img.file)
        .chain(img.media.iter().map(|m| &m.file))
        .zip(members)
    {
        if ngfxe_digest::sha256_hex(gz).to_string() != f.sha256 {
            return Err(format!("{}: its member is not the one its entry names", img.id));
        }
    }
    match (&img.stamp, stamp) {
        (Some(_), Some(s)) => verify::check_stamp(img, s).map_err(|e| format!("{}: {e}", img.id))?,
        (None, None) if !img.of_own_lay() => {}
        _ => return Err(format!("{}: missing or unexpected stamp", img.id)),
    }
    let entry = indexed(img);
    let put = |r: &Remote, gz: &[u8]| -> Result<_, String> {
        Ok((r.url.clone(), file(files, &r.url, gz, "application/gzip", dry_run)?))
    };
    let member = put(&entry.file, members[0])?;
    let mut media = Vec::new();
    for (m, gz) in entry.media.iter().zip(&members[1..]) {
        media.push((m.name.clone(), put(&m.file, gz)?.1));
    }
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
        if old.file.sha256 == entry.file.sha256
            && old.image.sha256 == entry.image.sha256
            && old.media == entry.media
            && old.procedure == entry.procedure
        {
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
        media,
        stamp,
        index: (key, index_fate),
        profile: Vec::new(),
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

/// Uploads a folder of single-medium images. See [`upload_with`] for a publisher that also knows other lays.
///
/// # Errors
/// The folder is incomplete, the links do not match or a transfer failed.
pub fn upload(dir: &Path, links: &Links) -> Result<Vec<(String, u64)>, String> {
    upload_with(dir, links, ngfxe_images::listing::Reads::ONE)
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
    staged_with(from, ngfxe_images::listing::Reads::ONE)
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

/// The translator's profile `img` names in a published folder, checked as a client checks a download; `None` where it
/// names none.
///
/// # Errors
/// Its file missing or not the entry's.
pub fn load_profile(from: &Folder, img: &Image) -> Result<Option<Vec<u8>>, String> {
    let Some(p) = &img.profile else { return Ok(None) };
    let gz = from
        .read(&p.file.url, PROFILE_MAX)?
        .ok_or_else(|| format!("{}: no {}", img.id, p.file.url))?;
    verify::open_profile(p, &gz)
        .map(Some)
        .map_err(|e| format!("{}: {e}", img.id))
}

/// Loads and checks every other medium in order, including its packed and unpacked sizes and hashes.
///
/// # Errors
/// A missing file or one that does not match the entry.
pub fn load_media(from: &Folder, img: &Image) -> Result<Vec<(String, Vec<u8>)>, String> {
    img.media
        .iter()
        .map(|m| {
            let gz = from
                .read(&m.file.url, FILE_MAX)?
                .ok_or_else(|| format!("{}: no {}", img.id, m.file.url))?;
            let bytes = verify::open_medium(m, &gz).map_err(|e| format!("{}: {e}", img.id))?;
            Ok((m.name.clone(), bytes))
        })
        .collect()
}
