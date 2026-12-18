// SPDX-License-Identifier: MPL-2.0

//! What a file is to the records (`classify`: a catalog photo by its place and name, a skin package's file, a
//! built-in sound's, an archived file of the device content, a file of the test media), and each judged against its
//! record: a catalog photo (`photo`, and `photo_in_lfs` for the Git LFS era), a skin's file by its class (`skin`), a
//! sound (`sound`), an archived file (`device_content`), a test medium (`test_media`).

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
    // an archived file of the device content in the assets: the record of its folder
    if let Some(rel) = path.strip_prefix(DEVICE_CONTENT)
        && (rel.contains("/original/") || rel.contains("/memory/"))
    {
        return crate::checks::device_content::record_of(rel).map_or(Class::ContentStray, |r| {
            Class::DeviceContent(format!("{DEVICE_CONTENT}{r}"))
        });
    }
    // a file of the test media in the assets: their record, the record and the readme apart
    if let Some(name) = path.strip_prefix(TEST_MEDIA)
        && !matches!(name, TEST_MEDIA_RECORD | "README.md")
    {
        return Class::TestMedia(format!("{TEST_MEDIA}{TEST_MEDIA_RECORD}"));
    }
    // a file of the built-in sounds, where they are or where they were: their manifest in their folder
    if let Some((root, name)) = [SOUNDS, SOUNDS_IN_DATA, SOUNDS_BEFORE]
        .into_iter()
        .find_map(|root| Some((root, path.strip_prefix(root)?)))
        && name != sounds_manifest(root)
        && !matches!(name, "CREDITS.md" | "README.md")
    {
        return Class::Sound(format!("{root}{}", sounds_manifest(root)));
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

/// Whether the assets' attribution (`ATTRIBUTION.yaml`: an entry per file in its `files`, each with its `path`,
/// `sha256` and `bytes`) has the entry `rel` with the SHA-256 `sha` and `len` bytes. An attribution that does not read
/// vouches for nothing.
fn attributed(attribution: &[u8], rel: &str, sha: &str, len: u64) -> bool {
    let Ok(doc) = ngfxe_yaml::parse(&String::from_utf8_lossy(attribution)) else {
        return false;
    };
    doc.get("files")
        .map(ngfxe_yaml::Value::items)
        .unwrap_or_default()
        .iter()
        .any(|e| {
            e.text("path") == rel
                && e.text("sha256") == sha
                && e.int("bytes").and_then(|b| u64::try_from(b).ok()) == Some(len)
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

/// The sounds' manifest in a folder they are or were in (`root`): today's YAML in the assets, the JSON where they
/// were before.
fn sounds_manifest(root: &str) -> &'static str {
    if root == SOUNDS {
        SOUNDS_MANIFEST
    } else {
        SOUNDS_MANIFEST_BEFORE
    }
}

/// The files a sounds manifest records: every stored file (an Opus file, its far end's frames) with its bytes and
/// SHA-256, and the earlier sets it extends by their SHA-256; today's YAML, read by `ngfxe-sounds`, or the JSON of
/// before (`json`), read for those fields alone.
type SoundFiles = (Vec<(String, u64, String)>, Vec<String>);

/// [`SoundFiles`] of a manifest's text.
fn sound_files(text: &str, json: bool) -> Result<SoundFiles, String> {
    if !json {
        let m = ngfxe_sounds::manifest::Manifest::parse(text)?;
        let files = m
            .items
            .iter()
            .flat_map(|i| {
                std::iter::once((i.file.clone(), i.bytes, i.sha256.clone()))
                    .chain(i.frames.iter().map(|f| (f.file.clone(), f.bytes, f.sha256.clone())))
            })
            .collect();
        return Ok((files, m.extends));
    }
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let file = |o: &serde_json::Value| {
        (
            o["file"].as_str().unwrap_or_default().to_owned(),
            o["bytes"].as_u64().unwrap_or_default(),
            o["sha256"].as_str().unwrap_or_default().to_owned(),
        )
    };
    let none = Vec::new();
    let items = v["items"].as_array().unwrap_or(&none);
    let files = items
        .iter()
        .flat_map(|i| std::iter::once(file(i)).chain(i["frames"].as_array().unwrap_or(&none).iter().map(file)))
        .collect();
    let extends = v["extends"]
        .as_array()
        .unwrap_or(&none)
        .iter()
        .filter_map(|e| e.as_str().map(str::to_owned))
        .collect();
    Ok((files, extends))
}

/// A file of the built-in sounds against their manifest: an Opus file or its far end's frames the manifest records with
/// these bytes and this SHA-256 passes under the sounds' rule, and so does the record of an earlier set the manifest
/// extends, kept in its history under its own SHA-256 (`history/<sha256>.json`); any other file of the folder is
/// refused (`sound-record`) — a sound with no record has no credit.
pub(super) fn sound(path: &str, data: &[u8], manifest: Option<&[u8]>, rules: &policy::DerivedSounds) -> Verdict {
    // where the sounds are or where they were: their manifest in the same folder
    let (root, name) = [SOUNDS, SOUNDS_IN_DATA, SOUNDS_BEFORE]
        .into_iter()
        .find_map(|root| Some((root, path.strip_prefix(root)?)))
        .unwrap_or((SOUNDS, path));
    let manifest_name = sounds_manifest(root);
    let manifest_path = format!("{root}{manifest_name}");
    let Some(text) = manifest else {
        return Verdict::Refused(format!("sound-record: {manifest_path} is not there to record {path}"));
    };
    let files = match sound_files(&String::from_utf8_lossy(text), manifest_name == SOUNDS_MANIFEST_BEFORE) {
        Ok(f) => f,
        Err(e) => return Verdict::Refused(format!("sound-record: {manifest_path} does not parse: {e}")),
    };
    let sha = sha256_hex(data).to_string();
    let (files, extends) = files;
    let kept = name
        .strip_prefix(ngfxe_sounds::manifest::HISTORY)
        .and_then(|n| n.strip_prefix('/'))
        .and_then(|n| n.strip_suffix(".json"))
        .is_some_and(|h| h == sha && extends.contains(&sha));
    let recorded = kept
        || files
            .iter()
            .any(|(file, bytes, digest)| file == name && *digest == sha && *bytes == data.len() as u64);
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

/// An archived file of the device content against the record of its folder (`record`: its path and text, where it is
/// there): the application's `app.yaml` for a file of its `original/`, the cover's `cover.yaml` for a file of its
/// `memory/` ([`crate::checks::device_content::files_of`]). A file the record names at its place with these bytes and
/// SHA-256 passes; any other is refused (`content-record`: an archived file with no record has no provenance).
pub(super) fn device_content(path: &str, data: &[u8], record: Option<(&str, &[u8])>, rule: &str) -> Verdict {
    let rel = path.strip_prefix(DEVICE_CONTENT).unwrap_or(path);
    let Some((record, text)) = record else {
        let record = crate::checks::device_content::record_of(rel).unwrap_or_default();
        return Verdict::Refused(format!(
            "content-record: {DEVICE_CONTENT}{record} is not there to record {path}"
        ));
    };
    let below = record.strip_prefix(DEVICE_CONTENT).unwrap_or(record);
    let files = match crate::checks::device_content::files_of(below, &String::from_utf8_lossy(text)) {
        Ok(files) => files,
        Err(e) => return Verdict::Refused(format!("content-record: {record} cannot be read: {e}")),
    };
    let digest = sha256_hex(data).to_string();
    if files
        .iter()
        .any(|f| f.path == rel && f.sha256 == digest && f.size == data.len() as u64)
    {
        Verdict::Allowed(rule.to_owned())
    } else {
        Verdict::Refused(format!(
            "content-record: an archived file of the device content that {record} does not record with these bytes \
             and this SHA-256 ({digest}, {} bytes)",
            data.len()
        ))
    }
}

/// A file of the test media against their record (`test-media.yaml`, read by [`crate::checks::test_media::files_of`]):
/// a file the record names with these bytes and SHA-256 passes; any other is refused (`test-media-record`: a file the
/// project did not record has no recipe).
pub(super) fn test_media(path: &str, data: &[u8], record: Option<&[u8]>, rule: &str) -> Verdict {
    let name = path.strip_prefix(TEST_MEDIA).unwrap_or(path);
    let Some(text) = record else {
        return Verdict::Refused(format!(
            "test-media-record: {TEST_MEDIA}{TEST_MEDIA_RECORD} is not there to record {path}"
        ));
    };
    let files = match crate::checks::test_media::files_of(&String::from_utf8_lossy(text)) {
        Ok(files) => files,
        Err(e) => {
            return Verdict::Refused(format!(
                "test-media-record: {TEST_MEDIA}{TEST_MEDIA_RECORD} cannot be read: {e}"
            ));
        }
    };
    let digest = sha256_hex(data).to_string();
    if files
        .iter()
        .any(|m| m.file == name && m.bytes == data.len() as u64 && m.sha256 == digest)
    {
        Verdict::Allowed(rule.to_owned())
    } else {
        Verdict::Refused(format!(
            "test-media-record: a file of the test media that {TEST_MEDIA}{TEST_MEDIA_RECORD} does not record with these \
             bytes and this SHA-256 ({digest}, {} bytes)",
            data.len()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sound's file is judged by the manifest of its folder's time: today's YAML in the assets, the JSON where the
    /// sounds were before; neither manifest is itself a sound's file.
    #[test]
    fn a_sound_is_judged_by_its_folders_manifest() {
        let rule = policy::DerivedSounds {
            rule: "test-sounds".to_owned(),
        };
        let allowed = Verdict::Allowed("test-sounds".to_owned());
        // today's: a stored file of the set, by the assets' YAML
        let root = crate::util::tree::repo_root();
        let manifest = std::fs::read(root.join(format!("{SOUNDS}{SOUNDS_MANIFEST}"))).expect("the manifest");
        let item = ngfxe_sounds::ITEMS.first().expect("an item");
        let data = std::fs::read(root.join(format!("{SOUNDS}{}", item.file))).expect("its file");
        let path = format!("{SOUNDS}{}", item.file);
        assert!(matches!(classify(&path), Class::Sound(m) if m == format!("{SOUNDS}sounds.yaml")));
        assert_eq!(sound(&path, &data, Some(&manifest), &rule), allowed);
        assert!(matches!(
            sound(&path, b"another", Some(&manifest), &rule),
            Verdict::Refused(w) if w.starts_with("sound-record")
        ));
        // before the assets: the JSON beside the file
        let old = b"OggS a sound";
        let json = format!(
            "{{\"schema\": \"ngfxe.sounds/1\", \"items\": [{{\"file\": \"radio/a.opus\", \"bytes\": {}, \"sha256\": \
             \"{}\", \"frames\": []}}]}}",
            old.len(),
            sha256_hex(old)
        );
        let path = format!("{SOUNDS_IN_DATA}radio/a.opus");
        assert!(matches!(classify(&path), Class::Sound(m) if m == format!("{SOUNDS_IN_DATA}sounds.json")));
        assert_eq!(sound(&path, old, Some(json.as_bytes()), &rule), allowed);
        // the manifests are records, not sounds
        for m in [format!("{SOUNDS}sounds.yaml"), format!("{SOUNDS_IN_DATA}sounds.json")] {
            assert!(matches!(classify(&m), Class::Other), "{m}");
        }
    }
}
