// SPDX-License-Identifier: MPL-2.0

//! The pictures of a product type: the `photos` list of `facts.yaml`, and the display copies in the pictures' folder
//! (ngfxe-assets' `product-catalog/`), each at its record's `file`: `<generation>/<folder>/<name>.webp`.
//!
//! - **Every display copy is a WebP in plain git**: quality 80, sRGB, no metadata, the lead's at most [`LEAD_PX`]
//!   pixels on its long edge and every other's at most [`OTHER_PX`], never larger than its original. The list's first
//!   entry is the lead, `<generation>/<folder>/lead.webp`; every other entry's display copy is
//!   `<generation>/<folder>/<view>[-<pose>][-<colour>][-<n>].webp`. No display copy is a Git LFS pointer.
//! - **Every original is held outside the repository**: a picture's record keeps the original's `original_format`,
//!   `sha256`, `bytes`, `width` and `height` and where it was found.
//! - **A variant** shows its model's pictures by one entry `same_as: <designator>` (and a `note`), and may add its own;
//!   the product type it names has pictures of its own and no `same_as` entry (no chains).
//! - **Its terms** (`terms`): Nokia's, word for word as the page that offered it printed them; left out where no page
//!   that offered it was captured with them.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;

use super::render::Product;
use super::yaml::Value;

/// The lead picture's display copy's stem.
pub(crate) const LEAD: &str = "lead";
/// What an original's name has before its extension: the display copy's stem and this.
pub(crate) const ORIGINAL: &str = "-original";
/// The display copies' extension: WebP.
pub(crate) const SHOWN: &str = "webp";
/// The lead's display copy's longest edge, in pixels.
pub(crate) const LEAD_PX: u32 = 1200;
/// Every other display copy's longest edge, in pixels.
pub(crate) const OTHER_PX: u32 = 800;
/// How much of a file is read to see whether it is a Git LFS pointer (a pointer is under 1024 bytes).
const POINTER_PREFIX: u64 = 1024;
/// The keys a picture of the folder's own records, every one required.
const OWN_KEYS: &[&str] = &[
    "file",
    "original_format",
    "view",
    "kind",
    "confidence",
    "source_url",
    "image_url",
    "date_read",
    "sha256",
    "bytes",
    "width",
    "height",
    "file_sha256",
    "file_bytes",
    "file_width",
    "file_height",
];

/// A display copy a product's record names: its path in the pictures' folder and its SHA-256 as recorded.
#[derive(Debug, PartialEq, Eq)]
pub struct RecordedFile {
    /// Its path, as the record names it.
    pub name: String,
    /// Its SHA-256, as the record gives it.
    pub sha256: Option<String>,
}

fn int(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_int).and_then(|n| u64::try_from(n).ok())
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// The display copies a `facts.yaml` records (a `same_as` entry has none).
///
/// # Errors
/// The text is not the catalog's YAML.
pub fn recorded_files(facts: &str) -> Result<Vec<RecordedFile>, String> {
    let v = super::yaml::parse(facts)?;
    let mut out = Vec::new();
    for e in v.get("photos").map(Value::items).unwrap_or_default() {
        if let Some(file) = text(e, "file") {
            out.push(RecordedFile {
                name: file,
                sha256: text(e, "file_sha256"),
            });
        }
    }
    Ok(out)
}

/// A picture as its record states it: its display copy's path in the pictures' folder, its original's SHA-256 and its
/// terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// The display copy's path in the pictures' folder (`<generation>/<folder>/<name>.webp`).
    pub file: String,
    /// The original's SHA-256.
    pub original_sha256: String,
    /// The terms the page that offered it printed, where it was captured with them.
    pub terms: Option<String>,
}

/// Every picture the facts record, by folder in the catalog's order.
pub(crate) fn pictures(facts: &super::Facts) -> Vec<Picture> {
    let mut out = Vec::new();
    for f in &facts.folders {
        for e in f.facts.get("photos").map(Value::items).unwrap_or_default() {
            if let (Some(file), Some(sha)) = (text_of(e, "file"), text_of(e, "sha256")) {
                out.push(Picture {
                    file,
                    original_sha256: sha,
                    terms: text_of(e, "terms"),
                });
            }
        }
    }
    out
}

fn text_of(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// What a WebP's header says: its pixel size and what it carries beside its pixels.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Webp {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// What it carries beyond a still picture's pixels (an ICC profile, EXIF, XMP, an animation): empty for a clean
    /// display copy.
    pub(crate) extra: Vec<&'static str>,
}

/// A little-endian integer of `n` bytes at `at`.
fn le(d: &[u8], at: usize, n: usize) -> Option<u32> {
    let b = d.get(at..at + n)?;
    Some(b.iter().rev().fold(0, |acc, &x| (acc << 8) | u32::from(x)))
}

