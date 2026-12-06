// SPDX-License-Identifier: MPL-2.0

//! *Storage…* on the desktop: what its folders hold by kind, named as the layout names them, its leftovers and their
//! removal (both hosts' rules: [`ngfxe_app_shell::storage_use`]), and everything removed (*Clear all data*). The data
//! folder's files keep their names (`phones/…`, `images/…`, `dsp-xlat/…`), the configuration's are `config/…` (its
//! `skins/` and `skin-drafts/` their own), and this app's die cache's `dies/…`; a root inside another (the die cache
//! inside the data folder) is listed once. A die cache this app only reads is neither listed nor touched.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ngfxe_app_model::store::layout::{CONFIG, DIES, SKIN_DRAFTS, SKINS};
use ngfxe_app_proto::protocol::{Event, StorageUse};
use ngfxe_app_shell::storage_use::{self, Dies, Listing};
use ngfxe_emu_proto::factory::PARTIAL;

use super::Core;

/// Each root this app writes, with the name the layout gives what is in it (`""`: none).
fn roots(c: &Core) -> Vec<(PathBuf, &'static str)> {
    let mut v = vec![(c.roots.data.clone(), ""), (c.roots.config.clone(), CONFIG)];
    if let Some(own) = c.roots.caches.first() {
        v.push((own.clone(), DIES));
    }
    v
}

/// The layout's name of an entry `name` at the top of a root named `top`.
fn named(top: &str, name: &str) -> String {
    match top {
        "" => name.to_owned(),
        CONFIG if name == SKINS || name == SKIN_DRAFTS => name.to_owned(),
        _ => format!("{top}/{name}"),
    }
}

