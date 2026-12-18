// SPDX-License-Identifier: MPL-2.0

//! A memory card from this computer's files: new, with files and folders on it, or from an image (the desktop app's *Insert
//! card…*, `ngfxe card`); and this computer's files for one there is (*Add files…* into a card's folder, `ngfxe card add`).

use std::path::{Path, PathBuf};

use crate::PhoneTime;
use crate::card::{Given, Image, new_card_of};

/// The most bytes of files read for a card, and the largest image: more than the largest card holds.
const MOST: u64 = ngfxe_card::FILE_MAX;

fn said(at: &Path) -> impl Fn(std::io::Error) -> String {
    move |e| format!("{}: {e}", at.display())
}

/// What is at `at` for a card, its paths under `under`.
fn gather(at: &Path, under: &str, left: &mut u64, out: &mut Vec<Given>) -> Result<(), String> {
    let meta = std::fs::metadata(at).map_err(said(at))?;
    let time = meta.modified().ok().and_then(ngfxe_host::local::civil);
    let time = time.and_then(|(y, mo, d, h, mi, s)| PhoneTime::new(y, [mo, d, h, mi, s]));
    if !meta.is_dir() {
        *left = left
            .checked_sub(meta.len())
            .ok_or_else(|| String::from("The files are larger than any memory card."))?;
        out.push(Given {
            path: under.to_owned(),
            data: Some(std::fs::read(at).map_err(said(at))?),
            time,
        });
        return Ok(());
    }
    if !under.is_empty() {
        out.push(Given {
            path: under.to_owned(),
            data: None,
            time,
        });
    }
    let listed: Result<Vec<_>, _> = std::fs::read_dir(at).map_err(said(at))?.collect();
    let mut inside = listed.map_err(said(at))?;
    inside.sort_by_key(std::fs::DirEntry::file_name);
    for e in inside {
        // a link could lead anywhere, its own folder too
        if e.file_type().is_ok_and(|t| t.is_symlink()) {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let path = if under.is_empty() {
            name
        } else {
            format!("{under}/{name}")
        };
        gather(&e.path(), &path, left, out)?;
    }
    Ok(())
}

/// A new card of `mb` megabytes (0: the smallest the apps offer that holds them) with what is at `from` on it, by the
/// person's clock: each file at the card's top, a folder's own files and folders there too.
///
/// # Errors
/// In words for a person.
pub fn from_files(mb: u32, from: &[PathBuf]) -> Result<Image, String> {
    let (mut given, mut left) = (Vec::new(), MOST);
    for f in from {
        let name = f.file_name().unwrap_or_default().to_string_lossy();
        gather(f, if f.is_dir() { "" } else { &name }, &mut left, &mut given)?;
    }
    new_card_of(mb, now()?, &given)
}

/// This computer's time, as a card's files have it.
///
/// # Errors
/// In words for a person: the clock is not set.
pub fn now() -> Result<PhoneTime, String> {
    let (y, mo, d, h, mi, s) = ngfxe_host::local::now();
    PhoneTime::new(y, [mo, d, h, mi, s]).ok_or_else(|| String::from("This computer's clock is not set."))
}

/// What is at `from` for a card there is: each file under its name, a folder under its own with all that is in it.
///
/// # Errors
/// In words for a person.
pub fn given(from: &[PathBuf]) -> Result<Vec<Given>, String> {
    let (mut given, mut left) = (Vec::new(), MOST);
    for f in from {
        let name = f.file_name().unwrap_or_default().to_string_lossy();
        gather(f, &name, &mut left, &mut given)?;
    }
    Ok(given)
}

/// The card in the file `at`: a raw image, or a card's file.
///
/// # Errors
/// In words for a person.
pub fn from_image(at: &Path) -> Result<Image, String> {
    if std::fs::metadata(at).map_err(said(at))?.len() > MOST {
        return Err(format!("{}: larger than any memory card here (1 GB)", at.display()));
    }
    let b = std::fs::read(at).map_err(said(at))?;
    Image::open(&b).map_err(|e| format!("{}: {e}", at.display()))
}
