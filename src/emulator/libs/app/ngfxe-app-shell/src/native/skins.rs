// SPDX-License-Identifier: MPL-2.0

//! The desktop's imported skins (`docs/architecture/apps.md#phone-skins`), a folder each under the configuration
//! folder's `skins/`, with their drafts beside them in `skin-drafts/`. What is listed, admitted, kept and deleted is
//! both hosts' rule ([`crate::skin`], [`crate::skinedit`]); here the folders are read and written. A package or draft
//! is written whole, and the old folder is kept until the new one is in place.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ngfxe_app_model::store::layout::SKIN_DRAFT_FILE;
use ngfxe_app_proto::protocol::{SkinDraft, SkinDraftDoc};
use ngfxe_host::files;
use ngfxe_skin::v5::{Folder, MANIFEST};

use super::folders;
use crate::skin::{Installed, admit, removable};
use crate::skinedit::{draft_of, draft_picture_ok, keepable, kept_draft};
use crate::skinfile::package_at;

/// The most files and folders a walk of the skins or drafts reads, well above any package.
const SKIN_WALK_MAX: usize = 20_000;

/// The imported packages under `dir`, in id order ([`Installed`]): every folder read whole and checked (never a package
/// being written beside it, `.<id>.new`).
#[must_use]
pub fn load(dir: &Path) -> Installed {
    settle(dir);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Installed::default();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    let folders = names
        .into_iter()
        .map(|n| {
            let files = folders::walk(&dir.join(&n), "", SKIN_WALK_MAX)
                .into_iter()
                .filter_map(|(rel, path)| Some((rel, std::fs::read(path).ok()?)))
                .collect();
            (n, files)
        })
        .collect();
    Installed::of(folders)
}

/// Imports the package at `path` into `dir`; returns what it became.
///
/// # Errors
/// Why it was refused: unreadable, invalid (the check's words), a built-in package's id, or not written.
pub fn install(path: &Path, dir: &Path) -> Result<String, String> {
    let (f, _notes) = package_at(path)?;
    install_package(&f, dir)
}

/// Imports a package already read (`crate::skinedit`'s duplicate, rename, or an import's bytes) into `dir`, as
/// [`install`] does; returns what it became.
///
/// # Errors
/// Why it was refused: invalid, a built-in package's id, or not written.
pub fn install_package(f: &Folder, dir: &Path) -> Result<String, String> {
    admit(f)?;
    let replaced = whole(dir, &f.package.id, &f.contents())?;
    Ok(format!(
        "Imported \u{201c}{}\u{201d}{}.",
        f.package.title,
        if replaced { ", replacing the one before" } else { "" },
    ))
}

/// Makes `contents` (each name and bytes) the whole of the folder `name` under `dir`, so the folder is always the old
/// one or the new one, whole. Returns whether one was replaced.
///
/// # Errors
/// A folder or file that cannot be written or moved; the old folder is then kept.
fn whole(dir: &Path, name: &str, contents: &[(&str, &[u8])]) -> Result<bool, String> {
    swap(dir, name, contents, &rename)
}

