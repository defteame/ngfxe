// SPDX-License-Identifier: MPL-2.0

//! The device content's records (`modules/ngfxe-assets/device-content/`), in ngfxe-yaml's subset: a cover's
//! `cover.yaml` (its type, name, phones, functions and sources, and its memory image where one is archived) and an
//! application's `app.yaml` (where its files were found, each file, the attributes of its JADs, what was read of it).
//!
//! An archived file is named by the record of its folder ([`record_of`]): a file under `<kind>/<cover>/apps/<app>/
//! original/` by that application's `app.yaml` (`files`), a file under `<kind>/<cover>/memory/` by the cover's
//! `cover.yaml` (`memory`), each with its size and SHA-256 ([`files_of`]). Where it was found is the record's: an
//! application's files are members of the download its `source` names, each at `<url>!/<name>`. A record is held to
//! its schema in `schemas/`, to its place (its folder's names) and to its canonical text ([`problems_of`]).

use std::path::Path;

use ngfxe_yaml::{self as yaml, Strings, Value};

/// The device content's folder in the assets.
pub(crate) const DIR: &str = "device-content";
/// A cover's record, in its folder.
pub(crate) const COVER: &str = "cover.yaml";
/// An application's record, in its folder.
pub(crate) const APP: &str = "app.yaml";
/// A cover's record's schema, in `schemas/`.
pub(crate) const COVER_SCHEMA: &str = "ngfxe.device-content.cover-1.schema.json";
/// An application's record's schema, in `schemas/`.
pub(crate) const APP_SCHEMA: &str = "ngfxe.device-content.app-1.schema.json";
/// Where an archived file's place is said, for the findings.
pub(crate) const LAYOUT: &str = "<kind>/<cover>/apps/<app>/original/<file> or <kind>/<cover>/memory/<file>";

/// An archived file as its record names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Archived {
    /// Its path from the device content's folder.
    pub(crate) path: String,
    /// `jad`, `jar`, `memory` or `other`.
    pub(crate) kind: String,
    pub(crate) size: u64,
    pub(crate) sha256: String,
    /// Where it was found.
    pub(crate) source_url: String,
    /// The archive's copy, where there is one.
    pub(crate) archived_url: Option<String>,
    /// The date it was fetched, `YYYY-MM-DD`.
    pub(crate) retrieved: String,
    /// Its application's vendor; `None` for a cover's memory image.
    pub(crate) vendor: Option<String>,
}

/// Whether `part` is one folder's or file's name: a place made of such names stays in its folder.
fn one_name(part: &str) -> bool {
    !part.is_empty() && !matches!(part, "." | "..") && !part.contains(['/', '\\'])
}

/// The record that names an archived file (`rel`, its path from the device content's folder), as a path from that
/// folder: the application's `app.yaml` for a file of its `original/`, the cover's `cover.yaml` for a file of its
/// `memory/`; `None` where the file is not at such a place ([`LAYOUT`]).
pub(crate) fn record_of(rel: &str) -> Option<String> {
    let parts: Vec<&str> = rel.split('/').collect();
    if !parts.iter().all(|p| one_name(p)) {
        return None;
    }
    match parts.as_slice() {
        [kind, cover, "apps", app, "original", _] => Some(format!("{kind}/{cover}/apps/{app}/{APP}")),
        [kind, cover, "memory", _] => Some(format!("{kind}/{cover}/{COVER}")),
        _ => None,
    }
}

/// Whether `rel` (a path from the device content's folder) is a record at its place: `<kind>/<cover>/cover.yaml` or
/// `<kind>/<cover>/apps/<app>/app.yaml`.
pub(crate) fn is_record(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    parts.iter().all(|p| one_name(p)) && matches!(parts.as_slice(), [_, _, COVER] | [_, _, "apps", _, APP])
}

/// Whether a file's name (the last part of a path) is a record's.
pub(crate) fn is_record_name(name: &str) -> bool {
    matches!(name, COVER | APP)
}