/// A WebP's header (Google's container: a RIFF file of form `WEBP`): its size from the first image chunk — `VP8 `
/// (lossy: the key frame's 14-bit width and height), `VP8L` (lossless: its signature, then the width and height less
/// one in 14 bits each) — or from the `VP8X` extended header (the canvas, 24 bits each less one), whose flags and
/// chunks say what else it carries (`ICCP`, `EXIF`, `XMP `, `ANIM`). `None` when the bytes are not such a file.
pub(crate) fn webp_header(d: &[u8]) -> Option<Webp> {
    if d.get(0..4) != Some(b"RIFF") || d.get(8..12) != Some(b"WEBP") {
        return None;
    }
    let mut extra: Vec<&'static str> = Vec::new();
    let mut size: Option<(u32, u32)> = None;
    let mut extended: Option<(u32, u32)> = None;
    let mut at = 12usize;
    while let (Some(fourcc), Some(len)) = (d.get(at..at + 4), le(d, at + 4, 4)) {
        let body = at + 8;
        let len = usize::try_from(len).ok()?;
        match fourcc {
            b"VP8X" => {
                let flags = *d.get(body)?;
                for (bit, what) in [
                    (0x20, "an ICC profile"),
                    (0x08, "EXIF"),
                    (0x04, "XMP"),
                    (0x02, "an animation"),
                ] {
                    if flags & bit != 0 && !extra.contains(&what) {
                        extra.push(what);
                    }
                }
                extended = Some((le(d, body + 4, 3)? + 1, le(d, body + 7, 3)? + 1));
            }
            b"VP8 " if size.is_none() => {
                // a key frame's tag (bit 0 clear), its start code, then the width and height in 14 bits each
                if d.get(body)? & 1 != 0 || d.get(body + 3..body + 6) != Some(&[0x9D, 0x01, 0x2A]) {
                    return None;
                }
                size = Some((le(d, body + 6, 2)? & 0x3FFF, le(d, body + 8, 2)? & 0x3FFF));
            }
            b"VP8L" if size.is_none() => {
                if *d.get(body)? != 0x2F {
                    return None;
                }
                let bits = le(d, body + 1, 4)?;
                size = Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1));
            }
            b"ICCP" | b"EXIF" | b"XMP " | b"ANIM" => {
                let what = match fourcc {
                    b"ICCP" => "an ICC profile",
                    b"EXIF" => "EXIF",
                    b"XMP " => "XMP",
                    _ => "an animation",
                };
                if !extra.contains(&what) {
                    extra.push(what);
                }
            }
            _ => {}
        }
        at = body.checked_add(len)?.checked_add(len & 1)?;
    }
    let (width, height) = extended.or(size)?;
    Some(Webp { width, height, extra })
}

/// The first line of a Git LFS pointer.
const LFS_VERSION: &str = "version https://git-lfs.github.com/spec/v1";

/// A Git LFS pointer's object, its SHA-256 and size, or `None` when `d` is not a pointer (one is under 1024 bytes).
pub(crate) fn lfs_pointer(d: &[u8]) -> Option<(String, u64)> {
    if d.len() >= 1024 {
        return None;
    }
    let text = std::str::from_utf8(d).ok()?;
    let mut lines = text.lines();
    if lines.next()? != LFS_VERSION {
        return None;
    }
    let (mut oid, mut size) = (None, None);
    for l in lines {
        if let Some(h) = l.strip_prefix("oid sha256:") {
            if h.len() != 64 || !h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
                return None;
            }
            oid = Some(h.to_owned());
        } else if let Some(n) = l.strip_prefix("size ") {
            size = Some(n.parse().ok()?);
        }
    }
    Some((oid?, size?))
}

/// The Git LFS pointer a file of the checkout is, when it is one (not fetched): its object's SHA-256 and size.
fn pointer_at(path: &Path) -> Option<(String, u64)> {
    let mut head = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, POINTER_PREFIX), &mut head))
        .ok()?;
    lfs_pointer(&head)
}

/// Whether a file's name (a path's last part) is an original's: its stem ends with [`ORIGINAL`] and it has an
/// extension (`lead-original.tif`). A name that ends in a bare dot (`lead-original.`) has no extension: no original.
pub(crate) fn is_original(name: &str) -> bool {
    let name = name.rsplit('/').next().unwrap_or(name);
    name.rsplit_once('.')
        .is_some_and(|(stem, ext)| stem.ends_with(ORIGINAL) && !ext.is_empty())
}

