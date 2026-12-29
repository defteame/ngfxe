// SPDX-License-Identifier: MPL-2.0

//! The images in a communicator's DiskOnChip, found as its boot code has to find them: from the chip's cells alone, by
//! what the maker's flash loader writes there.
//!
//! \[C:run: read off a chip that the 9500's own loader laid from a package of 05.22 ([`crate::flash_host`]): by these
//! rules the package's twelve images come back whole, the directory's sum, every image's and every header's right\]
//!
//! **Units and sectors.** A unit is a block of each plane, so 128 sectors, the even ones on the first plane. Beside a
//! sector in use stand its number in the unit and `0xB8`; beside a unit's first cell also the unit's number in its
//! volume and the unit it goes on from, counted from the volume's first, or `0xFFFF`. A volume's unit is then a chain:
//! a sector is in the newest unit of it that holds one of its number, in the last such cell, as cells are written in
//! their order.
//!
//! **The volumes.** One of a floor's first units starts with `CNAND` and names two volumes, each with its first and
//! last unit, counted over the chip. One of all the floors' volumes holds the images, another the user's disk.
//!
//! **The directory** is a volume's first KiB, with a second copy 16 KiB on: a row for each image with its id, its place
//! in the volume, its sectors, its bytes, their sum and a name. Its sums are Adler-32s that begin at 0, not at 1.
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
use alloc::vec;
use alloc::vec::Vec;

use miniz_oxide::inflate::decompress_to_vec_with_limit;
use ngfxe_bytes::endian::{le_u16, le_u32};
use ngfxe_digest::sum::adler32;
use ngfxe_part_mem::docg3::array::{Array, BLOCKS, CELL, ERASED, PAGE, PAGES};

/// The id of the loader a phone starts with; the one that starts the maker's test image has another.
pub const LOADER: u32 = 1;

/// A unit's sectors.
pub const SECTORS: usize = 2 * PAGES;
/// A floor's units.
pub const UNITS: usize = BLOCKS / 2;
/// What stands beside a sector in use, after its number.
pub const IN_USE: u8 = 0xB8;
/// The page that names a floor's volumes starts so.
pub const VOLUMES: &[u8] = b"CNAND\0";
/// Where in it a volume's row starts.
pub const VOLUME_ROWS: [usize; 2] = [0x3C, 0x74];
/// The directory's first word.
pub const DIRECTORY: u32 = 0x1234_5678;
/// Where a directory's rows start, and the bytes of one.
pub const ROWS: (usize, usize) = (0x34, 0x28);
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

/// Where a volume's directory lies, and its copy.
const DIRECTORIES: [usize; 2] = [0, 0x4000];
/// A directory's bytes, no more than its copy leaves.
const DIRECTORY_BYTES: core::ops::RangeInclusive<usize> = ROWS.0..=DIRECTORIES[1];
/// A sector's number in its unit, of the byte beside it.
const NUMBER: u8 = 0x7F;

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
    let (volume, directory) = directory(chip)?;
    let row = rows(&directory)
        .find(|r| le_u32(r, 0) == Some(LOADER))
        .ok_or("its directory names no loader")?;
    let stored = volume.read(word(row, 4), word(row, 12));
    if le_u32(row, 16) != Some(sum(&stored)) {
        return Err("its loader's sum is wrong");
    }
    image(&stored).ok_or("its loader has no header to start it by")
}

/// The versions of the images in the DiskOnChip `chip`, in the directory's order; an image without a whole header has
/// none.
#[must_use]
pub fn versions(chip: &Array) -> Vec<Version> {
    let Ok((volume, directory)) = directory(chip) else {
        return Vec::new();
    };
    let version = |row: &[u8]| {
        let h = header(&volume.read(word(row, 4), HEADER))?;
        Some((le_u32(row, 0)?, h[VERSION..].try_into().ok()?))
    };
    rows(&directory).filter_map(version).collect()
}

