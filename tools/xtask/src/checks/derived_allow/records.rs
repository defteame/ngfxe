// SPDX-License-Identifier: MPL-2.0

//! What a file is to the records (`classify`: a catalog photo by its place and name, a skin package's file, a
//! built-in sound's, an archived file of the device content), and each judged against its record: a catalog photo
//! (`photo`, and `photo_in_lfs` for the Git LFS era), a skin's file by its class (`skin`), a sound (`sound`), an
//! archived file (`device_content`).

use super::*;

/// The file name of a repository path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether a file's name is the one photo's of before schema 5: `photo.jpg` or `photo-original.*`.
fn photo_before(name: &str) -> bool {
    name == photos::PHOTO_BEFORE || name.starts_with(photos::ORIGINAL_BEFORE)
}

/// A catalog photo by its place and name — in a `photos/` folder under the catalog, or the one photo of before
/// schema 5 (`photo.jpg`, `photo-original.*`), where the catalog is or where it was: the root it is under and its
/// path below that root (`None`: not one).
fn catalog_photo(path: &str) -> Option<(&'static str, &str)> {
    let (root, below) = PRODUCTS_ROOTS
        .into_iter()
        .find_map(|root| Some((root, path.strip_prefix(root)?)))?;
    let parts: Vec<&str> = below.split('/').collect();
    let in_photos = parts.iter().rev().skip(1).any(|p| *p == photos::DIR);
    (in_photos || photo_before(name_of(path))).then_some((root, below))
}

pub(super) fn classify(path: &str) -> Class {
    // the catalog's pictures in the assets: <generation>/<folder>/<name>, recorded by the folder's facts.yaml
    if let Some(below) = path.strip_prefix(CATALOG_PICTURES) {
        let parts: Vec<&str> = below.split('/').collect();
        return match parts.as_slice() {
            ["README.md"] => Class::Other,
            [g, f, name] if !g.is_empty() && !f.is_empty() && !name.is_empty() => {
                Class::Photo(format!("{FACTS}/{g}/{f}/facts.yaml"), below.to_owned())
            }
            _ => Class::Stray,
        };
    }
    if let Some((root, below)) = catalog_photo(path) {
        // <the catalog>/<generation>/<folder>/photos/<name>, or the one photo of before: <…>/<folder>/<name>
        let parts: Vec<&str> = below.split('/').collect();
        let facts = |g: &str, f: &str| format!("{root}{g}/{f}/facts.yaml");
        return match parts.as_slice() {
            [g, f, dir, name] if !g.is_empty() && !f.is_empty() && *dir == photos::DIR && !name.is_empty() => {
                Class::Photo(facts(g, f), format!("{dir}/{name}"))
            }
            [g, f, name] if !g.is_empty() && !f.is_empty() && photo_before(name) => {
                Class::Photo(facts(g, f), (*name).to_owned())
            }
            _ => Class::Stray,
        };
    }
    // an archived file of the device content in the assets: its catalogue
    if let Some(rel) = path.strip_prefix(DEVICE_CONTENT)
        && (rel.contains("/original/") || rel.contains("/memory/"))
    {
        return Class::DeviceContent(format!("{DEVICE_CONTENT}{CONTENT_CATALOGUE}"));
    }
    // a file of the built-in sounds, where they are or where they were: their manifest in their folder
    if let Some((root, name)) = [SOUNDS, SOUNDS_IN_DATA, SOUNDS_BEFORE]
        .into_iter()
        .find_map(|root| Some((root, path.strip_prefix(root)?)))
        && !matches!(name, SOUNDS_MANIFEST | "CREDITS.md" | "README.md")
    {
        return Class::Sound(format!("{root}{SOUNDS_MANIFEST}"));
    }
    // a skin package's file, where the packages are or where they were: its manifest beside it
    let Some(root) = [SKINS, SKINS_IN_DATA, SKINS_BEFORE]
        .into_iter()
        .find(|root| path.starts_with(root))
    else {
        return Class::Other;
    };
    let parts: Vec<&str> = path[root.len()..].split('/').collect();
    match parts.as_slice() {
        [id, name] if !id.is_empty() && *name != ngfxe_skin::v5::MANIFEST => Class::Skin(
            format!("{root}{id}/{}", ngfxe_skin::v5::MANIFEST),
            format!("{}{SKINS_ATTRIBUTION}", root.strip_suffix("skins/").unwrap_or(root)),
        ),
        _ => Class::Other,
    }
}

