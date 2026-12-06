// SPDX-License-Identifier: MPL-2.0

//! The built-in skins and sounds copied into the build, each checked against its manifest.

use std::path::Path;

use anyhow::{Context, Result, bail};

/// The built-in skin packages (module docs of `web`): the files the frontends load, checked, into `<out>/skins/<id>/`:
/// the manifest as `ngfxe.skin/5`'s canonical text and the pictures (lossless WebP cutouts); never an original or the
/// repository's note.
pub(super) fn copy_skins(root: &Path, out: &Path) -> Result<()> {
    use ngfxe_skin::v5::MANIFEST;
    let skins = out.join("skins");
    if skins.exists() {
        std::fs::remove_dir_all(&skins).with_context(|| format!("cannot empty {}", skins.display()))?;
    }
    for b in crate::checks::skins::builtin(root)? {
        let f = &b.folder;
        let r = f.check();
        if !r.is_ok() {
            bail!("web: the skin package {} is not right: {}", b.dir.display(), r.why());
        }
        let to = skins.join(&f.package.id);
        std::fs::create_dir_all(&to).with_context(|| format!("cannot create {}", to.display()))?;
        std::fs::write(to.join(MANIFEST), f.package.to_json())
            .with_context(|| format!("cannot write {}", to.join(MANIFEST).display()))?;
        for (name, bytes) in f.shipped().into_iter().filter(|(n, _)| *n != MANIFEST) {
            std::fs::write(to.join(name), bytes)
                .with_context(|| format!("cannot write {}", to.join(name).display()))?;
        }
    }
    Ok(())
}

/// The built-in sounds: the manifest, credits and stored files, each checked against the manifest, into
/// `<out>/sounds/`.
pub(super) fn copy_sounds(root: &Path, out: &Path) -> Result<()> {
    let to = out.join("sounds");
    if to.exists() {
        std::fs::remove_dir_all(&to).with_context(|| format!("cannot empty {}", to.display()))?;
    }
    for (rel, bytes) in crate::checks::sounds::shipped(root)? {
        let dst = to.join(&rel);
        if let Some(d) = dst.parent() {
            std::fs::create_dir_all(d).with_context(|| format!("cannot create {}", d.display()))?;
        }
        std::fs::write(&dst, bytes).with_context(|| format!("cannot write {}", dst.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_web_build_ships_the_pictures_it_draws_and_not_the_originals() {
        // a picture is its cutout, a lossless WebP; never its original
        let root = crate::util::tree::repo_root();
        let mut n = 0;
        for b in crate::checks::skins::builtin(&root).unwrap() {
            let f = &b.folder;
            let shipped: Vec<&str> = f.shipped().into_iter().map(|(n, _)| n).collect();
            for v in f.package.looks.iter().flat_map(|l| l.views()) {
                let p = &v.picture;
                assert_eq!(
                    ngfxe_skin::v5::format_of(&p.file),
                    Some(ngfxe_skin::Format::Webp),
                    "{}: a browser shows it",
                    p.file
                );
                assert!(shipped.contains(&p.file.as_str()), "{}", p.file);
                if let Some(o) = &p.original {
                    assert!(
                        !shipped.contains(&o.file.as_str()) && !f.files.contains_key(&o.file),
                        "{}: the original is not in the package, nor shipped",
                        o.file
                    );
                    n += 1;
                }
            }
        }
        assert!(n >= 2, "the two press photos' originals: {n}");
    }
}