/// Every file and folder of `roots` (module head), by the layout's names, and each name's place on disk.
fn listing(roots: &[(PathBuf, &'static str)]) -> (Listing, Vec<(String, PathBuf)>) {
    let others: Vec<PathBuf> = roots.iter().map(|(p, _)| p.clone()).collect();
    let mut l = Listing::default();
    let mut places = Vec::new();
    for (root, top) in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        let mut todo: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter(|e| !others.iter().any(|o| o != root && *o == e.path()))
            .map(|e| (named(top, &e.file_name().to_string_lossy()), e.path()))
            .collect();
        while let Some((name, path)) = todo.pop() {
            if path.is_dir() {
                if let Ok(inner) = std::fs::read_dir(&path) {
                    todo.extend(
                        inner
                            .flatten()
                            .map(|e| (format!("{name}/{}", e.file_name().to_string_lossy()), e.path())),
                    );
                }
                l.folders.push(name.clone());
            } else {
                l.files
                    .push((name.clone(), std::fs::metadata(&path).ok().map(|m| m.len())));
            }
            places.push((name, path));
        }
    }
    l.files.sort();
    l.folders.sort();
    (l, places)
}

impl Core {
    /// What stops *Clear all data* now: a phone running.
    fn storage_busy(&self) -> Option<String> {
        self.phone.is_some().then(|| "Stop the phone first.".to_owned())
    }

    /// The folders listed and their leftovers: a download's part stays while a download is under way.
    fn leftovers_now(&self) -> (Listing, Vec<(String, PathBuf)>, Vec<String>) {
        let (l, places) = listing(&roots(self));
        let images: BTreeSet<String> = self.found.images.iter().map(|i| i.slug()).collect();
        let downloading = self.images.premade.transfers().values().any(|t| t.running());
        let partial = format!("{DIES}/{PARTIAL}");
        let left = storage_use::leftovers(&l, &images, Dies::Shared)
            .into_iter()
            .filter(|p| !(downloading && (p == &partial || p.starts_with(&format!("{partial}/")))))
            .collect();
        (l, places, left)
    }

    /// The folders' use, answered ([`Event::Storage`]).
    fn tell_storage(&self) {
        let (l, _, left) = self.leftovers_now();
        let mut u: StorageUse = storage_use::use_of(&l, &left);
        u.folders = roots(self).into_iter().map(|(p, _)| p.display().to_string()).collect();
        u.busy = self.storage_busy();
        self.post(&Event::Storage(Box::new(u)));
    }

    /// `storage`.
    pub(super) fn storage(&self) {
        self.tell_storage();
    }

    /// `remove_leftovers`: each leftover removed (one that does not go stays, said), the library listed again, then the
    /// use told.
    pub(super) fn remove_leftovers(&mut self) {
        let (_, places, left) = self.leftovers_now();
        for p in &left {
            if let Some((_, path)) = places.iter().find(|(n, _)| n == p) {
                let _ = remove(path);
            }
        }
        self.phones_changed(None);
        self.tell_storage();
    }

    /// `clear_data`: everything in the roots removed (not while a phone runs), the library listed again, then the use
    /// told; what does not go is said.
    pub(super) fn clear_data(&mut self) {
        if self.storage_busy().is_none() {
            let mut kept = Vec::new();
            for (root, _) in roots(self) {
                let Ok(entries) = std::fs::read_dir(&root) else {
                    continue;
                };
                for e in entries.flatten() {
                    if let Err(why) = remove(&e.path()) {
                        kept.push(format!("{}: {why}", e.path().display()));
                    }
                }
            }
            if !kept.is_empty() {
                self.notice(ngfxe_app_model::command::Notice::error(format!(
                    "Some files are in use and stay: {}",
                    kept.join("; ")
                )));
            }
            self.phones_changed(None);
        }
        self.tell_storage();
    }
}

/// Removes a file, or a folder and all in it.
fn remove(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_app_model::folder::{MEDIA_DIR, NOR_FILE};
    use ngfxe_app_shell::storage_use::leftovers;
    use ngfxe_testkit::scratch::TempDir;

    fn put(path: &Path, bytes: usize) {
        ngfxe_app_shell::native::folders::write_atomic(path, &vec![1u8; bytes]).unwrap();
    }

    #[test]
    fn the_folders_are_named_as_the_layout_names_them_and_listed_once() {
        let t = TempDir::new("storage-roots").unwrap();
        // an installed copy on Windows: the die cache inside the data folder
        let data = t.path().join("local/ngfxe");
        let config = t.path().join("roaming/ngfxe");
        let dies = data.join("dies");
        // a phone's memory, named as the layout names it
        let memory = format!("phones/mine/{MEDIA_DIR}/{NOR_FILE}");
        put(&data.join(&memory), 10);
        put(&data.join("phones/gone/options.toml"), 3);
        put(&data.join("dsp-xlat/ab.xlp"), 4);
        put(&config.join("keymap.ini"), 2);
        put(&config.join("skins/a/skin.json"), 5);
        put(&dies.join("ab12-0100/r3/final.nor"), 10);
        put(&dies.join(".partial/x.nor.gz.part"), 6);
        std::fs::create_dir_all(dies.join("ab12-0200")).unwrap();
        let roots = [(data, ""), (config, CONFIG), (dies, DIES)];
        let (l, places) = listing(&roots);
        let names: Vec<&str> = l.files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            names,
            [
                "config/keymap.ini",
                "dies/.partial/x.nor.gz.part",
                "dies/ab12-0100/r3/final.nor",
                "dsp-xlat/ab.xlp",
                "phones/gone/options.toml",
                memory.as_str(),
                "skins/a/skin.json",
            ]
        );
        let left = leftovers(&l, &BTreeSet::new(), Dies::Shared);
        assert_eq!(left, ["dies/ab12-0200", "phones/gone", "dies/.partial/x.nor.gz.part"]);
        // each found on disk where it is
        for p in &left {
            let (_, at) = places.iter().find(|(n, _)| n == p).unwrap();
            assert!(at.exists(), "{p}: {}", at.display());
        }
    }
}