/// A catalog photo in a product folder against its folder's record (`name` its path from the folder): the file itself
/// in plain git, never a Git LFS pointer (`photo-lfs`, `lead-copy-lfs`), its digest and size the record's
/// (`photo-record`).
pub(super) fn photo(name: &str, data: &[u8], rec: &[photos::RecordedFile], rule: &str) -> Verdict {
    if let Some((oid, _)) = lfs_pointer(data) {
        return Verdict::Refused(format!(
            "photo-lfs: a Git LFS pointer (to {oid}): no file of the catalog is stored with Git LFS — commit the \
             display copy itself, a WebP in plain git"
        ));
    }
    let Some(r) = rec.iter().find(|r| r.name == name) else {
        return Verdict::Refused(format!(
            "photo-record: its folder's facts.yaml does not record it (`photos`: no `file` is `{name}`)"
        ));
    };
    let Some(want) = &r.sha256 else {
        return Verdict::Refused(format!("photo-record: its facts.yaml records no digest of `{name}`"));
    };
    let sha = sha256_hex(data).to_string();
    if sha == *want && r.bytes.is_none_or(|b| b == data.len() as u64) {
        Verdict::Allowed(rule.to_owned())
    } else {
        Verdict::Refused(format!(
            "photo-record: its SHA-256 {sha} ({} bytes) is not the one its facts.yaml records ({want}, {} bytes)",
            data.len(),
            r.bytes.map_or_else(|| "no size".to_owned(), |b| b.to_string())
        ))
    }
}

/// A catalog photo of the Git LFS era against its folder's record: `name` its path from the folder;
/// the lead's display copy ordinary git, every other file a pointer to the recorded object where git stores it.
pub(super) fn photo_in_lfs(name: &str, data: &[u8], rec: &[photos::RecordedFile], stored: bool, rule: &str) -> Verdict {
    let Some(r) = rec.iter().find(|r| r.name == name) else {
        return Verdict::Refused(format!(
            "photo-record: its folder's facts.yaml does not record it (`photos`: no `file` or `original` is `{name}`)"
        ));
    };
    let Some(want) = &r.sha256 else {
        return Verdict::Refused(format!("photo-record: its facts.yaml records no digest of `{name}`"));
    };
    let pointer = lfs_pointer(data);
    if !r.lfs {
        // the lead's display copy, ordinary git
        if let Some((oid, _)) = pointer {
            return Verdict::Refused(format!(
                "lead-copy-lfs: a Git LFS pointer (to {oid}): the lead's display copy is ordinary git (.gitattributes unsets \
                 the filter for `{}/{}.*`) — add it again as a file",
                photos::DIR,
                photos::LEAD
            ));
        }
        let sha = sha256_hex(data).to_string();
        return if sha == *want {
            Verdict::Allowed(rule.to_owned())
        } else {
            Verdict::Refused(format!(
                "photo-record: its SHA-256 {sha} is not the one its facts.yaml records ({want})"
            ))
        };
    }
    let Some(bytes) = r.bytes else {
        return Verdict::Refused(format!("photo-record: its facts.yaml records no size of `{name}`"));
    };
    match pointer {
        Some((oid, size)) if oid == *want && size == bytes => Verdict::Allowed(rule.to_owned()),
        Some((oid, size)) => Verdict::Refused(format!(
            "photo-lfs: its Git LFS pointer names {oid} ({size} bytes), not the file its facts.yaml records ({want}, \
             {bytes} bytes)"
        )),
        None if stored => Verdict::Refused(format!(
            "photo-lfs: not a Git LFS pointer: git stores a catalog picture's original, and every display copy but the \
             lead's, with Git LFS (.gitattributes) — set the filter up (`git lfs install --local --skip-repo`) and add \
             {name} again"
        )),
        None => {
            let sha = sha256_hex(data).to_string();
            if sha == *want && data.len() as u64 == bytes {
                Verdict::Allowed(rule.to_owned())
            } else {
                Verdict::Refused(format!(
                    "photo-record: its SHA-256 {sha} ({} bytes) is not the one its facts.yaml records ({want}, {bytes} bytes)",
                    data.len()
                ))
            }
        }
    }
}

/// Every object of a JSON value with the key it is under (`""` at the top and in a list's items), depth first.
fn objects<'v>(
    v: &'v serde_json::Value,
    key: &'v str,
    out: &mut Vec<(&'v str, &'v serde_json::Map<String, serde_json::Value>)>,
) {
    match v {
        serde_json::Value::Object(o) => {
            out.push((key, o));
            for (k, x) in o {
                objects(x, k, out);
            }
        }
        serde_json::Value::Array(a) => {
            for x in a {
                objects(x, key, out);
            }
        }
        _ => {}
    }
}