/// [`whole`] with its renames: the new folder written and synced beside the target (`.<name>.new`), the old one renamed
/// aside (`.<name>.old`), the new one renamed in, the old one removed. A failed rename removes the new folder and
/// restores the old one; a stop between the two renames is repaired by [`settle`].
fn swap(
    dir: &Path,
    name: &str,
    contents: &[(&str, &[u8])],
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<bool, String> {
    let fresh = dir.join(format!(".{name}.new"));
    let old = dir.join(format!(".{name}.old"));
    let _ = std::fs::remove_dir_all(&fresh);
    if let Err(e) = write_folder(&fresh, contents) {
        let _ = std::fs::remove_dir_all(&fresh);
        return Err(e);
    }
    let target = dir.join(name);
    let replaced = target.exists();
    if replaced {
        let _ = std::fs::remove_dir_all(&old);
        if let Err(e) = rename(&target, &old) {
            let _ = std::fs::remove_dir_all(&fresh);
            return Err(format!("cannot replace {}: {e}", target.display()));
        }
    }
    if let Err(e) = rename(&fresh, &target) {
        let _ = std::fs::remove_dir_all(&fresh);
        if replaced {
            let _ = rename(&old, &target);
        }
        return Err(files::refused(&e, || {
            format!("cannot write into {}: {e}", target.display())
        }));
    }
    if replaced {
        let _ = std::fs::remove_dir_all(&old);
    }
    Ok(replaced)
}

/// Writes each file of `contents` under the new folder `to`, synced.
fn write_folder(to: &Path, contents: &[(&str, &[u8])]) -> Result<(), String> {
    let create = |at: &Path| {
        std::fs::create_dir_all(at).map_err(|e| files::refused(&e, || format!("cannot create {}: {e}", at.display())))
    };
    create(to)?;
    for (n, bytes) in contents {
        let path = to.join(n);
        if let Some(parent) = path.parent() {
            create(parent)?;
        }
        std::fs::File::create(&path)
            .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
            .map_err(|e| files::refused(&e, || format!("cannot write {}: {e}", path.display())))?;
    }
    Ok(())
}

/// A folder renamed, retried a few times: a scanner may hold a just-written file for a moment (Windows refuses the
/// rename meanwhile).
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut pause = Duration::from_millis(20);
    for _ in 0..4 {
        if std::fs::rename(from, to).is_ok() {
            return Ok(());
        }
        std::thread::sleep(pause);
        pause *= 2;
    }
    std::fs::rename(from, to)
}