/// The stem a picture other than the lead is named by: its view, its pose and its colour as slugs, joined by `-`.
pub(crate) fn stem(e: &Value) -> String {
    ["view", "pose", "colour"]
        .iter()
        .filter_map(|k| e.get(k).and_then(Value::as_str))
        .map(super::slug)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Whether `name` is `base`, or `base-<n>` with `n` from 2 (two pictures of one view, pose and colour).
fn named_by(name: &str, base: &str) -> bool {
    if name == base {
        return true;
    }
    let Some(n) = name.strip_prefix(base).and_then(|r| r.strip_prefix('-')) else {
        return false;
    };
    n.parse::<u32>().is_ok_and(|k| k >= 2 && k.to_string() == n)
}

/// The words of a finding about a display copy that is a Git LFS pointer.
const NO_LFS: &str = "no file of the catalog is stored with Git LFS: every display copy is a WebP in plain git, \
                      every original is held outside the repository";

/// The checks of a display copy: in the folder, the file itself (never a Git LFS pointer), of the recorded digest and
/// size; a WebP — a JPEG is named as one — of at most [`LEAD_PX`] (the lead) or [`OTHER_PX`] pixels on its long edge,
/// never longer than its original's, with nothing beside its pixels, and of the recorded pixel size.
fn check_display_copy(e: &Value, at: &str, f: &str, lead: bool, images: &Path, fail: &mut dyn FnMut(String)) {
    let path = images.join(f);
    if let Some((oid, _)) = pointer_at(&path) {
        fail(format!("{at}.file: `{f}` is a Git LFS pointer (to `{oid}`): {NO_LFS}"));
        return;
    }
    let Ok(d) = std::fs::read(&path) else {
        fail(format!("{at}.file: `{f}` is not among the pictures"));
        return;
    };
    let (want, bytes) = (e.get("file_sha256").and_then(Value::as_str), int(e, "file_bytes"));
    let sha = ngfxe_digest::sha256_hex(&d).to_string();
    if want != Some(sha.as_str()) {
        fail(format!("{at}.file_sha256: {want:?}, and {f}'s is `{sha}`"));
    }
    if bytes != Some(d.len() as u64) {
        fail(format!("{at}.file_bytes: {bytes:?}, and {f} is {} bytes", d.len()));
    }
    let Some(webp) = webp_header(&d) else {
        // a JPEG by its first bytes
        fail(if d.starts_with(&[0xFF, 0xD8, 0xFF]) {
            format!(
                "{at}.file: {f} is a JPEG: a display copy is a WebP — make it again from its original with \
                 displaycopy.py"
            )
        } else {
            format!("{at}.file: {f} is not a WebP")
        });
        return;
    };
    let (w, h) = (webp.width, webp.height);
    let max = if lead { LEAD_PX } else { OTHER_PX };
    if w.max(h) > max {
        fail(format!(
            "{at}.file: {f} is {w} x {h} px: {} display copy's long edge is at most {max}",
            if lead {
                "the lead's"
            } else {
                "a picture's other than the lead's"
            }
        ));
    }
    // never enlarged: its long edge is not its original's longer one (an original turned upright swaps the two)
    if let (Some(ow), Some(oh)) = (int(e, "width"), int(e, "height"))
        && u64::from(w.max(h)) > ow.max(oh)
    {
        fail(format!(
            "{at}.file: {f} is {w} x {h} px and its original {ow} x {oh}: a display copy is never enlarged"
        ));
    }
    if !webp.extra.is_empty() {
        fail(format!(
            "{at}.file: {f} carries {}: a display copy has no metadata",
            webp.extra.join(", ")
        ));
    }
    for (key, got) in [("file_width", w), ("file_height", h)] {
        if let Some(n) = int(e, key)
            && n != u64::from(got)
        {
            fail(format!("{at}.{key}: {n}, and {f}'s header says {got}"));
        }
    }
}

/// The words of a finding about an original in the repository.
const STAY_LOCAL: &str = "the catalog's full-size originals are held outside the repository: record its \
                          `original_format`, `sha256` and `bytes`, and keep the file out of the pictures";

/// The checks of an original's record: never `original` (a file of the folder).
fn check_original_record(e: &Value, at: &str, fail: &mut dyn FnMut(String)) {
    if let Some(o) = e.get("original").and_then(Value::as_str) {
        fail(format!(
            "{at}.original: `{o}` would be an original in the repository: {STAY_LOCAL}"
        ));
    }
}

/// The checks of a product's `photos` list and its display copies under `images`, the pictures' folder: each entry's
/// keys, names and files, its original held outside the repositories, one `same_as` entry at most, and nothing in the
/// product's folder of pictures that no entry names.
pub(crate) fn check(p: &Product, images: &Path, fail: &mut dyn FnMut(String)) {
    let list = p.facts.get("photos").map(Value::items).unwrap_or_default();
    let dir = format!("{}/{}", p.generation, p.folder);
    let mut same_as = 0;
    let mut names: BTreeSet<String> = BTreeSet::new();
    for (i, e) in list.iter().enumerate() {
        let at = format!("photos[{i}]");
        if let Some(t) = e.get("same_as").and_then(Value::as_str) {
            same_as += 1;
            if e.entries().iter().any(|(k, _)| k != "same_as" && k != "note") {
                fail(format!(
                    "{at}: a `same_as` entry holds the designator alone (and a `note`): its pictures are the other \
                     type's"
                ));
            }
            if t == p.designator() {
                fail(format!("{at}.same_as: another product type"));
            }
            continue;
        }
        for key in OWN_KEYS {
            if e.get(key).is_none() {
                fail(format!(
                    "{at}.{key}: missing (a picture of the folder's own records it)"
                ));
            }
        }
        for key in ["source_url", "image_url"] {
            if let Some(u) = e.get(key).and_then(Value::as_str)
                && (!(u.starts_with("http://") || u.starts_with("https://")) || u.contains(char::is_whitespace))
            {
                fail(format!(
                    "{at}.{key}: an address, `http(s)://` and no space (found `{u}`)"
                ));
            }
        }
        if let Some(t) = e.get("terms")
            && t.as_str().is_none_or(|t| t.trim().is_empty() || t.trim() != t)
        {
            fail(format!(
                "{at}.terms: Nokia's words as the page printed them, a text with no space at either end, or no `terms`"
            ));
        }
        check_original_record(e, &at, fail);
        let Some(file) = e.get("file").and_then(Value::as_str) else {
            continue;
        };
        let lead = i == 0;
        let base = if lead { LEAD.to_owned() } else { stem(e) };
        let shown_stem = file
            .strip_prefix(dir.as_str())
            .and_then(|r| r.strip_prefix('/'))
            .and_then(|r| r.strip_suffix(SHOWN))
            .and_then(|r| r.strip_suffix('.'));
        let named = match shown_stem {
            Some(s) if lead => s == LEAD,
            Some(s) => s != LEAD && named_by(s, &base),
            None => false,
        };
        if !named {
            fail(format!(
                "{at}.file: `{dir}/{base}.{SHOWN}`{} (found `{file}`): {}",
                if lead { "" } else { ", or with `-<n>` after it" },
                if lead {
                    "the list's first entry is the lead"
                } else {
                    "a picture is named by its view, pose and colour"
                }
            ));
        }
        if !names.insert(file.to_owned()) {
            fail(format!("{at}: `{file}` is named twice"));
        }
        check_display_copy(e, &at, file, lead, images, fail);
    }
    if same_as > 1 {
        fail("photos: one `same_as` entry at most".to_owned());
    }
    // nothing among the product's pictures that the list does not name: an original least of all
    if let Ok(read) = std::fs::read_dir(images.join(&dir)) {
        for e in read.flatten() {
            let file_name = e.file_name().to_string_lossy().into_owned();
            let name = format!("{dir}/{file_name}");
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            if !is_dir && names.contains(&name) {
                continue;
            }
            if !is_dir && is_original(&file_name) {
                fail(format!("{name}: an original in the folder — {STAY_LOCAL}"));
            } else {
                fail(format!("{name}: no entry of `photos` names it"));
            }
        }
    }
}

/// A folder's entries: each name, and whether it is a folder; `None` when the folder cannot be listed.
fn entries(dir: &Path) -> Option<Vec<(String, bool)>> {
    let read = std::fs::read_dir(dir).ok()?;
    Some(
        read.flatten()
            .map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                (name, e.file_type().is_ok_and(|t| t.is_dir()))
            })
            .collect(),
    )
}