/// Whether an object names the file `name` with the SHA-256 `sha` and, where it gives them, `len` bytes.
fn names_with(
    o: &serde_json::Map<String, serde_json::Value>,
    name: &str,
    sha: &str,
    len: u64,
    bytes_needed: bool,
) -> bool {
    o.get("file").and_then(serde_json::Value::as_str) == Some(name)
        && o.get("sha256").and_then(serde_json::Value::as_str) == Some(sha)
        && match o.get("bytes").and_then(serde_json::Value::as_u64) {
            Some(b) => b == len,
            None => !bytes_needed,
        }
}

/// Whether the assets' attribution (`ATTRIBUTION.tsv`: its columns path, sha256, bytes first) has the row `rel` with
/// the SHA-256 `sha` and `len` bytes.
fn attributed(attribution: &[u8], rel: &str, sha: &str, len: u64) -> bool {
    let len = len.to_string();
    String::from_utf8_lossy(attribution).lines().any(|l| {
        let mut cells = l.split('\t');
        cells.next() == Some(rel) && cells.next() == Some(sha) && cells.next() == Some(len.as_str())
    })
}

/// A skin package's file against its records: a picture any object of its manifest names with its bytes and SHA-256
/// (read as JSON whatever its format), or its row of the assets' attribution (`skins/<id>/<file>`; an `ngfxe.skin/5`
/// manifest records neither), passes under the cutouts' rule. **A skin package holds no original**: a file the
/// manifest names as one is refused (`skin-original-held` where an older manifest says it is held outside,
/// `skin-original` otherwise) but those committed before the rule (`originals.before`, by SHA-256). A file no record
/// vouches for is left to the hand rules.
pub(super) fn skin(
    path: &str,
    data: &[u8],
    manifest: Option<&[u8]>,
    attribution: Option<&[u8]>,
    rules: &policy::DerivedSkins,
) -> Verdict {
    let name = name_of(path);
    let sha = sha256_hex(data).to_string();
    let len = data.len() as u64;
    let value: Option<serde_json::Value> = manifest.and_then(|m| serde_json::from_slice(m).ok());
    let mut all = Vec::new();
    if let Some(v) = &value {
        objects(v, "", &mut all);
    }
    let named = |o: &serde_json::Map<String, serde_json::Value>| {
        o.get("file").and_then(serde_json::Value::as_str) == Some(name)
    };
    if let Some((_, o)) = all.iter().find(|(k, o)| *k == "original" && named(o)) {
        return if let Some(held) = o.get("held").and_then(serde_json::Value::as_str) {
            Verdict::Refused(format!(
                "skin-original-held: {name} is an original its manifest holds outside the repository (`held`: {held}): the commit \
                 holds no copy of it — take the file out of the commit"
            ))
        } else if names_with(o, name, &sha, len, false) && rules.originals.before.contains(&sha) {
            Verdict::Allowed(rules.originals.rule.clone())
        } else {
            Verdict::Refused(format!(
                "skin-original: a skin package holds no original: put {name} outside the repository, in the \
                 originals folder (skins/<package>/<look>-<view>-original.<ext>), give its `sha256` and `size` in \
                 its picture's `original`, and take the file out of the commit"
            ))
        };
    }
    if all
        .iter()
        .any(|(k, o)| *k != "original" && names_with(o, name, &sha, len, true))
    {
        return Verdict::Allowed(rules.picture.clone());
    }
    let rel = path
        .rsplit_once("/skins/")
        .map_or_else(|| path.to_owned(), |(_, below)| format!("skins/{below}"));
    if attribution.is_some_and(|a| attributed(a, &rel, &sha, len)) {
        return Verdict::Allowed(rules.picture.clone());
    }
    Verdict::Unrecorded
}

/// A file of the built-in sounds against their manifest: an Opus file or its far end's frames the manifest records with
/// these bytes and this SHA-256 passes under the sounds' rule; any other file of the folder is refused (`sound-record`)
/// — a sound with no record has no credit.
pub(super) fn sound(path: &str, data: &[u8], manifest: Option<&[u8]>, rules: &policy::DerivedSounds) -> Verdict {
    // where the sounds are or where they were: their manifest in the same folder
    let (root, name) = [SOUNDS, SOUNDS_IN_DATA, SOUNDS_BEFORE]
        .into_iter()
        .find_map(|root| Some((root, path.strip_prefix(root)?)))
        .unwrap_or((SOUNDS, path));
    let manifest_path = format!("{root}{SOUNDS_MANIFEST}");
    let Some(text) = manifest else {
        return Verdict::Refused(format!("sound-record: {manifest_path} is not there to record {path}"));
    };
    let m = match ngfxe_sounds::manifest::Manifest::parse(&String::from_utf8_lossy(text)) {
        Ok(m) => m,
        Err(e) => return Verdict::Refused(format!("sound-record: {manifest_path} does not parse: {e}")),
    };
    let sha = sha256_hex(data).to_string();
    let recorded = m.items.iter().any(|i| {
        (i.file == name && i.sha256 == sha && i.bytes == data.len() as u64)
            || i.frames
                .iter()
                .any(|f| f.file == name && f.sha256 == sha && f.bytes == data.len() as u64)
    });
    if recorded {
        Verdict::Allowed(rules.rule.clone())
    } else {
        Verdict::Refused(format!(
            "sound-record: a file of the built-in sounds that {manifest_path} does not record with these bytes and this \
             SHA-256 ({sha}, {} bytes): every sound is recorded with its credit (`cargo xtask sounds build`)",
            data.len()
        ))
    }
}

