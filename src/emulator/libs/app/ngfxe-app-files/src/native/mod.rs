// SPDX-License-Identifier: MPL-2.0

//! On a person's computer (feature `native`): files written where they say and never over another ([`disk`]), and the
//! files helper, the process the desktop app reads a phone's files in ([`helper`], its messages [`wire`]). A file as the
//! command line prints it ([`listed`]), and a memory card from this computer's files ([`card`]).

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the native layer writes a person's files and runs the helper's threads and clock (module docs)"
)]

pub mod card;
pub mod disk;
pub mod helper;
pub mod wire;

use std::path::Path;

pub use ngfxe_fw_media::json::Listed;

use crate::reader::{FLASH_MAX, NAND, Row};

/// `row` as the command line prints it (`ngfxe.files.entry/1`).
#[must_use]
pub fn listed(row: &Row) -> Listed {
    Listed::from(&row.entry)
}

/// The phone's memory in the file at `path`: a flash image, or the NOR of a phone that has a NAND too, whose file lies beside
/// it by the same name (`upp.nand` beside `upp.nor`, `final.nand` beside `final.nor`). The two are one after the other, as the
/// reader takes them; with them, where the second begins.
///
/// # Errors
/// In words: the file does not read, or is larger than any phone's memory.
pub fn read_flash(path: &Path) -> Result<(Vec<u8>, usize), String> {
    let beside = path.with_extension(NAND);
    let files = [path, &beside];
    let files = if path != beside && beside.is_file() {
        &files[..]
    } else {
        &files[..1]
    };
    let mut flash = Vec::new();
    let mut nor = 0;
    for f in files {
        let len = std::fs::metadata(f).map_err(|e| e.to_string())?.len();
        if len.saturating_add(flash.len() as u64) > FLASH_MAX as u64 {
            return Err("it is larger than any phone's memory".to_owned());
        }
        flash.append(&mut std::fs::read(f).map_err(|e| e.to_string())?);
        if nor == 0 {
            nor = flash.len();
        }
    }
    Ok((flash, nor))
}
