// SPDX-License-Identifier: MPL-2.0

//! The originals folder ([`super::HELD`]) as `skins check --originals`, `skins fit --originals` and `assets check` read
//! it: its files ([`listing`]), and a skin's original in it ([`Originals`]).

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_skin::v5::Original;

use super::SKINS;

/// A folder's notes, which no record names.
const README: &str = "README.md";

/// Every file of the folder by its `/`-separated path, but git's own (`.git/`), the dot-files (`.gitattributes`) and
/// the folders' notes ([`README`]).
pub(crate) fn listing(dir: &Path) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((path, rel)) = stack.pop() {
        for e in std::fs::read_dir(&path).with_context(|| format!("cannot list {}", path.display()))? {
            let e = e.with_context(|| format!("cannot list {}", path.display()))?;
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let at = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let kind = e
                .file_type()
                .with_context(|| format!("cannot read {}", e.path().display()))?;
            if kind.is_dir() {
                stack.push((e.path(), at));
            } else if name != README {
                out.insert(at);
            }
        }
    }
    Ok(out)
}

/// The originals folder, where a skin's original is read: at `skins/<package>/<its name>`, else wherever a file of its
/// SHA-256 lies, as `assets check` finds it (a picture a skin and the catalog share is held once, with the catalog's).
pub(crate) struct Originals<'a> {
    dir: &'a Path,
    /// Each file's path by its SHA-256: read once, for the first original that is not at its own path.
    by_digest: OnceCell<BTreeMap<String, String>>,
}

impl<'a> Originals<'a> {
    pub(crate) fn new(dir: &'a Path) -> Self {
        Self {
            dir,
            by_digest: OnceCell::new(),
        }
    }

    /// The bytes of `package`'s original `o`; none where the folder does not hold it.
    ///
    /// # Errors
    /// A file of the folder cannot be read.
    pub(crate) fn read(&self, package: &str, o: &Original) -> Result<Option<Vec<u8>>> {
        let own = self.dir.join(SKINS).join(package).join(&o.file);
        if own.is_file() {
            return Ok(Some(read(&own)?));
        }
        let Some(sha256) = &o.sha256 else { return Ok(None) };
        if self.by_digest.get().is_none() {
            let mut by = BTreeMap::new();
            for at in listing(self.dir)? {
                by.insert(ngfxe_digest::sha256_hex(&read(&self.dir.join(&at))?).to_string(), at);
            }
            let _ = self.by_digest.set(by);
        }
        let at = self.by_digest.get().and_then(|by| by.get(sha256));
        at.map(|at| read(&self.dir.join(at))).transpose()
    }
}

/// A file's bytes.
pub(crate) fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ngfxe_testkit::scratch::TempDir;

    use super::{Original, Originals};

    fn put(dir: &Path, at: &str, d: &[u8]) {
        let p = dir.join(at);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(p, d).expect("write");
    }

    /// A skin's original is read at its own path, and where the folder has none there, from the file of its digest.
    #[test]
    fn a_skins_original_is_found_by_its_digest() {
        let scratch = TempDir::new("originals-skin").expect("scratch");
        let dir = scratch.path();
        put(dir, "product-catalog/upp/zz-1/front-original.jpg", b"the photograph");
        put(dir, "skins/zz-1/day-front-original.jpg", b"by its name");
        let original = |file: &str, d: &[u8]| Original {
            file: file.to_owned(),
            sha256: Some(ngfxe_digest::sha256_hex(d).to_string()),
            size: None,
        };
        let held = Originals::new(dir);
        let read = |package: &str, o: &Original| held.read(package, o).expect("read");
        let own = original("day-front-original.jpg", b"by its name");
        assert_eq!(read("zz-1", &own).as_deref(), Some(&b"by its name"[..]));
        // under the catalog's name, and for another package
        let shared = original("night-front-original.jpg", b"the photograph");
        assert_eq!(read("zz-1", &shared).as_deref(), Some(&b"the photograph"[..]));
        assert_eq!(read("zz-2", &shared).as_deref(), Some(&b"the photograph"[..]));
        // a file at its own path is the one read, whatever its digest: the check says that it is another
        let other = original("day-front-original.jpg", b"the photograph");
        assert_eq!(read("zz-1", &other).as_deref(), Some(&b"by its name"[..]));
        assert_eq!(read("zz-1", &original("x-original.jpg", b"held nowhere")), None);
        let unsaid = Original {
            sha256: None,
            ..original("x-original.jpg", b"")
        };
        assert_eq!(read("zz-1", &unsaid), None);
    }
}