/// One row of the device content's catalogue as the guard reads it: its kind's folder (`content`), its place below
/// that folder, its SHA-256 and its size.
struct ContentRow {
    kind: String,
    below: String,
    sha256: String,
    size: String,
}

/// An archived file of the device content against its catalogue (`catalogue.tsv`: `content`, `accessory`, `app`,
/// `file`, `size`, `sha256` among its columns; `content` is the kind's folder, `app` is `-` for a memory image): a file
/// the catalogue records in its place (`<content>/<accessory>/apps/<app>/original/<file>`, or
/// `<content>/<accessory>/memory/<file>`) with these bytes and SHA-256 passes; any other is refused (`content-record`:
/// an archived file with no record has no provenance), a file outside its kind's folder in those words.
pub(super) fn device_content(path: &str, data: &[u8], catalogue: Option<&[u8]>, rule: &str) -> Verdict {
    let rel = path.strip_prefix(DEVICE_CONTENT).unwrap_or(path);
    let Some(text) = catalogue else {
        return Verdict::Refused(format!(
            "content-record: {DEVICE_CONTENT}{CONTENT_CATALOGUE} is not there to record {path}"
        ));
    };
    let text = String::from_utf8_lossy(text);
    let mut lines = text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty());
    let header: Vec<&str> = lines.next().unwrap_or_default().split('\t').collect();
    let col = |name: &str| header.iter().position(|h| *h == name);
    let (Some(content), Some(acc), Some(app), Some(file), Some(size), Some(sha)) = (
        col("content"),
        col("accessory"),
        col("app"),
        col("file"),
        col("size"),
        col("sha256"),
    ) else {
        return Verdict::Refused(format!(
            "content-record: {DEVICE_CONTENT}{CONTENT_CATALOGUE} has no content, accessory, app, file, size and sha256 columns"
        ));
    };
    let rows: Vec<ContentRow> = lines
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let at = |i: usize| f.get(i).copied().unwrap_or_default().trim().to_owned();
            let below = if at(app) == "-" {
                format!("{}/memory/{}", at(acc), at(file))
            } else {
                format!("{}/apps/{}/original/{}", at(acc), at(app), at(file))
            };
            ContentRow {
                kind: at(content),
                below,
                sha256: at(sha),
                size: at(size),
            }
        })
        .collect();
    // the kinds' folders the rows name, each one folder's name
    let mut kinds: Vec<&str> = rows
        .iter()
        .map(|r| r.kind.as_str())
        .filter(|k| !k.is_empty() && !matches!(*k, "." | "..") && !k.contains(['/', '\\']))
        .collect();
    kinds.sort_unstable();
    kinds.dedup();
    let (kind, below) = rel.split_once('/').unwrap_or(("", rel));
    if !kinds.contains(&kind) {
        let named: Vec<String> = kinds.iter().map(|k| format!("{k}/")).collect();
        return Verdict::Refused(format!(
            "content-record: an archived file of the device content outside every kind's folder {DEVICE_CONTENT}{CONTENT_CATALOGUE} \
             names ({}): each archived file is in the folder its row's `content` names",
            named.join(", ")
        ));
    }
    let (digest, bytes) = (sha256_hex(data).to_string(), data.len().to_string());
    let same = |r: &ContentRow| r.below == below && r.sha256 == digest && r.size == bytes;
    if rows.iter().any(|r| r.kind == kind && same(r)) {
        Verdict::Allowed(rule.to_owned())
    } else if let Some(r) = rows.iter().find(|r| same(r)) {
        Verdict::Refused(format!(
            "content-record: an archived file of the device content outside its kind's folder: \
             {DEVICE_CONTENT}{CONTENT_CATALOGUE} records it in `{}/`, it is in `{kind}/`",
            r.kind
        ))
    } else {
        Verdict::Refused(format!(
            "content-record: an archived file of the device content that {DEVICE_CONTENT}{CONTENT_CATALOGUE} does not \
             record with these bytes and this SHA-256 ({digest}, {} bytes)",
            data.len()
        ))
    }
}