/// The directory of images and the volume it is of.
fn directory(chip: &Array) -> Result<(Volume<'_>, Vec<u8>), &'static str> {
    let volumes = volumes(chip);
    if volumes.is_empty() {
        return Err("it is not formatted");
    }
    volumes
        .into_iter()
        .find_map(|(first, last)| {
            let v = Volume::of(chip, first, last);
            let d = v.directory()?;
            Some((v, d))
        })
        .ok_or("it holds no directory of images")
}

/// A directory's rows, one an image.
fn rows(directory: &[u8]) -> impl Iterator<Item = &[u8]> {
    let rows = directory.get(ROWS.0..).unwrap_or_default().chunks_exact(ROWS.1);
    rows.take(word(directory, 0x28))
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

/// The directory's sum of `bytes`: an Adler-32 begun at 0.
#[must_use]
pub fn sum(bytes: &[u8]) -> u32 {
    const MODULUS: u32 = 65_521;
    let (low, high) = (adler32(bytes) & 0xFFFF, adler32(bytes) >> 16);
    // the 1 it begins at is once in the low half and once for each byte in the high one
    let ones = (bytes.len() % MODULUS as usize) as u32;
    (((high + MODULUS - ones) % MODULUS) << 16) | ((low + MODULUS - 1) % MODULUS)
}

/// The word at `at` as a length or a place; one past the bytes is 0.
fn word(bytes: &[u8], at: usize) -> usize {
    le_u32(bytes, at).unwrap_or(0) as usize
}

/// Cell `n` of unit `unit`.
fn cell(chip: &Array, unit: usize, n: usize) -> [u8; CELL] {
    let mut out = [ERASED; CELL];
    chip.read((2 * unit + n % 2) * PAGES + n / 2, &mut out);
    out
}

/// The volumes the floors' tables name: the first and the last unit of each.
fn volumes(chip: &Array) -> Vec<(usize, usize)> {
    let units = chip.pages() / SECTORS;
    let mut found = Vec::new();
    for floor in (0..units).step_by(UNITS) {
        let table = (floor..floor + UNITS)
            .map(|u| cell(chip, u, 0))
            .find(|c| c.starts_with(VOLUMES));
        for row in table.iter().flat_map(|t| VOLUME_ROWS.map(|at| &t[at..PAGE])) {
            let (first, last) = (word(row, 0x14), word(row, 0x18));
            // a row not used is blank, and a volume that goes on on the next floor has its end there
            if word(row, 0) != 0 && first <= last && last < units {
                found.push((first, last));
            }
        }
    }
    found
}

/// What stands beside a unit's first cell.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct Unit {
    /// The unit's number in its volume.
    number: u16,
    /// The unit it goes on from, counted from the volume's first.
    before: u16,
}

/// A volume of the chip.
struct Volume<'a> {
    chip: &'a Array,
    /// Its first unit.
    first: usize,
    /// Its units; `None`: not in use.
    units: Vec<Option<Unit>>,
}

impl<'a> Volume<'a> {
    fn of(chip: &'a Array, first: usize, last: usize) -> Volume<'a> {
        let unit = |u| {
            let c = cell(chip, u, 0);
            let beside = &c[PAGE..];
            (beside[1] == IN_USE).then_some(Unit {
                number: le_u16(beside, 2)?,
                before: le_u16(beside, 4)?,
            })
        };
        Volume {
            chip,
            first,
            units: (first..=last).map(unit).collect(),
        }
    }

    /// Where each sector of the volume's unit `number` lies: the unit, from the volume's first, and the cell.
    fn sectors(&self, number: usize) -> Vec<Option<(usize, usize)>> {
        let of = |u: usize| {
            let its = self.units.get(u).copied().flatten()?;
            (usize::from(its.number) == number).then_some((u, usize::from(its.before)))
        };
        let chain: Vec<(usize, usize)> = (0..self.units.len()).filter_map(of).collect();
        // the newest is the one no other goes on from
        let mut next = chain
            .iter()
            .find(|(u, _)| chain.iter().all(|(_, before)| before != u))
            .copied();
        let mut at = vec![None; SECTORS];
        for _ in 0..chain.len() {
            let Some((u, before)) = next else { break };
            let mut here = vec![None; SECTORS];
            for n in 0..SECTORS {
                let c = cell(self.chip, self.first + u, n);
                if c[PAGE + 1] == IN_USE {
                    here[usize::from(c[PAGE] & NUMBER)] = Some((u, n));
                }
            }
            for (a, h) in at.iter_mut().zip(here) {
                *a = a.or(h);
            }
            next = of(before);
        }
        at
    }

    /// The volume's `len` bytes from the sector at byte `at`; a sector never written reads as erased.
    fn read(&self, at: usize, len: usize) -> Vec<u8> {
        let len = len.min(self.units.len() * SECTORS * PAGE);
        let mut out = Vec::with_capacity(len.next_multiple_of(PAGE));
        let mut unit = (usize::MAX, Vec::new());
        for s in at / PAGE..at / PAGE + len.div_ceil(PAGE) {
            if unit.0 != s / SECTORS {
                unit = (s / SECTORS, self.sectors(s / SECTORS));
            }
            match unit.1.get(s % SECTORS).copied().flatten() {
                Some((u, n)) => out.extend_from_slice(&cell(self.chip, self.first + u, n)[..PAGE]),
                None => out.resize(out.len() + PAGE, ERASED),
            }
        }
        out.truncate(len);
        out
    }

    /// The volume's directory of images, or its copy where the first fails its sum; `None`: it has neither.
    fn directory(&self) -> Option<Vec<u8>> {
        DIRECTORIES.into_iter().find_map(|at| {
            let head = self.read(at, ROWS.0);
            let len = word(&head, 12);
            if le_u32(&head, 0) != Some(DIRECTORY) || !DIRECTORY_BYTES.contains(&len) {
                return None;
            }
            let whole = self.read(at, len);
            (le_u32(&whole, 4) == whole.get(8..).map(sum)).then_some(whole)
        })
    }
}
