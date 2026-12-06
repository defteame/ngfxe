// SPDX-License-Identifier: MPL-2.0

//! The launcher's images on the native file system: each file read and identified by [`crate::image`] (the machine's
//! own resolution, host-free), and the die caches listed, each build's current die being
//! `<cache>/<build>/r<N>/final.nor` of its newest factory revision (a die of an older revision is not the build's),
//! else `<cache>/<build>/final.nor`.

use std::path::{Path, PathBuf};

use ngfxe_app_proto::library::ImageRefusal;
use ngfxe_emu_proto::factory::{DIE, STAMP};

pub use crate::image::PhoneImage;
use crate::image::{factory_stamp_of, factory_variant_of, identify_bytes, size_refusal};

/// The factory's `stamp.json` beside a die: its build, revision (`key.factory`) and SHA-256, and the variant it names.
fn factory_stamp(path: &Path) -> (Option<(String, u32, String)>, Option<String>) {
    let Some(b) = path.parent().and_then(|p| std::fs::read(p.join(STAMP)).ok()) else {
        return (None, None);
    };
    (factory_stamp_of(&b), factory_variant_of(&b))
}

/// Identifies the image at `path`. Never fails: an image that cannot run says why, judged from the file itself where it
/// was read (its size or its bytes, [`PhoneImage::judged`]), never where it is gone or does not open.
#[must_use]
#[inline(never)]
pub fn identify(path: &Path) -> PhoneImage {
    let mut out = PhoneImage::at(path);
    let Ok(meta) = std::fs::metadata(path) else {
        out.refusal = Some(ImageRefusal::Unreadable);
        "cannot be read".clone_into(&mut out.why);
        return out;
    };
    let size = meta.len();
    out.size = size;
    if let Some((kind, why)) = size_refusal(size) {
        (out.refusal, out.why) = (Some(kind), why);
        out.judged = true;
        return out;
    }
    let Ok(bytes) = std::fs::read(path) else {
        "cannot be opened".clone_into(&mut out.why);
        return out;
    };
    identify_bytes(&mut out, &bytes);
    (out.factory, out.variant) = factory_stamp(path);
    out
}

/// A build folder's current die: its newest revision's `r<N>/final.nor` (both hosts' order,
/// [`crate::library::revisions`]), else its own `final.nor`, if any.
#[inline(never)]
fn current_die(build: &Path) -> Option<PathBuf> {
    let names: Vec<String> = std::fs::read_dir(build)
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let die = crate::library::revisions(names.iter().map(String::as_str))
        .into_iter()
        .map(|rev| build.join(rev).join(DIE))
        .find(|die| die.is_file())
        .unwrap_or_else(|| build.join(DIE));
    die.is_file().then_some(die)
}

/// The images of a die cache: each build's current die, identified, by name.
#[must_use]
pub fn scan_cache(dir: &Path) -> Vec<PhoneImage> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let builds: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    let mut out: Vec<PhoneImage> = builds
        .iter()
        .filter_map(|b| current_die(b))
        .map(|die| {
            let mut img = identify(&die);
            img.from_cache = true;
            img
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
