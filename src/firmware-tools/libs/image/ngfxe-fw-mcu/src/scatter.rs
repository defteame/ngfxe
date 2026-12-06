// SPDX-License-Identifier: MPL-2.0

//! The RW scatter record, resolved per image: one row of the linker's region table that [`crate::regions`] reads as
//! a whole (`(load address, execution address, bytes to copy)`), the one whose execution address is the RW region's.
//!
//! The ARM linker emits a 12-byte scatter record `{src, dst, size}` per execution region; `__scatterload` copies
//! `size` bytes from flash `src` to `dst` before `main()`. The record whose `dst` is `0x200` is the initialised RW
//! region, so the flash byte behind a recorded RAM address `ram` is `src + (ram - 0x200)`. The record moves in every
//! build (five `src` values over five RH-20 versions alone), so it is scanned for, never tabled.
//!
//! The scan: a 4-byte stride; a big-endian `{src, dst, size}`; keep it when `dst == 0x200`, `src` lies inside the image
//! and `0x800 <= size <= 0x40000`; require exactly one survivor. Measured: one hit in 30/30 decrypted corpus
//! images, none in the two ciphertext controls \[C\]. Each predicate is load-bearing (`dst` alone leaves 24–41
//! candidates per image; adding `src`, 2–6). `src + size` inside the image holds in all 30 but is a consequence, not a
//! defining property, and is deliberately not tested.

use alloc::vec::Vec;

use ngfxe_bytes::endian::be_u32;

/// The RW execution region's run address; below it are the exception vectors and their literals.
pub const RW_DST: u32 = 0x0000_0200;
/// One scatter record: three big-endian words.
pub const REC_SIZE: usize = 12;
/// The scan stride: the table and its records are word-aligned.
pub const STRIDE: usize = 4;
/// The size window's lower end (inclusive); the corpus spans `0x2C40..0x137C8`.
pub const LEN_MIN: u32 = 0x0000_0800;
/// The size window's upper end (inclusive).
pub const LEN_MAX: u32 = 0x0004_0000;
/// How many candidates a scan reports in detail; [`Scan::count`] still reports the true total.
pub const MAX_HITS: usize = 8;

/// One scatter record that passed every predicate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RwRecord {
    /// The flash address of the 12-byte record itself (not of the data it copies).
    pub va: u32,
    /// The flash address of the first copied byte.
    pub src: u32,
    /// The run address, [`RW_DST`] by construction.
    pub dst: u32,
    /// The bytes copied.
    pub size: u32,
}

/// Everything one image yielded, ambiguity included.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// The flash base the image was scanned at.
    pub flash_base: u32,
    /// The image size.
    pub image_size: u32,
    /// Every match, even beyond [`MAX_HITS`].
    pub count: u32,
    /// Whether `count` exceeded [`MAX_HITS`].
    pub truncated: bool,
    /// The first [`MAX_HITS`] matches, in address order.
    pub hits: Vec<RwRecord>,
}

/// Why no record was resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ScatterError {
    /// An image wider than 32 bits: a caller bug, not an image (`ERR_INVAL`).
    #[error("an image larger than 4 GiB")]
    TooLarge,
    /// Zero or several records: "this image did not tell me" (`ERR_FORMAT`).
    #[error("{count} RW scatter records, not exactly one")]
    NotOne {
        /// How many matched.
        count: u32,
    },
}

/// The three predicates.
fn keep(src: u32, dst: u32, size: u32, flash_base: u32, image_size: u32) -> bool {
    if dst != RW_DST {
        return false;
    }
    if src < flash_base || src.wrapping_sub(flash_base) >= image_size {
        return false;
    }
    (LEN_MIN..=LEN_MAX).contains(&size)
}

/// Every candidate record of `image` loaded at `flash_base`: never picks a winner.
///
/// # Errors
/// [`ScatterError::TooLarge`] for an image wider than 32 bits.
pub fn scan(image: &[u8], flash_base: u32) -> Result<Scan, ScatterError> {
    let image_size = u32::try_from(image.len()).map_err(|_| ScatterError::TooLarge)?;
    let mut out = Scan {
        flash_base,
        image_size,
        ..Scan::default()
    };
    let Some(limit) = image.len().checked_sub(REC_SIZE) else {
        return Ok(out); // shorter than one record: legal, and yields nothing
    };
    let mut off = 0usize;
    while off <= limit {
        let (Some(src), Some(dst), Some(size)) = (
            be_u32(image, off),
            be_u32(image, off.saturating_add(4)),
            be_u32(image, off.saturating_add(8)),
        ) else {
            break;
        };
        if keep(src, dst, size, flash_base, image_size) {
            if out.hits.len() < MAX_HITS {
                out.hits.push(RwRecord {
                    va: flash_base.wrapping_add(off as u32),
                    src,
                    dst,
                    size,
                });
            } else {
                out.truncated = true;
            }
            out.count = out.count.saturating_add(1);
        }
        off = off.saturating_add(STRIDE);
    }
    Ok(out)
}

/// The strict form: exactly one record, or refuse. Taking `hits[0]` of an ambiguous scan would turn the resolver into a
/// generator of confident nonsense.
///
/// # Errors
/// [`ScatterError::TooLarge`], or [`ScatterError::NotOne`] when the scan found zero or several.
pub fn resolve(image: &[u8], flash_base: u32) -> Result<RwRecord, ScatterError> {
    let s = scan(image, flash_base)?;
    match (s.count, s.hits.first()) {
        (1, Some(r)) => Ok(*r),
        (count, _) => Err(ScatterError::NotOne { count }),
    }
}
