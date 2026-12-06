// SPDX-License-Identifier: MPL-2.0

//! A skin package read from this computer's files ([`package_at`]): one reader for the desktop's core, which imports a
//! package dropped on its window (`native::skins`), and `ngfxe skin`, which checks, packs and cuts one out (the words
//! are the CLI's, pinned by its tests, with the desktop's guard against a file no package can be). The format crate
//! `ngfxe-skin` is host-free (the browser reads a package's files through its page), so the reader lives here, in the
//! app library both callers reach; natively it is always built. It reads `ngfxe.skin/5` only and refuses earlier
//! formats, saying so.

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a host's reader (the host boundary): it reads this computer's files, as the shell's native layer does (module docs)"
)]

use std::path::Path;

use ngfxe_skin::v5::{Folder, MANIFEST, MAX_PACKAGE_BYTES, OLD_MANIFEST, Package, not_read};

/// A file's bytes; one longer than a whole package may be is not read (no package holds it, and a person may drop
/// anything).
fn read(path: &Path) -> Result<Vec<u8>, String> {
    match std::fs::metadata(path) {
        Ok(m) if m.len() > MAX_PACKAGE_BYTES as u64 => Err(format!(
            "{} is {} bytes: more than a skin may hold",
            path.display(),
            m.len()
        )),
        _ => std::fs::read(path).map_err(|e| format!("{}: {e}", path.display())),
    }
}

/// The package at `path` (a `.ngfxe-skin`, a package's folder, or its `skin.json`, meaning the folder) and notes naming
/// the folder's files its manifest does not name.
///
/// # Errors
/// What cannot be read or is no package; an earlier format (`skin.toml`, or a `skin.json` of `ngfxe.skin/4`) is refused
/// as any unread schema is (`ngfxe_skin::v5::not_read`), naming what this ngfxe reads.
pub fn package_at(path: &Path) -> Result<(Folder, Vec<String>), String> {
    let manifest_file = path.file_name().is_some_and(|n| n == MANIFEST || n == OLD_MANIFEST);
    if path.is_file() && !manifest_file {
        return Folder::from_zip(&read(path)?);
    }
    let dir = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    let text = std::fs::read_to_string(dir.join(MANIFEST)).map_err(|e| {
        if dir.join(OLD_MANIFEST).is_file() {
            format!("{}: {}", dir.display(), not_read("ngfxe.skin/1"))
        } else {
            format!("{}: no readable {MANIFEST}: {e}", dir.display())
        }
    })?;
    let p = Package::parse(&text)?;
    let named = p.files();
    let mut files = vec![(MANIFEST.to_owned(), text.into_bytes())];
    for f in &named {
        let at = dir.join(f);
        if at.is_file() {
            files.push(((*f).to_owned(), read(&at)?));
        }
    }
    // the folder's other files, named so the notes can say they are left out
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.filter_map(Result::ok) {
            let n = e.file_name().to_string_lossy().into_owned();
            if e.path().is_file() && n != MANIFEST && !named.contains(&n.as_str()) {
                files.push((n, Vec::new()));
            }
        }
    }
    Folder::from_files(files)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    /// A package of one generic look, `my-drawn`, for any phone: the shell's tests install it.
    pub(crate) const DRAWN: &str = "{\"schema\": \"ngfxe.skin/5\", \"id\": \"my-drawn\", \"title\": \"Mine\", \
                                    \"version\": 1, \"author\": \"a\", \"fits\": [\"*\"], \"looks\": [{\"kind\": \
                                    \"generic\", \"id\": \"plain\", \"title\": \"Plain\", \"colours\": {\"key\": \
                                    \"#010203\"}}]}\n";

    #[test]
    fn a_package_reads_from_its_folder_its_manifest_or_its_zip_and_the_rest_is_noted() {
        let scratch = TempDir::new("skinfile-read").unwrap();
        let d = scratch.path();
        let src = d.join("my-drawn");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join(MANIFEST), DRAWN).unwrap();
        std::fs::write(src.join("notes.txt"), "mine").unwrap();
        let (f, notes) = package_at(&src).unwrap();
        assert_eq!(f.package.id, "my-drawn");
        assert_eq!(notes, ["notes.txt: the manifest does not name it, left out"]);
        // its manifest names the folder
        let (by_manifest, _) = package_at(&src.join(MANIFEST)).unwrap();
        assert_eq!(by_manifest, f);
        // packed, it reads back the same whatever the file is called
        let zip = d.join("mine.anything");
        std::fs::write(&zip, f.to_zip().unwrap()).unwrap();
        let (unpacked, notes) = package_at(&zip).unwrap();
        assert_eq!((unpacked, notes), (f, Vec::new()));
    }

    #[test]
    fn what_is_no_package_is_refused_in_words() {
        let scratch = TempDir::new("skinfile-refuse").unwrap();
        let d = scratch.path();
        // the first schema's manifest: a schema this ngfxe does not read, said so
        let old = d.join("old");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(OLD_MANIFEST), "schema = \"ngfxe.skin/1\"\n").unwrap();
        let why = package_at(&old).unwrap_err();
        assert_eq!(why, format!("{}: {}", old.display(), not_read("ngfxe.skin/1")));
        assert!(why.contains("made for an older ngfxe (`ngfxe.skin/1`). This version reads `ngfxe.skin/5` only."));
        assert_eq!(
            package_at(&old.join(OLD_MANIFEST)).unwrap_err(),
            why,
            "by its manifest too"
        );
        // a package of the format before: said so
        let four = d.join("four");
        std::fs::create_dir_all(&four).unwrap();
        std::fs::write(four.join(MANIFEST), "{\"schema\": \"ngfxe.skin/4\", \"id\": \"four\"}").unwrap();
        let why = package_at(&four).unwrap_err();
        assert!(why.contains("made for an older ngfxe (`ngfxe.skin/4`)"), "{why}");
        // a folder with no manifest; a file that is no archive
        let empty = d.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let why = package_at(&empty).unwrap_err();
        assert!(why.contains(&format!("no readable {MANIFEST}")), "{why}");
        let junk = d.join("junk.ngfxe-skin");
        std::fs::write(&junk, b"not an archive").unwrap();
        assert!(package_at(&junk).is_err());
        // a file longer than any package: not read
        let big = d.join("big.ngfxe-skin");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(MAX_PACKAGE_BYTES as u64 + 1).unwrap();
        drop(f);
        let why = package_at(&big).unwrap_err();
        assert!(why.contains("more than a skin may hold"), "{why}");
    }
}