/// The files a record (`record`, its path from the device content's folder, at its place) names, read from its text.
///
/// # Errors
/// The text is not ngfxe-yaml's subset, or an entry lacks what a file needs (its name, a size, a SHA-256, where it was
/// found).
pub(crate) fn files_of(record: &str, text: &str) -> Result<Vec<Archived>, String> {
    let v = yaml::parse(text)?;
    let folder = record.rsplit_once('/').map_or("", |(d, _)| d);
    let string = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    let size = |v: &Value| v.int("size").and_then(|n| u64::try_from(n).ok());
    let mut out = Vec::new();
    if record.ends_with(&format!("/{APP}")) {
        let source = v.get("source").ok_or("no `source`")?;
        let url = string(source, "url").ok_or("no `source.url`")?;
        let archived = string(source, "archived_url");
        let retrieved = string(&v, "retrieved").ok_or("no `retrieved`")?;
        let vendor = string(&v, "vendor").ok_or("no `vendor`")?;
        for (i, f) in v.get("files").map(Value::items).unwrap_or_default().iter().enumerate() {
            let name = string(f, "name").filter(|n| one_name(n));
            let (Some(name), Some(kind), Some(size), Some(sha256)) =
                (name, string(f, "kind"), size(f), string(f, "sha256"))
            else {
                return Err(format!("files[{i}]: no file's `name`, `kind`, `size` or `sha256`"));
            };
            out.push(Archived {
                path: format!("{folder}/original/{name}"),
                kind,
                size,
                sha256,
                source_url: format!("{url}!/{name}"),
                archived_url: archived.as_ref().map(|a| format!("{a}!/{name}")),
                retrieved: retrieved.clone(),
                vendor: Some(vendor.clone()),
            });
        }
    } else {
        for (i, m) in v.get("memory").map(Value::items).unwrap_or_default().iter().enumerate() {
            let file = string(m, "file").filter(|n| one_name(n));
            let (Some(file), Some(url), Some(retrieved), Some(size), Some(sha256)) = (
                file,
                string(m, "url"),
                string(m, "retrieved"),
                size(m),
                string(m, "sha256"),
            ) else {
                return Err(format!(
                    "memory[{i}]: no file's `file`, `url`, `retrieved`, `size` or `sha256`"
                ));
            };
            out.push(Archived {
                path: format!("{folder}/memory/{file}"),
                kind: "memory".to_owned(),
                size,
                sha256,
                source_url: url,
                archived_url: string(m, "archived_url"),
                retrieved,
                vendor: None,
            });
        }
    }
    Ok(out)
}

/// A record's text in its canonical form: ngfxe-yaml's subset, a string a paragraph where it is too long for its line.
///
/// # Errors
/// The text is not ngfxe-yaml's subset.
pub(crate) fn canonical(text: &str) -> Result<String, String> {
    Ok(yaml::emit_with(&yaml::parse(text)?, Strings::ByWidth))
}