/// The pictures' folder: its note (`README.md`) and, under each generation, a folder per product type with pictures; a
/// folder no product type of the catalog has is refused.
pub(crate) fn check_folder(images: &Path, products: &[Product], fail: &mut dyn FnMut(String)) {
    let Some(top) = entries(images) else {
        fail(format!("{}: the pictures' folder is missing", images.display()));
        return;
    };
    for (name, is_dir) in top {
        if !is_dir {
            if name != "README.md" {
                fail(format!(
                    "the pictures' folder: {name}: it holds a folder per generation and its README.md"
                ));
            }
            continue;
        }
        for (folder, is_dir) in entries(&images.join(&name)).unwrap_or_default() {
            let known = is_dir && products.iter().any(|p| p.generation == name && p.folder == folder);
            if !known {
                fail(format!(
                    "the pictures' folder: {name}/{folder}: no product type of the catalog has this folder"
                ));
            }
        }
    }
}

/// The pictures a product type shows: its own, and with a `same_as` entry its model's.
pub(crate) fn count(p: &Product, all: &[Product]) -> usize {
    let list = p.facts.get("photos").map(Value::items).unwrap_or_default();
    let own = list.iter().filter(|e| e.get("file").is_some()).count();
    let inherited = list
        .iter()
        .filter_map(|e| e.get("same_as").and_then(Value::as_str))
        .filter_map(|d| all.iter().find(|x| x.designator() == d))
        .map(|x| {
            x.facts
                .get("photos")
                .map(Value::items)
                .unwrap_or_default()
                .iter()
                .filter(|e| e.get("file").is_some())
                .count()
        })
        .sum::<usize>();
    own + inherited
}

