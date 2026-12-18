// SPDX-License-Identifier: MPL-2.0

//! The test media's record (`modules/ngfxe-assets/test-media/test-media.yaml`), in ngfxe-yaml's subset: each file the
//! project made from synthetic sources for the real-time suite (`files`), with its size and SHA-256, its licence (the
//! project's own) and the line of the folder's README whose command makes it again ([`files_of`]). The record is held
//! to its schema in `schemas/` and to its canonical text ([`problems_of`]).

use std::path::Path;

use ngfxe_yaml::{self as yaml, Strings, Value};

/// The test media's folder in the assets.
pub(crate) const DIR: &str = "test-media";
/// Their record, in their folder.
pub(crate) const RECORD: &str = "test-media.yaml";
/// The record's schema, in `schemas/`.
pub(crate) const SCHEMA: &str = "ngfxe.test-media-1.schema.json";

/// A test medium as the record names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Medium {
    /// Its name in the folder.
    pub(crate) file: String,
    pub(crate) bytes: u64,
    pub(crate) sha256: String,
    /// Its licence's SPDX identifier.
    pub(crate) licence: String,
    /// The line of the folder's README whose command makes it again, `README.md:<line>`.
    pub(crate) recipe: String,
}

/// The files the record names, read from its text.
///
/// # Errors
/// The text is not ngfxe-yaml's subset, or an entry lacks what a file needs (its name in the folder, a size, a
/// SHA-256, a licence, a recipe).
pub(crate) fn files_of(text: &str) -> Result<Vec<Medium>, String> {
    let v = yaml::parse(text)?;
    let string = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut out = Vec::new();
    for (i, f) in v.get("files").map(Value::items).unwrap_or_default().iter().enumerate() {
        let file = string(f, "file")
            .filter(|n| !n.is_empty() && !n.starts_with('.') && !n.contains(['/', '\\']) && n.as_str() != RECORD);
        let bytes = f.int("bytes").and_then(|n| u64::try_from(n).ok());
        let (Some(file), Some(bytes), Some(sha256), Some(licence), Some(recipe)) = (
            file,
            bytes,
            string(f, "sha256"),
            string(f, "licence"),
            string(f, "recipe"),
        ) else {
            return Err(format!(
                "files[{i}]: no file's `file` (a name in the folder), `bytes`, `sha256`, `licence` or `recipe`"
            ));
        };
        out.push(Medium {
            file,
            bytes,
            sha256,
            licence,
            recipe,
        });
    }
    Ok(out)
}

/// What is wrong with the record whose text is `text`: what its schema refuses, an entry [`files_of`] cannot read, a
/// text not in its canonical form.
///
/// # Errors
/// Its schema cannot be read.
pub(crate) fn problems_of(root: &Path, text: &str) -> anyhow::Result<Vec<String>> {
    let v = match yaml::parse(text) {
        Ok(v) => v,
        Err(e) => return Ok(vec![format!("not ngfxe-yaml's subset: {e}")]),
    };
    let mut out: Vec<String> = crate::util::schema::validate(
        &crate::util::schema::load(root, SCHEMA)?,
        &crate::util::schema::json_of(&v),
    )
    .into_iter()
    .map(|p| format!("{p} ({}/{SCHEMA})", crate::util::schema::DIR))
    .collect();
    if let Err(e) = files_of(text) {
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

    const TEXT: &str = "about: \"The test media.\"\n\nfiles:\n  - file: \"zz.3gp\"\n    bytes: 10\n    sha256: \"ab\"\n    \
                        licence: \"MPL-2.0\"\n    recipe: \"README.md:4\"\n";

    #[test]
    fn a_test_medium_is_named_by_its_entry() {
        let files = files_of(TEXT).unwrap();
        assert_eq!(
            files,
            vec![Medium {
                file: "zz.3gp".to_owned(),
                bytes: 10,
                sha256: "ab".to_owned(),
                licence: "MPL-2.0".to_owned(),
                recipe: "README.md:4".to_owned(),
            }]
        );
        assert_eq!(yaml::emit_with(&yaml::parse(TEXT).unwrap(), Strings::ByWidth), TEXT);
        // a name that leaves the folder or is the record's, no size, no recipe: refused
        for bad in [
            TEXT.replace("\"zz.3gp\"", "\"../zz.3gp\""),
            TEXT.replace("\"zz.3gp\"", "\"zz/zz.3gp\""),
            TEXT.replace("\"zz.3gp\"", &format!("\"{RECORD}\"")),
            TEXT.replace("    bytes: 10\n", ""),
            TEXT.replace("    recipe: \"README.md:4\"\n", ""),
        ] {
            assert!(files_of(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn todays_record_holds() {
        let root = crate::util::tree::repo_root();
        let path = root.join("modules/ngfxe-assets").join(DIR).join(RECORD);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return; // the assets are not mounted
        };
        assert_eq!(problems_of(&root, &text).unwrap(), Vec::<String>::new());
        assert!(!files_of(&text).unwrap().is_empty());
    }
}