/// Repairs `dir` after a swap that stopped part way ([`swap`]): a `.<name>.old` whose `<name>` is gone is renamed back,
/// any other `.<name>.old` or `.<name>.new` removed.
fn settle(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let file_name = e.file_name();
        let Some(inner) = file_name.to_str().and_then(|n| n.strip_prefix('.')) else {
            continue;
        };
        if let Some(name) = inner.strip_suffix(".old").filter(|n| !n.is_empty()) {
            let target = dir.join(name);
            if !target.exists() && rename(&e.path(), &target).is_ok() {
                continue;
            }
            let _ = std::fs::remove_dir_all(e.path());
        } else if inner.strip_suffix(".new").is_some_and(|n| !n.is_empty()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// The imported package `id` under `dir` read back whole: its manifest's text as imported and every file of its folder.
///
/// # Errors
/// No such package, or a file or manifest that does not read.
pub fn read(dir: &Path, id: &str) -> Result<Folder, String> {
    removable(id)?;
    let folder = dir.join(id);
    let text = std::fs::read_to_string(folder.join(MANIFEST)).map_err(|e| format!("No imported skin {id}: {e}"))?;
    let mut files = BTreeMap::new();
    for (name, path) in folders::walk(&folder, "", SKIN_WALK_MAX) {
        if name == MANIFEST {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        files.insert(name, bytes);
    }
    Folder::from_parts(&text, files)
}

/// Deletes the imported package `id` from `skins` and its draft from `drafts`; returns the message.
///
/// # Errors
/// No such package, or a folder that cannot be removed.
pub fn delete(id: &str, skins: &Path, drafts: &Path) -> Result<String, String> {
    let words = remove(id, skins)?;
    discard(id, drafts)?;
    Ok(words)
}

/// The drafts under `dir`, in their ids' order: every folder whose record reads (`crate::skinedit::draft_of`).
#[must_use]
pub fn drafts(dir: &Path) -> Vec<SkinDraft> {
    settle(dir);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<SkinDraft> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| {
            draft_of(
                &e.file_name().to_string_lossy(),
                &std::fs::read_to_string(e.path().join(SKIN_DRAFT_FILE)).ok()?,
            )
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// Keeps the draft `id` under `dir`: its record (`draft.json`, `crate::skinedit::draft_record`'s) and its new pictures
/// (each name and bytes), written whole in place of what it held (`whole`).
///
/// # Errors
/// Why it may not be kept (`crate::skinedit::keepable`), or a folder or file that cannot be written.
pub fn keep_draft(dir: &Path, id: &str, record: &str, pictures: &[(String, Vec<u8>)]) -> Result<(), String> {
    let names: Vec<&str> = pictures.iter().map(|(n, _)| n.as_str()).collect();
    keepable(id, &names)?;
    let mut contents: Vec<(&str, &[u8])> = vec![(SKIN_DRAFT_FILE, record.as_bytes())];
    contents.extend(pictures.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
    whole(dir, id, &contents).map(|_| ())
}

/// The draft `id` under `dir` read back (`crate::skinedit::kept_draft`): its record and the names of its new pictures.
///
/// # Errors
/// An id no draft may have, no such draft, or a record that does not read.
pub fn read_draft(dir: &Path, id: &str) -> Result<SkinDraftDoc, String> {
    removable(id)?;
    let folder = dir.join(id);
    let text = std::fs::read_to_string(folder.join(SKIN_DRAFT_FILE)).map_err(|_| format!("no skin draft {id}"))?;
    let files = folders::walk(&folder, "", SKIN_WALK_MAX)
        .into_iter()
        .map(|(n, _)| n)
        .filter(|n| n != SKIN_DRAFT_FILE)
        .collect();
    kept_draft(id, &text, files)
}

/// A new picture of the draft `id` under `dir`: its bytes.
///
/// # Errors
/// An id no draft may have, a name no draft's picture has, or no such picture.
pub fn draft_picture(dir: &Path, id: &str, file: &str) -> Result<Vec<u8>, String> {
    removable(id)?;
    let missing = || format!("{file} is not a picture of the skin draft {id}");
    if !draft_picture_ok(file) {
        return Err(missing());
    }
    std::fs::read(dir.join(id).join(file)).map_err(|_| missing())
}

/// Discards the draft `id` under `dir` (none is no error).
///
/// # Errors
/// An id no draft may have, or the folder cannot be removed.
pub fn discard(id: &str, dir: &Path) -> Result<(), String> {
    removable(id)?;
    let target = dir.join(id);
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("cannot remove {}: {e}", target.display()))?;
    }
    Ok(())
}

/// The bytes the packages under `skins` and the drafts under `drafts` take.
#[must_use]
pub fn used(skins: &Path, drafts: &Path) -> u64 {
    [skins, drafts]
        .iter()
        .flat_map(|d| folders::walk(d, "", SKIN_WALK_MAX))
        .filter_map(|(_, p)| std::fs::metadata(p).ok())
        .fold(0u64, |n, m| n.saturating_add(m.len()))
}

/// Removes the imported package `id` from `dir`.
///
/// # Errors
/// No such package, or the folder cannot be removed.
pub fn remove(id: &str, dir: &Path) -> Result<String, String> {
    removable(id)?;
    let target: PathBuf = dir.join(id);
    if !target.join(MANIFEST).is_file() {
        return Err(format!("No imported skin {id}"));
    }
    std::fs::remove_dir_all(&target).map_err(|e| format!("cannot remove {}: {e}", target.display()))?;
    Ok(format!("The skin {id} is removed"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skinedit::tests::{DRAFT, my_copy, photo_builtin, shipped_files};
    use crate::skinfile::tests::DRAWN;
    use ngfxe_testkit::scratch::TempDir;

    #[test]
    fn a_package_installs_from_its_folder_or_its_zip_lists_and_goes() {
        let scratch = TempDir::new("skins-install").unwrap();
        let d = scratch.path();
        let src = d.join("src").join("my-drawn");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join(MANIFEST), DRAWN).unwrap();
        let skins = d.join("skins");
        let words = install(&src, &skins).unwrap();
        assert_eq!(words, "Imported \u{201c}Mine\u{201d}.");
        assert_eq!(load(&skins).ids(), ["my-drawn"]);
        // again, from its skin.json, and from a zip: it replaces the one before
        assert_eq!(
            install(&src.join(MANIFEST), &skins).unwrap(),
            "Imported \u{201c}Mine\u{201d}, replacing the one before."
        );
        let (pkg, _) = package_at(&src).unwrap();
        let zip = d.join("my-drawn.ngfxe-skin");
        std::fs::write(&zip, pkg.to_zip().unwrap()).unwrap();
        assert!(install(&zip, &skins).unwrap().contains("replacing"));
        assert_eq!(load(&skins).packages.len(), 1);
        assert!(remove("my-drawn", &skins).is_ok());
        assert_eq!(load(&skins), Installed::default());
        assert!(remove("my-drawn", &skins).is_err());
    }

    /// A folder of the format before, or one that does not check, is listed as one the app cannot use, with why.
    #[test]
    fn a_folder_the_app_cannot_use_is_listed_so() {
        let scratch = TempDir::new("skins-unusable").unwrap();
        let skins = scratch.path().join("skins");
        let old = skins.join("old");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(MANIFEST), r#"{"schema": "ngfxe.skin/4", "id": "old"}"#).unwrap();
        std::fs::create_dir_all(skins.join(".old.new")).unwrap();
        let listed = load(&skins);
        assert!(listed.packages.is_empty());
        assert_eq!(listed.ids(), ["old"], "a folder being written is none");
        assert!(listed.unusable[0].why.contains("made for an older ngfxe"), "{listed:?}");
    }

    #[test]
    fn a_wrong_package_or_a_built_in_id_is_refused() {
        let scratch = TempDir::new("skins-refuse").unwrap();
        let d = scratch.path();
        let src = d.join("pkg");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join(MANIFEST),
            DRAWN.replace("my-drawn", crate::skin::BUILTIN[0].id),
        )
        .unwrap();
        assert!(install(&src, &d.join("skins")).unwrap_err().contains("built-in"));
        std::fs::write(src.join(MANIFEST), DRAWN.replace("\"version\": 1", "\"version\": 0")).unwrap();
        // in the web core's words, after the package's path in the report
        assert!(
            install(&src, &d.join("skins"))
                .unwrap_err()
                .starts_with("invalid skin: "),
            "the check's words"
        );
        assert!(install(&d.join("nothing.txt"), &d.join("skins")).is_err());
    }

    #[test]
    fn an_installed_package_exports_deletes_imports_and_exports_to_the_same_bytes() {
        let scratch = TempDir::new("skins-round").unwrap();
        let (skins, drafts) = (scratch.path().join("skins"), scratch.path().join("skin-drafts"));
        install_package(&my_copy("my-copy"), &skins).unwrap();
        let first = crate::skinedit::export(&read(&skins, "my-copy").unwrap()).unwrap();
        delete("my-copy", &skins, &drafts).unwrap();
        assert_eq!(load(&skins), Installed::default(), "deleted");
        let zip = scratch.path().join("my-copy.ngfxe-skin");
        std::fs::write(&zip, &first).unwrap();
        install(&zip, &skins).unwrap();
        let again = crate::skinedit::export(&read(&skins, "my-copy").unwrap()).unwrap();
        assert_eq!(first, again, "the same package, the same bytes");
    }

    #[test]
    fn a_duplicated_built_in_package_keeps_its_pictures_bytes() {
        let scratch = TempDir::new("skins-dup").unwrap();
        let skins = scratch.path().join("skins");
        install_package(&my_copy("my-copy"), &skins).unwrap();
        let (out, _) = Folder::from_zip(&crate::skinedit::export(&read(&skins, "my-copy").unwrap()).unwrap()).unwrap();
        for (name, bytes) in shipped_files(photo_builtin().id) {
            assert_eq!(
                out.files.get(&name),
                Some(&bytes),
                "{name}: the built-in picture's bytes, unchanged"
            );
        }
    }

    #[test]
    fn deleting_a_package_takes_its_draft_and_drafts_are_listed_and_discarded() {
        let scratch = TempDir::new("skins-drafts").unwrap();
        let (skins, drafts_dir) = (scratch.path().join("skins"), scratch.path().join("skin-drafts"));
        install_package(&my_copy("my-copy"), &skins).unwrap();
        let draft = drafts_dir.join("my-copy");
        std::fs::create_dir_all(&draft).unwrap();
        std::fs::write(draft.join(SKIN_DRAFT_FILE), DRAFT).unwrap();
        assert_eq!(drafts(&drafts_dir).len(), 1);
        assert!(used(&skins, &drafts_dir) > DRAFT.len() as u64);
        delete("my-copy", &skins, &drafts_dir).unwrap();
        assert!(drafts(&drafts_dir).is_empty(), "its draft went with it");
        std::fs::create_dir_all(&draft).unwrap();
        std::fs::write(draft.join(SKIN_DRAFT_FILE), DRAFT).unwrap();
        discard("my-copy", &drafts_dir).unwrap();
        assert!(drafts(&drafts_dir).is_empty(), "discarded");
        assert!(discard("..", &drafts_dir).is_err(), "never a path");
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A rename that fails on the folder named `at`, as a scanner holding a file there makes it fail.
    fn failing_at(at: &'static str) -> impl Fn(&Path, &Path) -> std::io::Result<()> {
        move |from: &Path, to: &Path| {
            if from.file_name().is_some_and(|n| n == at) {
                Err(std::io::Error::other("held"))
            } else {
                std::fs::rename(from, to)
            }
        }
    }

    #[test]
    fn a_reinstall_that_fails_at_either_rename_keeps_the_old_package() {
        let scratch = TempDir::new("skins-swap").unwrap();
        let skins = scratch.path().join("skins");
        install_package(&my_copy("my-copy"), &skins).unwrap();
        let before = read(&skins, "my-copy").unwrap();
        let newer: &[(&str, &[u8])] = &[(MANIFEST, b"{}"), ("front.png", b"x")];
        for at in ["my-copy", ".my-copy.new"] {
            let e = swap(&skins, "my-copy", newer, &failing_at(at)).unwrap_err();
            assert!(e.contains("held"), "{at}: {e}");
            assert_eq!(names_in(&skins), ["my-copy"], "{at}: nothing beside it");
            assert_eq!(load(&skins).ids(), ["my-copy"], "{at}");
            assert_eq!(read(&skins, "my-copy").unwrap(), before, "{at}: the old package, whole");
        }
    }

    #[test]
    fn a_swap_stopped_part_way_is_put_right_when_listed() {
        let scratch = TempDir::new("skins-settle").unwrap();
        let skins = scratch.path().join("skins");
        install_package(&my_copy("my-copy"), &skins).unwrap();
        // stopped between the two renames: the old one aside, the new one beside
        std::fs::rename(skins.join("my-copy"), skins.join(".my-copy.old")).unwrap();
        std::fs::create_dir_all(skins.join(".my-copy.new")).unwrap();
        assert_eq!(load(&skins).ids(), ["my-copy"]);
        assert_eq!(names_in(&skins), ["my-copy"]);
        // stopped before the old one was removed
        std::fs::create_dir_all(skins.join(".my-copy.old")).unwrap();
        assert_eq!(load(&skins).ids(), ["my-copy"]);
        assert_eq!(names_in(&skins), ["my-copy"]);
        assert!(read(&skins, "my-copy").is_ok());
    }

    #[test]
    fn a_folder_written_again_with_fewer_files_holds_only_those() {
        let scratch = TempDir::new("skins-fewer").unwrap();
        let dir = scratch.path().join("skins");
        assert!(!whole(&dir, "x", &[("a", b"1"), ("b/c", b"2")]).unwrap());
        assert!(whole(&dir, "x", &[("a", b"3")]).unwrap());
        assert_eq!(names_in(&dir), ["x"]);
        assert_eq!(names_in(&dir.join("x")), ["a"]);
        assert_eq!(std::fs::read(dir.join("x").join("a")).unwrap(), b"3");
    }

    #[test]
    fn a_draft_kept_or_stopped_part_way_is_the_old_one_or_the_new_one() {
        let scratch = TempDir::new("skins-draft-swap").unwrap();
        let dir = scratch.path().join("skin-drafts");
        let record = crate::skinedit::draft_record("my-copy", 1_763_200_000_000, r#"{"title": "A"}"#, None).unwrap();
        keep_draft(&dir, "my-copy", &record, &[("front.png".to_owned(), vec![1])]).unwrap();
        let newer: &[(&str, &[u8])] = &[(SKIN_DRAFT_FILE, b"{}")];
        let e = swap(&dir, "my-copy", newer, &failing_at(".my-copy.new")).unwrap_err();
        assert!(e.contains("held"), "{e}");
        assert_eq!(
            read_draft(&dir, "my-copy").unwrap().files,
            ["front.png"],
            "the old draft, whole"
        );
        std::fs::rename(dir.join("my-copy"), dir.join(".my-copy.old")).unwrap();
        std::fs::create_dir_all(dir.join(".my-copy.new")).unwrap();
        assert_eq!(drafts(&dir).len(), 1, "put back when listed");
        assert_eq!(names_in(&dir), ["my-copy"]);
        // kept again without its picture: nothing of the old one stays
        keep_draft(&dir, "my-copy", &record, &[]).unwrap();
        assert!(read_draft(&dir, "my-copy").unwrap().files.is_empty());
        assert_eq!(names_in(&dir), ["my-copy"]);
    }

    #[test]
    fn a_kept_draft_is_read_back_with_its_editor_block_and_pictures() {
        let scratch = TempDir::new("skins-keep").unwrap();
        let dir = scratch.path().join("skin-drafts");
        let doc = r#"{"title": "My copy", "fits": ["AB-12"]}"#;
        let block = r#"{"format": 5, "mirror": {"on": true, "axes": {}, "locked": false}}"#;
        let record = crate::skinedit::draft_record("my-copy", 1_763_200_000_000, doc, Some(block)).unwrap();
        keep_draft(&dir, "my-copy", &record, &[("front.png".to_owned(), vec![1, 2, 3])]).unwrap();
        let d = read_draft(&dir, "my-copy").unwrap();
        let json = |t: &str| serde_json::from_str::<serde_json::Value>(t).unwrap();
        assert_eq!((d.package.as_str(), d.changed), ("my-copy", 1_763_200_000_000));
        assert_eq!(json(&d.manifest), json(doc));
        assert_eq!(d.editor.as_deref().map(json), Some(json(block)));
        assert_eq!(d.files, ["front.png"]);
        assert_eq!(draft_picture(&dir, "my-copy", "front.png").unwrap(), [1, 2, 3]);
        assert_eq!(drafts(&dir).len(), 1);
        // kept again without its picture: the new one whole, nothing beside it
        keep_draft(&dir, "my-copy", &record, &[]).unwrap();
        assert!(read_draft(&dir, "my-copy").unwrap().files.is_empty());
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["my-copy"]);
        // the rule's refusals, the web's words
        assert!(keep_draft(&dir, "my-copy", &record, &[("../x.png".to_owned(), vec![])]).is_err());
        assert!(keep_draft(&dir, crate::skin::BUILTIN[0].id, &record, &[]).is_err());
        assert!(read_draft(&dir, "none").unwrap_err().contains("no skin draft none"));
        assert!(draft_picture(&dir, "my-copy", SKIN_DRAFT_FILE).is_err());
    }
}
