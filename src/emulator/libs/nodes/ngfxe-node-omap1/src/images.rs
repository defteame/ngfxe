// SPDX-License-Identifier: MPL-2.0

//! The images in a communicator's DiskOnChip, found as its boot code has to find them: from the chip's cells alone, by
//! what the maker's flash loader writes there.
//!
//! \[C:run: read off a chip that the 9500's own loader laid from a package of 05.22 ([`crate::flash_host`]): by these
//! rules the package's twelve images come back whole, every header's sum right\]
//!
//! **The volumes** and where their sectors lie are [`ngfxe_card::volumes`]'s, and the directory of the images in one of
//! them is [`ngfxe_card::images`]'s.
//!
//! **An image** starts with a header of 56 bytes: its words are [`IMAGE`], the header's sum with this word 0, the sum
//! and the bytes of the image as it runs, how it lies in the chip ([`STORED`] or [`PACKED`]), the sum and the bytes of
//! what lies there, where it is loaded and entered, and its version's text. The sums are the Adler-32s zlib gives.
//! \[C:run: all of it holds for 176 images in the packages of the 7710, the 9500 and their relatives; C:fw: the texts
//! of the 7710's loader name the words\]
//!
//! The 9500's loader lies there as it runs, the 7710's packed: raw DEFLATE, by the zlib 1.1.4 its own code names, to
//! exactly the bytes the header says.

use alloc::boxed::Box;
use alloc::vec::Vec;

use miniz_oxide::inflate::decompress_to_vec_with_limit;
use ngfxe_bytes::endian::le_u32;
use ngfxe_card::images::{Row, directory as rows_of, sum};
use ngfxe_card::volumes::{Volume, volumes};
use ngfxe_digest::sum::adler32;
use ngfxe_part_mem::docg3::array::Array;

/// The id of the loader a phone starts with; the one that starts the maker's test image has another.
pub const LOADER: u32 = 1;

/// An image's first word.
pub const IMAGE: u32 = 0x9912_3456;
/// The bytes of an image's header.
pub const HEADER: usize = 56;
/// Where in it the text of the image's version starts; it goes to the header's end, with zeros behind it.
pub const VERSION: usize = 0x24;
/// The header's word for an image that lies in the chip as it runs.
pub const STORED: u32 = 0;
/// The header's word for one that lies there as raw DEFLATE.
pub const PACKED: u32 = 1;

/// An image that runs where it is loaded.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    /// Where its bytes go.
    pub load: u32,
    /// Where it is entered.
    pub entry: u32,
    /// Its bytes, without its header.
    pub bytes: Box<[u8]>,
}

/// An image's id and the text of its version.
pub type Version = (u32, [u8; HEADER - VERSION]);

/// The loader a phone starts with, out of the DiskOnChip `chip`.
///
/// # Errors
///
/// Why there is none, in words: nothing was laid in the chip, or what lies there fails a sum.
pub fn loader(chip: &Array) -> Result<Image, &'static str> {
    let (volume, rows) = directory(chip)?;
    let row = rows
        .iter()
        .find(|r| r.id == LOADER)
        .ok_or("its directory names no loader")?;
    let stored = volume.read(row.at, row.len);
    if row.sum != sum(&stored) {
        return Err("its loader's sum is wrong");
    }
    image(&stored).ok_or("its loader has no header to start it by")
}

/// The versions of the images in the DiskOnChip `chip`, in the directory's order; an image without a whole header has
/// none.
#[must_use]
pub fn versions(chip: &Array) -> Vec<Version> {
    let Ok((volume, rows)) = directory(chip) else {
        return Vec::new();
    };
    let version = |row: &Row| {
        let h = header(&volume.read(row.at, HEADER))?;
        Some((row.id, h[VERSION..].try_into().ok()?))
    };
    rows.iter().filter_map(version).collect()
}

/// The directory of images and the volume it is of.
fn directory(chip: &Array) -> Result<(Volume<'_>, Vec<Row>), &'static str> {
    let volumes = volumes(chip.disk());
    if volumes.is_empty() {
        return Err("it is not formatted");
    }
    volumes
        .into_iter()
        .find_map(|v| {
            let rows = rows_of(|at, len| v.read(at, len))?;
            Some((v, rows))
        })
        .ok_or("it holds no directory of images")
}

/// The header `stored` starts with; `None`: none, or one whose own sum is wrong.
fn header(stored: &[u8]) -> Option<[u8; HEADER]> {
    let header: [u8; HEADER] = stored.get(..HEADER)?.try_into().ok()?;
    let mut summed = header;
    summed[4..8].fill(0);
    let whole = le_u32(&header, 0) == Some(IMAGE) && le_u32(&header, 4) == Some(adler32(&summed));
    whole.then_some(header)
}

/// The image `stored`, its header first, unpacked where it lies there packed; `None`: no header, one whose sums or
/// bytes are wrong, or one that lies there in another way.
fn image(stored: &[u8]) -> Option<Image> {
    let header = header(stored)?;
    let laid = stored.get(HEADER..)?.get(..word(&header, 0x18))?;
    if le_u32(&header, 0x14) != Some(adler32(laid)) {
        return None;
    }
    let len = word(&header, 0x0C);
    let bytes: Box<[u8]> = match le_u32(&header, 0x10)? {
        STORED => laid.into(),
        PACKED => decompress_to_vec_with_limit(laid, len).ok()?.into(),
        _ => return None,
    };
    let runs = bytes.len() == len && le_u32(&header, 8) == Some(adler32(&bytes));
    runs.then_some(Image {
        load: le_u32(&header, 0x1C)?,
        entry: le_u32(&header, 0x20)?,
        bytes,
    })
}

/// The word at `at` as a length or a place; one past the bytes is 0.
fn word(bytes: &[u8], at: usize) -> usize {
    le_u32(bytes, at).unwrap_or(0) as usize
}