/// A `same_as` entry names a product type with pictures of its own and no `same_as` entry (no chains):
/// `(the product's designator, finding)` pairs.
pub(crate) fn check_same_as(products: &[Product]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in products {
        let list = p.facts.get("photos").map(Value::items).unwrap_or_default();
        for target in list.iter().filter_map(|e| e.get("same_as").and_then(Value::as_str)) {
            let finding = match products.iter().find(|x| x.designator() == target) {
                None => format!("photos: `same_as` `{target}` is no product type of the catalog"),
                Some(x) => {
                    let theirs = x.facts.get("photos").map(Value::items).unwrap_or_default();
                    if theirs.iter().any(|e| e.get("same_as").is_some()) {
                        format!("photos: `same_as` `{target}`, which shows another's pictures in turn (no chains)")
                    } else if !theirs.iter().any(|e| e.get("file").is_some()) {
                        format!("photos: `same_as` `{target}`, which has no picture of its own")
                    } else {
                        continue;
                    }
                }
            };
            out.push((p.designator().to_owned(), finding));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::render::Product;
    use super::super::yaml::parse;
    use super::{
        RecordedFile, Webp, check, check_same_as, count, is_original, named_by, recorded_files, stem, webp_header,
    };

    /// A scratch folder outside every git tree, removed when dropped.
    struct TempDir(ngfxe_testkit::scratch::TempDir);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            TempDir(ngfxe_testkit::scratch::TempDir::new(&format!("catalog-{name}")).expect("scratch"))
        }

        fn path(&self) -> &std::path::Path {
            self.0.path()
        }

        fn write(&self, rel: &str, data: &[u8]) -> Result<std::path::PathBuf, String> {
            self.0.write(rel, data)
        }
    }

    /// A JPEG of `w` x `h` pixels: SOI, an APP0, a baseline frame header, then SOS (all the checks read).
    fn jpeg(w: u16, h: u16) -> Vec<u8> {
        let mut d = vec![
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46, 0xFF, 0xC0, 0x00, 0x0B, 0x08,
        ];
        d.extend_from_slice(&h.to_be_bytes());
        d.extend_from_slice(&w.to_be_bytes());
        d.extend_from_slice(&[0x01, 0x01, 0x11, 0x00, 0xFF, 0xDA]);
        d
    }

    /// A RIFF chunk: its four characters, its little-endian size, its body and the pad byte of an odd one.
    fn chunk(fourcc: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut d = fourcc.to_vec();
        d.extend_from_slice(&u32::try_from(body.len()).expect("small").to_le_bytes());
        d.extend_from_slice(body);
        if body.len() % 2 == 1 {
            d.push(0);
        }
        d
    }

    /// A WebP file of these chunks: `RIFF`, its size, `WEBP`.
    fn riff(chunks: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = chunks.concat();
        let mut d = b"RIFF".to_vec();
        d.extend_from_slice(&u32::try_from(body.len() + 4).expect("small").to_le_bytes());
        d.extend_from_slice(b"WEBP");
        d.extend_from_slice(&body);
        d
    }

    /// A lossy key frame's `VP8 ` chunk of `w` x `h` pixels (the frame tag, the start code, the size), and `tail`
    /// bytes of "data" so that two pictures differ.
    fn vp8(w: u16, h: u16, tail: u8) -> Vec<u8> {
        let mut body = vec![0x30, 0x01, 0x00, 0x9D, 0x01, 0x2A];
        body.extend_from_slice(&w.to_le_bytes());
        body.extend_from_slice(&h.to_le_bytes());
        body.extend_from_slice(&[tail; 6]);
        chunk(b"VP8 ", &body)
    }

    /// A lossy WebP of `w` x `h` pixels, the kind displaycopy.py writes.
    fn webp(w: u16, h: u16) -> Vec<u8> {
        riff(&[vp8(w, h, 0)])
    }

    fn sha(d: &[u8]) -> String {
        ngfxe_digest::sha256_hex(d).to_string()
    }

    fn pointer(d: &[u8]) -> String {
        format!(
            "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize {}\n",
            sha(d),
            d.len()
        )
    }

    fn product(designator: &str, photos: &str) -> Product {
        let facts = format!("summary:\n  designator: \"{designator}\"\n  model: \"Abc 1\"\nphotos:{photos}");
        Product {
            generation: "dct4".to_owned(),
            folder: format!("abc-1-{}", designator.to_lowercase().replace('-', "")),
            facts: parse(&facts).expect("facts"),
            builds: parse("builds: []\n").expect("builds"),
        }
    }

    /// An entry of the folder's own, every key recorded: its display copy `file` (`shown`, `w` x `h` px) and its
    /// original held outside the repository (`orig`, 2000 x 1500 px, of `format`).
    fn entry(file: &str, view: &str, shown: &[u8], (w, h): (u16, u16), orig: &[u8], extra: &str) -> String {
        format!(
            "\n  - file: \"{file}\"\n    original_format: \"tif\"\n    view: \"{view}\"\n\
             {extra}    kind: \"Nokia press photo\"\n    confidence: \"high\"\n    source_url: \"https://example.org/a\"\n    \
             image_url: \"https://example.org/a.jpg\"\n    date_read: \"2026-10-11\"\n    sha256: \"{}\"\n    bytes: {}\n    \
             width: 2000\n    height: 1500\n    file_sha256: \"{}\"\n    file_bytes: {}\n    file_width: {w}\n    \
             file_height: {h}",
            sha(orig),
            orig.len(),
            sha(shown),
            shown.len()
        )
    }

    /// A scratch folder: `files` written under it.
    fn folder(name: &str, files: &[(&str, &[u8])]) -> TempDir {
        let scratch = TempDir::new(&format!("photos-{name}"));
        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("dct4/abc-1-zz1")).expect("mkdir");
        for (f, d) in files {
            std::fs::create_dir_all(dir.join(f).parent().expect("parent")).expect("mkdir");
            scratch.write(f, d).expect("write");
        }
        scratch
    }

    /// The findings of a product's pictures in a folder.
    fn findings(p: &Product, dir: &std::path::Path) -> Vec<String> {
        let mut out = Vec::new();
        check(p, dir, &mut |m| out.push(m));
        out
    }

    /// A WebP's header: the lossy, the lossless and the extended forms, what an extended one carries, and near misses;
    /// a JPEG's still read (to say that a display copy is one).
    #[test]
    fn a_display_copy_header_is_read() {
        assert_eq!(
            webp_header(&webp(1200, 900)),
            Some(Webp {
                width: 1200,
                height: 900,
                extra: Vec::new()
            })
        );
        // lossless: the signature, then 14 bits of width less one and 14 of height less one
        let bits: u32 = (640 - 1) | ((480 - 1) << 14);
        let lossless = riff(&[chunk(
            b"VP8L",
            &[&[0x2F][..], &bits.to_le_bytes()[..], &[0; 3]].concat(),
        )]);
        assert_eq!(webp_header(&lossless).map(|w| (w.width, w.height)), Some((640, 480)));
        // extended: the canvas (24 bits less one each) and its flags, a profile and EXIF chunk beside the image
        let x = |flags: u8| {
            let mut body = vec![flags, 0, 0, 0];
            body.extend_from_slice(&(800u32 - 1).to_le_bytes()[..3]);
            body.extend_from_slice(&(600u32 - 1).to_le_bytes()[..3]);
            chunk(b"VP8X", &body)
        };
        // the alpha chunk beside the image (its four characters as their codes): no metadata
        let clean = riff(&[x(0x10), chunk(&[0x41, 0x4C, 0x50, 0x48], &[0; 3]), vp8(800, 600, 0)]);
        assert_eq!(
            webp_header(&clean),
            Some(Webp {
                width: 800,
                height: 600,
                extra: Vec::new()
            })
        );
        let carrying = riff(&[
            x(0x20 | 0x08 | 0x04),
            chunk(b"ICCP", b"profile"),
            vp8(800, 600, 0),
            chunk(b"EXIF", b"Exif\0\0"),
            chunk(b"XMP ", b"<x/>"),
        ]);
        assert_eq!(
            webp_header(&carrying).map(|w| w.extra),
            Some(vec!["an ICC profile", "EXIF", "XMP"])
        );
        assert_eq!(
            webp_header(&riff(&[chunk(b"ANIM", &[0; 6]), vp8(8, 8, 0)])).map(|w| w.extra),
            Some(vec!["an animation"])
        );
        // near misses: not RIFF, not WEBP, no image chunk, a broken start code, a truncated file
        let mut not_webp = webp(10, 10);
        not_webp[8..12].copy_from_slice(b"WAVE");
        let mut broken = webp(10, 10);
        broken[23] = 0;
        let full = webp(10, 10);
        for (label, bad) in [
            ("a JPEG", jpeg(10, 10)),
            ("a WAVE", not_webp),
            ("no image", riff(&[chunk(b"EXIF", b"x")])),
            ("a broken start code", broken),
            ("truncated", full[..22].to_vec()),
        ] {
            assert_eq!(webp_header(&bad), None, "{label}");
        }
        assert_eq!(webp_header(&jpeg(640, 480)), None);
    }

    /// A picture is named by its view, pose and colour; two of one name take `-2`, `-3`.
    #[test]
    fn a_picture_is_named_by_what_it_shows() {
        let e = parse("view: \"back\"\npose: \"slide-open\"\ncolour: \"Dark Grey\"\n").expect("entry");
        assert_eq!(stem(&e), "back-slide-open-dark-grey");
        assert_eq!(stem(&parse("view: \"box\"\n").expect("entry")), "box");
        assert!(named_by("box", "box") && named_by("box-2", "box") && named_by("box-12", "box"));
        for bad in ["box-1", "box-0", "box-02", "box-x", "boxes", "box-"] {
            assert!(!named_by(bad, "box"), "{bad}");
        }
    }

    /// Every display copy is a WebP in plain git: the lead at most 1,200 px, another at most 800, never enlarged, no
    /// metadata; every original held outside the repository; nothing in `dct4/abc-1-zz1/` the list does not name. The negative
    /// controls: a Git LFS pointer, a JPEG, an edge too long, an enlarged copy, metadata, a stray file, an original in
    /// the folder, a name not its view's, a missing key, a committed `original`.
    #[test]
    fn the_display_copies_are_webp_in_plain_git() {
        let (lead, back) = (webp(1200, 900), riff(&[vp8(800, 600, 1)]));
        let (lo, bo) = (vec![1u8; 2000], vec![2u8; 3000]);
        let photos = format!(
            "{}{}",
            entry("dct4/abc-1-zz1/lead.webp", "front", &lead, (1200, 900), &lo, ""),
            entry(
                "dct4/abc-1-zz1/back-pink.webp",
                "back",
                &back,
                (800, 600),
                &bo,
                "    colour: \"pink\"\n"
            )
        );
        let p = product("ZZ-1", &photos);
        let good: [(&str, &[u8]); 2] = [
            ("dct4/abc-1-zz1/lead.webp", &lead),
            ("dct4/abc-1-zz1/back-pink.webp", &back),
        ];
        let scratch = folder("good", &good);
        let dir = scratch.path();
        assert_eq!(findings(&p, dir), Vec::<String>::new());
        // the files changed: each case a fresh folder from the good one
        let (lead_pointer, jpeg_back, back_original_pointer) = (pointer(&lead), jpeg(800, 600), pointer(&bo));
        let other = riff(&[vp8(800, 600, 9)]);
        type Case<'a> = (&'a str, &'a [(&'a str, &'a [u8])], &'a str);
        let cases: [Case<'_>; 6] = [
            (
                "a pointer",
                &[("dct4/abc-1-zz1/lead.webp", lead_pointer.as_bytes())],
                "Git LFS pointer",
            ),
            (
                "a JPEG",
                &[("dct4/abc-1-zz1/back-pink.webp", &jpeg_back)],
                "is a JPEG: a display copy is a WebP",
            ),
            (
                "another picture",
                &[("dct4/abc-1-zz1/back-pink.webp", &other)],
                "file_sha256",
            ),
            (
                "stray",
                &[("dct4/abc-1-zz1/extra.webp", b"x")],
                "no entry of `photos` names it",
            ),
            (
                "an original in the folder",
                &[("dct4/abc-1-zz1/lead-original.tif", &lo)],
                "an original in the folder",
            ),
            (
                "an original's pointer in the folder",
                &[(
                    "dct4/abc-1-zz1/back-pink-original.tif",
                    back_original_pointer.as_bytes(),
                )],
                "held outside the repository",
            ),
        ];
        for (name, over, want) in cases {
            let scratch = folder(&name.replace(' ', "-"), &good);
            let dir = scratch.path();
            for (f, d) in over {
                scratch.write(f, d).expect("write");
            }
            let got = findings(&p, dir);
            assert!(got.iter().any(|f| f.contains(want)), "{name}: {got:?}");
        }
        // the records changed
        for (from, to, want) in [
            (
                "dct4/abc-1-zz1/back-pink.webp",
                "dct4/abc-1-zz1/back-red.webp",
                "named by its view",
            ),
            ("dct4/abc-1-zz1/lead.webp\"", "dct4/abc-1-zz1/front.webp\"", "the lead"),
            (
                "dct4/abc-1-zz1/back-pink.webp",
                "dct4/abc-1-zz1/back-pink.jpg",
                "`dct4/abc-1-zz1/back-pink.webp`",
            ),
            ("    confidence: \"high\"\n", "", "confidence: missing"),
            (
                "    original_format: \"tif\"\n",
                "    original: \"dct4/abc-1-zz1/lead-original.tif\"\n    original_format: \"tif\"\n",
                "would be an original in the repository",
            ),
            ("    original_format: \"tif\"\n", "", "original_format: missing"),
        ] {
            let bad = product("ZZ-1", &photos.replacen(from, to, 1));
            let got = findings(&bad, dir);
            assert!(got.iter().any(|f| f.contains(want)), "{from} -> {to}: {got:?}");
        }
        // the sizes: a lead over 1,200, another over 800, a copy larger than its original, metadata
        let big_lead = webp(1201, 900);
        let big_back = riff(&[vp8(801, 600, 1)]);
        let carrying = riff(&[
            chunk(b"VP8X", &[0x08, 0, 0, 0, 0x1F, 0x03, 0, 0x57, 0x02, 0]),
            vp8(800, 600, 1),
            chunk(b"EXIF", b"Exif\0\0"),
        ]);
        for (label, file, d, want) in [
            (
                "a lead over 1,200",
                "dct4/abc-1-zz1/lead.webp",
                &big_lead,
                "the lead's display copy's long edge is at most 1200", // not-a-model-name: pixels
            ),
            (
                "another over 800",
                "dct4/abc-1-zz1/back-pink.webp",
                &big_back,
                "long edge is at most 800",
            ),
            ("metadata", "dct4/abc-1-zz1/back-pink.webp", &carrying, "carries EXIF"),
        ] {
            let scratch = folder("sizes", &good);
            let dir = scratch.path();
            scratch.write(file, d).expect("write");
            let got = findings(&p, dir);
            assert!(got.iter().any(|f| f.contains(want)), "{label}: {got:?}");
        }
        let small_original = product(
            "ZZ-1",
            &photos.replacen("width: 2000\n    height: 1500", "width: 1000\n    height: 750", 1),
        );
        let scratch = folder("enlarged", &good);
        let dir = scratch.path();
        let got = findings(&small_original, dir);
        assert!(got.iter().any(|f| f.contains("never enlarged")), "{got:?}");
        // an original turned upright (its width and height swapped) is not an enlargement
        let upright = product(
            "ZZ-1",
            &photos.replacen("width: 2000\n    height: 1500", "width: 900\n    height: 1200", 1), // not-a-model-name: pixels
        );
        assert_eq!(findings(&upright, dir), Vec::<String>::new());
    }

    /// What names an original.
    #[test]
    fn an_original_is_named_by_its_stem() {
        for yes in [
            "dct4/abc-1-zz1/lead-original.tif",
            "back-pink-original.jpg",
            "photo-original.eps",
            "blue-left-original.png",
            "main-front-original.jpg",
            "a-original.tif",
        ] {
            assert!(is_original(yes), "{yes}");
        }
        for no in [
            "dct4/abc-1-zz1/lead.webp",
            "dct4/abc-1-zz1/original.tif",
            "dct4/abc-1-zz1/lead-original",
            "dct4/abc-1-zz1/lead-original.",
            "dct4/abc-1-zz1/originals.tif",
            "front.jpg",
            "original.png",
            "blue-left-original",
            "blue-left.png",
        ] {
            assert!(!is_original(no), "{no}");
        }
    }

    /// A variant shows its model's pictures by one `same_as` entry; the model has its own and names no other; the
    /// count is the pictures shown.
    #[test]
    fn a_variant_shows_its_models_pictures() {
        let (lead, lo) = (webp(10, 10), vec![4u8; 9]);
        let model = || {
            product(
                "ZZ-1",
                &entry("dct4/abc-1-zz1/lead.webp", "front", &lead, (10, 10), &lo, ""),
            )
        };
        let variant = || product("ZZ-2", "\n  - same_as: \"ZZ-1\"\n    note: \"the same casing\"");
        let all = [model(), variant(), product("ZZ-3", " []")];
        assert_eq!(check_same_as(&all), Vec::new());
        assert_eq!(all.iter().map(|p| count(p, &all)).collect::<Vec<_>>(), [1, 1, 0]);
        for (photos, want) in [
            ("\n  - same_as: \"ZZ-9\"", "no product type"),
            ("\n  - same_as: \"ZZ-3\"", "no picture of its own"),
            ("\n  - same_as: \"ZZ-2\"", "no chains"),
        ] {
            let set = [model(), variant(), product("ZZ-3", " []"), product("ZZ-4", photos)];
            let got = check_same_as(&set);
            assert!(
                got.iter().any(|(d, f)| d == "ZZ-4" && f.contains(want)),
                "{want}: {got:?}"
            );
        }
        // an entry with more than the designator, and two of them
        let p = product(
            "ZZ-5",
            "\n  - same_as: \"ZZ-1\"\n    view: \"front\"\n  - same_as: \"ZZ-1\"",
        );
        let scratch = folder("same-as", &[]);
        let dir = scratch.path();
        let got = findings(&p, dir);
        assert!(got.iter().any(|f| f.contains("designator alone")), "{got:?}");
        assert!(got.iter().any(|f| f.contains("one `same_as` entry at most")), "{got:?}");
    }

    /// The guard's records: the display copies the list names, not a `same_as` entry.
    #[test]
    fn the_records_name_the_display_copies() {
        let held = "photos:\n  - file: \"dct4/abc-1-zz1/lead.webp\"\n    original_format: \"tif\"\n    \
                    sha256: \"a\"\n    bytes: 3\n    file_sha256: \"b\"\n    file_bytes: 2\n  - same_as: \"ZZ-1\"\n";
        assert_eq!(
            recorded_files(held).expect("parses"),
            [RecordedFile {
                name: "dct4/abc-1-zz1/lead.webp".to_owned(),
                sha256: Some("b".to_owned()),
            }]
        );
    }
}
