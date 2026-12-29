// SPDX-License-Identifier: MPL-2.0

//! A Symbian OS phone's C:, by either way its phones keep it: the log of a Series 60 phone's NOR (`ngfxe-fmt-lffs`), or
//! a FAT16 volume (`ngfxe-fmt-fat`), as the communicators and the 7710 have it on their DiskOnChip.
//!
//! The chip's own software spreads such a volume over the chip; the image read here is the volume as the phone sees it
//! ([`ngfxe_card::volumes::drive`]), up to the last of its units in use.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_card::disk::ERASED;
use ngfxe_card::volumes::{UNIT, is_boot_sector};
use ngfxe_fmt_fat::{File, Limits, Volume};
use ngfxe_fmt_lffs as log;
use ngfxe_fmt_lffs::Node;

use crate::entry::{DIRECTORY_ENTRY, PhoneTime};
use crate::{MAX_DEPTH, MAX_ENTRIES, Refusal, merged};

/// Whether `image` is a phone's C: by itself, a FAT volume from its boot sector on.
#[must_use]
pub(super) fn is_volume(image: &[u8]) -> bool {
    is_boot_sector(image) && Volume::open(image).is_ok()
}

/// Whether `image` is what stands for a C: the phone has not made yet ([`ngfxe_card::volumes::drive`]).
pub(super) fn is_unmade(image: &[u8]) -> bool {
    image.len() == UNIT && image.iter().all(|b| *b == ERASED)
}

/// The FAT volume that is a phone's C:.
#[derive(Clone, Debug)]
pub(super) struct Fat<'a> {
    bytes: &'a [u8],
    volume: Volume<'a>,
    nodes: Vec<Node>,
    /// The files and folders by the numbers of their nodes, which are their directory entries' in the volume.
    files: BTreeMap<u32, File>,
}

/// A phone's C:.
#[derive(Clone, Debug)]
pub(super) enum Drive<'a> {
    Log(log::Drive<'a>),
    Fat(Fat<'a>),
}

/// `f`, whose directory entry is numbered `number`, as a node.
fn node(number: u32, f: &File) -> Node {
    let time = f.time.and_then(|t| PhoneTime::new(t.year, t.mdhms));
    Node {
        number,
        folder: f.folder.clone(),
        name: f.name.clone(),
        is_folder: f.is_folder(),
        size: f.size,
        attrs: f.attrs.into(),
        time: time.map_or(0, PhoneTime::symbian),
        // its chain ends before its size does
        writing: f.short,
    }
}

impl<'a> Drive<'a> {
    /// The drive in `area`, a log.
    pub(super) fn log(area: &'a [u8]) -> Result<Drive<'a>, Refusal> {
        log::Drive::open(area).map(Drive::Log).map_err(Refusal::Drive)
    }

    /// The drive in `bytes`, a volume ([`is_volume`]).
    pub(super) fn fat(bytes: &'a [u8]) -> Result<Drive<'a>, Refusal> {
        let volume = Volume::open(bytes).map_err(|_| Refusal::NoVolume)?;
        let limits = Limits {
            entries: MAX_ENTRIES.saturating_add(1),
            depth: MAX_DEPTH,
        };
        let numbered = |f: File| Some((u32::try_from(f.at.checked_div(DIRECTORY_ENTRY)?).ok()?, f));
        let files: Vec<(u32, File)> = volume.files(&limits).into_iter().filter_map(numbered).collect();
        if files.len() > MAX_ENTRIES {
            return Err(Refusal::TooMany(files.len()));
        }
        Ok(Drive::Fat(Fat {
            bytes,
            volume,
            nodes: files.iter().map(|(n, f)| node(*n, f)).collect(),
            files: files.into_iter().collect(),
        }))
    }

    /// Its files and folders, a folder before what is in it.
    pub(super) fn nodes(&self) -> &[Node] {
        match self {
            Drive::Log(d) => d.nodes(),
            Drive::Fat(d) => &d.nodes,
        }
    }

    /// The bytes of the file `number`; `None` for a folder's number, or none's.
    pub(super) fn read(&self, number: u32) -> Option<Vec<u8>> {
        match self {
            Drive::Log(d) => d.read(number),
            Drive::Fat(d) => Some(d.volume.read(d.file(number)?)),
        }
    }

    /// Where in the drive the bytes of the file `number` are, in the file's order, each with its offset in the file.
    pub(super) fn pieces(&self, number: u32) -> Vec<(u64, Range<usize>)> {
        match self {
            Drive::Log(d) => d.pieces(number),
            Drive::Fat(d) => {
                let mut at = 0u64;
                let runs = d.file(number).map(|f| f.runs.as_slice()).unwrap_or_default();
                runs.iter()
                    .map(|r| {
                        let from = at;
                        at = at.saturating_add(r.len() as u64);
                        (from, r.clone())
                    })
                    .collect()
            }
        }
    }

    /// Where in the drive the file `number` lies: its bytes, and what says where they are.
    pub(super) fn extents(&self, number: u32) -> Vec<Range<usize>> {
        match self {
            Drive::Log(d) => d.extents(number),
            Drive::Fat(d) => {
                let entry = |f: &File| f.at..f.at.saturating_add(DIRECTORY_ENTRY);
                let file = d.files.get(&number);
                merged(file.map_or_else(Vec::new, |f| [&[entry(f)][..], &f.runs].concat()))
            }
        }
    }

    /// The bytes its files take, and those there are for them.
    pub(super) fn space(&self) -> (u64, u64) {
        match self {
            Drive::Log(d) => d.space(),
            Drive::Fat(d) => d.volume.space(),
        }
    }

    /// Whether a write was under way when the image was taken.
    pub(super) fn unfinished(&self) -> bool {
        match self {
            Drive::Log(d) => d.unfinished(),
            Drive::Fat(d) => !d.volume.tables_agree(),
        }
    }

    /// Whether the phone lost something of it that no file here needs.
    pub(super) fn damaged(&self) -> bool {
        match self {
            Drive::Log(d) => d.damaged(),
            Drive::Fat(_) => false,
        }
    }

    /// The bytes of the image it takes.
    pub(super) fn len(&self) -> usize {
        match self {
            Drive::Log(d) => d.blocks().saturating_mul(log::BLOCK),
            Drive::Fat(d) => d.bytes.len(),
        }
    }
}

impl Fat<'_> {
    fn file(&self, number: u32) -> Option<&File> {
        self.files.get(&number).filter(|f| !f.is_folder())
    }
}