/// What is wrong with a record (`record`, its path from the device content's folder, at its place) whose text is
/// `text`: what its schema refuses, a name that is not its folder's (a cover's `id`, an application's `slug` and
/// `accessory`), a text not in its canonical form.
///
/// # Errors
/// Its schema cannot be read.
pub(crate) fn problems_of(root: &Path, record: &str, text: &str) -> anyhow::Result<Vec<String>> {
    let v = match yaml::parse(text) {
        Ok(v) => v,
        Err(e) => return Ok(vec![format!("not ngfxe-yaml's subset: {e}")]),
    };
    let parts: Vec<&str> = record.split('/').collect();
    let (schema, names): (&str, Vec<(&str, &str)>) = match parts.as_slice() {
        [_, cover, "apps", app, _] => (APP_SCHEMA, vec![("slug", *app), ("accessory", *cover)]),
        [_, cover, _] => (COVER_SCHEMA, vec![("id", *cover)]),
        _ => return Ok(vec![format!("not at a record's place ({LAYOUT})")]),
    };
    let mut out: Vec<String> = crate::util::schema::validate(
        &crate::util::schema::load(root, schema)?,
        &crate::util::schema::json_of(&v),
    )
    .into_iter()
    .map(|p| format!("{p} ({}/{schema})", crate::util::schema::DIR))
    .collect();
    for (key, folder) in names {
        let given = v.text(key);
        if given != folder {
            out.push(format!("`{key}` is `{given}`; its folder's name is `{folder}`"));
        }
    }
    if let Err(e) = files_of(record, text) {
        out.push(e);
    }
    if yaml::emit_with(&v, Strings::ByWidth) != text {
        out.push("not in its canonical form (run `cargo xtask assets attribution`)".to_owned());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP_TEXT: &str = "name: \"ZZ\"\nslug: \"zz-app\"\naccessory: \"zz-cover\"\nrole: \"application\"\n\
                            vendor: \"Nokia\"\nversion: \"1.0\"\nretrieved: \"2026-01-01\"\n\nsource:\n  \
                            url: \"http://a.example/zz.zip\"\n  archived_url: null\n  how_found: \"by hand\"\n\n\
                            files:\n  - name: \"zz.jar\"\n    kind: \"jar\"\n    size: 10\n    sha256: \"ab\"\n";

    #[test]
    fn an_archived_file_is_named_by_the_record_of_its_folder() {
        assert_eq!(
            record_of("xpresson-shell-apps/zz-cover/apps/zz-app/original/zz.jar").as_deref(),
            Some("xpresson-shell-apps/zz-cover/apps/zz-app/app.yaml")
        );
        assert_eq!(
            record_of("xpresson-shell-apps/zz-cover/memory/zz.bin").as_deref(),
            Some("xpresson-shell-apps/zz-cover/cover.yaml")
        );
        // out of the layout: no kind's folder, a folder too deep, a part that is no name
        for rel in [
            "zz-cover/apps/zz-app/original/zz.jar",
            "xpresson-shell-apps/zz-cover/apps/zz-app/original/x/zz.jar",
            "xpresson-shell-apps/zz-cover/apps/../original/zz.jar",
            "zz.jar",
        ] {
            assert_eq!(record_of(rel), None, "{rel}");
        }
        assert!(is_record("xpresson-shell-apps/zz-cover/cover.yaml"));
        assert!(is_record("xpresson-shell-apps/zz-cover/apps/zz-app/app.yaml"));
        assert!(!is_record("zz-cover/apps/zz-app/app.yaml"));
        assert!(!is_record("xpresson-shell-apps/cover.yaml"));
    }

    #[test]
    fn an_applications_files_are_members_of_its_download() {
        let files = files_of("zz-kind/zz-cover/apps/zz-app/app.yaml", APP_TEXT).unwrap();
        assert_eq!(files.len(), 1, "{files:?}");
        let f = &files[0];
        assert_eq!(f.path, "zz-kind/zz-cover/apps/zz-app/original/zz.jar");
        assert_eq!((f.kind.as_str(), f.size, f.sha256.as_str()), ("jar", 10, "ab"));
        assert_eq!(f.source_url, "http://a.example/zz.zip!/zz.jar");
        assert_eq!((f.archived_url.as_deref(), f.vendor.as_deref()), (None, Some("Nokia")));
        let archived = APP_TEXT.replace("archived_url: null", "archived_url: \"http://archive.example/zz.zip\"");
        let files = files_of("zz-kind/zz-cover/apps/zz-app/app.yaml", &archived).unwrap();
        assert_eq!(
            files[0].archived_url.as_deref(),
            Some("http://archive.example/zz.zip!/zz.jar")
        );
        // a name that would leave the folder, or no size: refused
        for bad in [
            APP_TEXT.replace("\"zz.jar\"", "\"../zz.jar\""),
            APP_TEXT.replace("    size: 10\n", ""),
        ] {
            assert!(
                files_of("zz-kind/zz-cover/apps/zz-app/app.yaml", &bad).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_covers_memory_image_is_named_by_its_record() {
        let text = "id: \"zz-cover\"\n\nmemory:\n  - file: \"zz.bin\"\n    url: \"http://a.example/zz.bin\"\n    \
                    archived_url: null\n    retrieved: \"2026-01-01\"\n    size: 20\n    sha256: \"cd\"\n";
        let files = files_of("zz-kind/zz-cover/cover.yaml", text).unwrap();
        assert_eq!(files.len(), 1, "{files:?}");
        assert_eq!(files[0].path, "zz-kind/zz-cover/memory/zz.bin");
        assert_eq!((files[0].kind.as_str(), files[0].vendor.as_ref()), ("memory", None));
        // a cover with no memory image names none
        assert!(
            files_of("zz-kind/zz-cover/cover.yaml", "id: \"zz-cover\"\n")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_record_is_held_to_its_schema_its_folder_and_its_canonical_form() {
        let root = crate::util::tree::repo_root();
        let at = "zz-kind/zz-cover/apps/zz-app/app.yaml";
        let full = APP_TEXT.replace(
            "    sha256: \"ab\"\n",
            &format!(
                "    sha256: \"{}\"\n\njad_shared: []\n\nfacts:\n  signed: false\n  certificate: \"none\"\n  \
                 lcif: \"none\"\n  notes: \"none\"\n",
                "a".repeat(64)
            ),
        );
        assert_eq!(problems_of(&root, at, &full).unwrap(), Vec::<String>::new());
        // another folder's slug; a key the schema has not; a text not canonical
        let p = problems_of(&root, "zz-kind/zz-cover/apps/zz-other/app.yaml", &full).unwrap();
        assert!(p.iter().any(|p| p.contains("`slug` is `zz-app`")), "{p:?}");
        let p = problems_of(&root, at, &format!("{full}  extra: 1\n")).unwrap();
        assert!(p.iter().any(|p| p.contains("extra")), "{p:?}");
        let p = problems_of(&root, at, &full.replacen("\n\nsource:", "\nsource:", 1)).unwrap();
        assert_eq!(p, ["not in its canonical form (run `cargo xtask assets attribution`)"]);
    }

    /// The assets' records today: each at its place, valid, canonical, every archived file named.
    #[test]
    fn todays_records_hold() {
        let root = crate::util::tree::repo_root();
        let assets = "modules/ngfxe-assets";
        let dir = root.join(assets).join(DIR);
        let listed = crate::util::tree::paths(&root, crate::util::tree::Source::Worktree).unwrap();
        let prefix = format!("{assets}/{DIR}/");
        let mut named = 0;
        for rel in listed.iter().filter_map(|p| p.strip_prefix(&prefix)) {
            if is_record(rel) {
                let text = std::fs::read_to_string(dir.join(rel)).unwrap();
                assert_eq!(problems_of(&root, rel, &text).unwrap(), Vec::<String>::new(), "{rel}");
                named += files_of(rel, &text).unwrap().len();
            }
        }
        assert!(named > 0);
    }
}
