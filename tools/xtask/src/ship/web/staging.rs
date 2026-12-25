// SPDX-License-Identifier: MPL-2.0

//! The built-in skins and sounds copied into the build, each checked against its manifest; and the small copies of the
//! skins' pictures that the cards show.

use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use ngfxe_skin::v5::{CARD_HEIGHT, CARDS, Folder, View};

/// The built-in skin packages (module docs of `web`): the files the frontends load, checked, into `<out>/skins/<id>/`:
/// the manifest as `ngfxe.skin/5`'s canonical text and the pictures (lossless WebP cutouts); never an original or the
/// repository's note. Beside them, in `card/`, the small copies the cards show ([`small_copy`]).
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
        let cards = to.join(CARDS);
        std::fs::create_dir_all(&cards).with_context(|| format!("cannot create {}", cards.display()))?;
        for v in f.package.cards() {
            let at = cards.join(&v.picture.file);
            let small = small_copy(f, v).with_context(|| format!("web: no small copy for {}", at.display()))?;
            std::fs::write(&at, small).with_context(|| format!("cannot write {}", at.display()))?;
        }
    }
    Ok(())
}

/// The small copy of a view's picture that a card shows (`ngfxe_skin::v5::Package::cards`): the whole picture, reduced
/// so the phone in it stands [`CARD_HEIGHT`] pixels tall, in the picture's own format. The page scales the view's frame
/// by the same measure.
fn small_copy(f: &Folder, v: &View) -> Result<Vec<u8>> {
    let file = &v.picture.file;
    let format = ngfxe_skin::v5::format_of(file).with_context(|| format!("{file} is no raster picture"))?;
    let bytes = f.file(file).with_context(|| format!("{file} is not in the package"))?;
    let whole = ngfxe_skin::picture::decode(bytes, format)?;
    let to = |side: usize| (side * usize::from(CARD_HEIGHT)).div_ceil(usize::from(v.frame[3]));
    let small = ngfxe_skin::cutout::reduce_cutout(&whole, to(whole.width), to(whole.height)).map_err(|e| anyhow!(e))?;
    Ok(ngfxe_skin::picture::encode(&small, format)?)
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
    use super::*;

    /// A card's picture is small and sharp: every built-in front has a small copy in which the phone stands as tall as
    /// the tallest card's picture needs on a screen of three pixels to one, all of them together under a sixth of the
    /// pictures they stand for.
    #[test]
    fn a_card_has_a_small_copy_of_every_front() {
        let root = crate::util::tree::repo_root();
        let (mut whole, mut small) = (0, 0);
        for b in crate::checks::skins::builtin(&root).unwrap() {
            let f = &b.folder;
            for v in f.package.looks.iter().filter_map(ngfxe_skin::v5::Look::front) {
                let file = &v.picture.file;
                assert!(
                    f.package.cards().iter().any(|c| c.picture.file == *file),
                    "{file}: its phone is {} pixels tall, a card's {CARD_HEIGHT}",
                    v.frame[3]
                );
                let copy = small_copy(f, v).unwrap();
                let p = ngfxe_skin::picture::decode_webp(&copy).unwrap();
                let [w, h] = f.sizes()[file];
                let tall = p.height * usize::from(v.frame[3]) / usize::from(h);
                assert!(
                    tall.abs_diff(usize::from(CARD_HEIGHT)) <= 1,
                    "{file}: {tall} pixels tall"
                );
                assert!(
                    (p.width * usize::from(h)).abs_diff(p.height * usize::from(w)) <= usize::from(w.max(h)),
                    "{file}: {} x {} of {w} x {h}",
                    p.width,
                    p.height
                );
                whole += f.file(file).unwrap().len();
                small += copy.len();
            }
        }
        assert!(
            small > 0 && small * 6 < whole,
            "{small} bytes of small copies, {whole} of whole pictures"
        );
    }

    /// The page asks for the copies this makes: its folder and height are these.
    #[test]
    fn the_page_reads_the_same_small_copies() {
        let ts = std::fs::read_to_string(
            crate::util::tree::repo_root().join("src/emulator/libs/app/ngfxe-core/src/skins.ts"),
        )
        .expect("the page's skin addresses");
        assert!(ts.contains(&format!("export const CARD_HEIGHT = {CARD_HEIGHT};")));
        assert!(ts.contains(&format!("export const CARDS = \"{CARDS}\";")));
    }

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
