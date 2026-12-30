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

use std::io::Read as _;
use std::path::Path;

use ngfxe_card::{disk as chip, volumes};
pub use ngfxe_fw_media::json::Listed;

use crate::reader::{FLASH_MAX, NAND, Row};

/// `row` as the command line prints it (`ngfxe.files.entry/1`).
#[must_use]
pub fn listed(row: &Row) -> Listed {
    Listed::from(&row.entry)
}

/// A phone's memory, read from the files it is kept as.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    /// What the reader takes ([`crate::reader::Reader::flash`]).
    pub bytes: Vec<u8>,
    /// What it takes before, of a phone that starts from images in a DiskOnChip ([`crate::reader::Reader::images`]).
    pub images: Option<Vec<u8>>,
    nor: Nor,
}

/// Where a phone's NOR is, which says whose phone it is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Nor {
    /// As many of the first bytes the reader takes.
    First(usize),
    /// Not among them: the phone keeps its files on a DiskOnChip.
    Apart(Vec<u8>),
}

impl Default for Nor {
    fn default() -> Nor {
        Nor::First(0)
    }
}

impl Memory {
    /// The memory of a phone whose NOR is `nor`, with the NAND's or the DiskOnChip's file `beside` it; empty: it has
    /// none.
    ///
    /// # Errors
    /// In words: the DiskOnChip's file does not read.
    pub fn of(nor: Vec<u8>, beside: Vec<u8>) -> Result<Memory, String> {
        let place = if chip::is_chip(&beside, beside.len() as u64) {
            Nor::Apart(nor.clone())
        } else {
            Nor::First(nor.len())
        };
        let mut images = None;
        let bytes = volumes::files_in(nor, beside, |v| images = Some(v.bytes())).map_err(|e| e.to_string())?;
        Ok(Memory {
            bytes,
            images,
            nor: place,
        })
    }

    /// The phone's NOR.
    #[must_use]
    pub fn nor(&self) -> &[u8] {
        match &self.nor {
            Nor::First(n) => self.bytes.get(..*n).unwrap_or_default(),
            Nor::Apart(nor) => nor,
        }
    }
}

/// The phone's memory in the file at `path`: a flash image, or the NOR of a phone that has a NAND or a DiskOnChip too,
/// whose file lies beside it by the same name (`upp.nand` beside `upp.nor`, `final.nand` beside `final.nor`).
///
/// # Errors
/// In words: the file does not read, or is larger than any phone's memory.
pub fn read_flash(path: &Path) -> Result<Memory, String> {
    let first = read_part(path, FLASH_MAX)?;
    if chip::is_chip(&first, first.len() as u64) {
        return Memory::of(Vec::new(), first);
    }
    let beside = path.with_extension(NAND);
    let second = if path != beside && beside.is_file() {
        read_part(&beside, FLASH_MAX.saturating_sub(first.len()))?
    } else {
        Vec::new()
    };
    Memory::of(first, second)
}

/// The file at `path`, of `most` bytes at most, a DiskOnChip's of as many as one has.
fn read_part(path: &Path, most: usize) -> Result<Vec<u8>, String> {
    let said = |e: std::io::Error| e.to_string();
    let mut f = std::fs::File::open(path).map_err(said)?;
    let mut bytes = Vec::new();
    f.by_ref()
        .take(chip::MAGIC.len() as u64)
        .read_to_end(&mut bytes)
        .map_err(said)?;
    let len = f.metadata().map_err(said)?.len();
    let most = if chip::is_chip(&bytes, len) {
        chip::FILE_MAX
    } else {
        most as u64
    };
    if len > most {
        return Err("it is larger than any phone's memory".to_owned());
    }
    f.read_to_end(&mut bytes).map_err(said)?;
    Ok(bytes)
}
