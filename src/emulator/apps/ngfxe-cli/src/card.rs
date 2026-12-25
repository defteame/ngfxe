// SPDX-License-Identifier: MPL-2.0

//! `ngfxe card new|image|add|delete`: a memory card's file (`docs/formats/memory-card.md`), as a run lays it from beside the
//! phone's flash image (`final.mmc` beside `final.nor`): a new card, formatted, with a person's files and folders on it; a card as
//! a raw image for a card reader; and files added to a card or deleted from it in place, as a card reader does (a card's file
//! stays one, a raw image stays raw). `new` and `image` write over no file; `add` gives a file beside one of its name another
//! name.

use std::path::{Path, PathBuf};

use clap::Subcommand;
use ngfxe_app_files::card::{Image, MAGIC, add_files, delete_files, told};
use ngfxe_app_files::native::card::{from_files, from_image, given, now};
use ngfxe_host::console::{Console, To};
use ngfxe_host::{exit, files};

/// `ngfxe card`'s commands.
#[derive(Subcommand, Debug)]
pub(crate) enum Cmd {
    /// Make a new card, with files and folders on it
    New {
        /// The card's file (FLASH.mmc beside FLASH.nor is in the phone's slot)
        #[arg(value_name = "CARD")]
        card: PathBuf,
        /// Files and folders to put on it; a folder's own files and folders go to the card's top
        #[arg(value_name = "FILE|DIR")]
        files: Vec<PathBuf>,
        /// Its size in megabytes: 32, 64, 128, 256 or 512
        #[arg(long, value_name = "MB", default_value_t = 32)]
        size: u32,
    },
    /// Write a card as a raw image, every sector in order
    Image {
        /// The card's file
        #[arg(value_name = "CARD")]
        card: PathBuf,
        /// The raw image
        #[arg(value_name = "IMAGE")]
        out: PathBuf,
    },
    /// Add files and folders to a card, as a card reader does: a file beside one of its name gets a number
    Add {
        /// The card's file, or a raw image
        #[arg(value_name = "CARD")]
        card: PathBuf,
        /// Files and folders to put on it, a folder under its own name
        #[arg(value_name = "FILE|DIR", required = true)]
        files: Vec<PathBuf>,
        /// The card's folder they go into, by its names from the top ("Music files", "Images/Holiday"); made where it is not
        /// there
        #[arg(long, value_name = "FOLDER", default_value = "")]
        into: String,
    },
    /// Delete files from a card, as a card reader does
    Delete {
        /// The card's file, or a raw image
        #[arg(value_name = "CARD")]
        card: PathBuf,
        /// The files, each by its path from the card's top ("Music files/Song.mp3")
        #[arg(value_name = "PATH", required = true)]
        paths: Vec<String>,
    },
}

/// Writes `bytes` to `at`, where nothing is.
fn write_new(at: &Path, bytes: &[u8]) -> Result<(), String> {
    if at.symlink_metadata().is_ok() {
        return Err(format!("{}: there already; nothing is written over", at.display()));
    }
    files::write_atomic(at, &files::process_tmp(at), bytes).map_err(|e| format!("{}: {}", at.display(), e.error))
}

fn new(card: &Path, from: &[PathBuf], mb: u32) -> Result<String, String> {
    let image = from_files(mb, from)?;
    write_new(card, &image.to_file())?;
    let files = told(&image).files;
    Ok(format!("card      {} ({mb} MB, {files} file(s))", card.display()))
}

/// The card at `at` changed by `change`, written back as it was given: a card's file, or a raw image.
fn changed(at: &Path, change: impl FnOnce(&mut Image) -> Result<String, String>) -> Result<String, String> {
    let mut card = from_image(at)?;
    let raw = std::fs::read(at)
        .map(|b| !b.starts_with(&MAGIC))
        .map_err(|e| format!("{}: {e}", at.display()))?;
    let line = change(&mut card)?;
    let bytes = if raw { card.raw() } else { card.to_file() };
    files::write_atomic(at, &files::process_tmp(at), &bytes).map_err(|e| format!("{}: {}", at.display(), e.error))?;
    Ok(line)
}

/// Names from the top, `/`- or `\`-separated.
fn names(path: &str) -> Vec<String> {
    path.split(['/', '\\'])
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .collect()
}

fn add(card: &Path, from: &[PathBuf], into: &str) -> Result<String, String> {
    let given = given(from)?;
    let now = now()?;
    changed(card, |c| {
        let put = add_files(c, Some(&names(into)), &given, now)?;
        let (used, room) = told(c).space.unwrap_or_default();
        let mut line = format!("card      {} ({} of {} bytes used)", card.display(), used, room);
        for p in put {
            line.push_str(&format!("\nadded     {p}"));
        }
        Ok(line)
    })
}

fn delete(card: &Path, paths: &[String]) -> Result<String, String> {
    let files: Vec<(Vec<String>, String)> = paths
        .iter()
        .map(|p| {
            let mut n = names(p);
            let name = n.pop().unwrap_or_default();
            (n, name)
        })
        .collect();
    changed(card, |c| {
        delete_files(c, &files)?;
        let (used, room) = told(c).space.unwrap_or_default();
        Ok(format!(
            "card      {} ({} of {} bytes used, {} file(s) deleted)",
            card.display(),
            used,
            room,
            files.len()
        ))
    })
}

fn image(card: &Path, out: &Path) -> Result<String, String> {
    let raw = from_image(card)?.raw();
    write_new(out, &raw)?;
    Ok(format!("image     {} ({} bytes)", out.display(), raw.len()))
}

/// The command.
pub(crate) fn main(cmd: &Cmd, con: &mut Console) -> u8 {
    let out = match cmd {
        Cmd::New { card, .. } | Cmd::Add { card, .. } | Cmd::Delete { card, .. } => card,
        Cmd::Image { out, .. } => out,
    };
    let done = if files::inside_git_tree(out) {
        Err(format!(
            "refusing to write {}: it is inside a git work tree",
            out.display()
        ))
    } else {
        match cmd {
            Cmd::New { card, files, size } => new(card, files, *size),
            Cmd::Image { card, out } => image(card, out),
            Cmd::Add { card, files, into } => add(card, files, into),
            Cmd::Delete { card, paths } => delete(card, paths),
        }
    };
    match done {
        Ok(line) => {
            con.line(To::Out, &line);
            exit::OK
        }
        Err(why) => {
            con.line(To::Err, &format!("ngfxe card: {why}"));
            exit::REJECTED
        }
    }
}
