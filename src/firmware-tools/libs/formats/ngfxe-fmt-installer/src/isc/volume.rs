// SPDX-License-Identifier: MPL-2.0

//! Data volumes (`dataN.cab`) and where a file's stored bytes lie across them.
//!
//! A split file (flag `0x0001`, 1,096 archive files) straddles volumes, and the volumes' index ranges overlap by
//! one at every split; volumes may hold only a middle slice of one file (the 20-volume 7210 NHL-4 set: volumes 7–9,
//! `first_file_offset = 0`, `last_file_offset = 512`). The rule (unshield's, the reference tools' extractor's and
//! the census walker's, validated on 405,862 files): in each volume, a split file whose index is the volume's last
//! file (and `last_file_offset` is not the "none" sentinel) takes the last-file fields, else, as the volume's first
//! file, the first-file fields; an unsplit file takes its own descriptor fields. Below major 6 the volume comes from
//! the index ranges, and a split is inferred where the edge sizes disagree with the descriptor.

use alloc::vec::Vec;

use super::header::{COMMON_HEADER_LEN, FILE_COMPRESSED, FILE_SPLIT, FileDescriptor};
use ngfxe_bytes::endian::le_u32;

/// The "no last file" sentinel of the major ≤ 5 layout (a stored 0 reads as this).
pub const NO_LAST_FILE: u64 = 0x7FFF_FFFF;

/// The volume header's fields (the major ≥ 6 high words combined).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VolumeHeader {
    /// `data_offset`.
    pub data_offset: u64,
    /// `first_file_index`.
    pub first_file_index: u32,
    /// `last_file_index`.
    pub last_file_index: u32,
    /// `first_file_offset`.
    pub first_file_offset: u64,
    /// `first_file_size_expanded`.
    pub first_file_expanded: u64,
    /// `first_file_size_compressed`.
    pub first_file_compressed: u64,
    /// `last_file_offset` ([`NO_LAST_FILE`] for a stored 0 below major 6).
    pub last_file_offset: u64,
    /// `last_file_size_expanded`.
    pub last_file_expanded: u64,
    /// `last_file_size_compressed`.
    pub last_file_compressed: u64,
}

/// The length of a volume's headers for `major`.
#[must_use]
pub(crate) fn header_len(major: u32) -> usize {
    if major <= 5 {
        COMMON_HEADER_LEN + 40
    } else {
        COMMON_HEADER_LEN + 64
    }
}

/// Parses the volume header after the common header (`b` holds at least [`header_len`] bytes).
#[must_use]
pub(crate) fn parse(b: &[u8], major: u32) -> Option<VolumeHeader> {
    let w = |i: usize| le_u32(b, COMMON_HEADER_LEN.saturating_add(i.saturating_mul(4))).map(u64::from);
    if major <= 5 {
        let last_file_offset = w(7)?;
        Some(VolumeHeader {
            data_offset: w(0)?,
            first_file_index: u32::try_from(w(2)?).ok()?,
            last_file_index: u32::try_from(w(3)?).ok()?,
            first_file_offset: w(4)?,
            first_file_expanded: w(5)?,
            first_file_compressed: w(6)?,
            last_file_offset: if last_file_offset == 0 {
                NO_LAST_FILE
            } else {
                last_file_offset
            },
            last_file_expanded: w(8)?,
            last_file_compressed: w(9)?,
        })
    } else {
        let wide = |lo: usize| -> Option<u64> { Some(w(lo)? | (w(lo.saturating_add(1))? << 32)) };
        Some(VolumeHeader {
            data_offset: wide(0)?,
            first_file_index: u32::try_from(w(2)?).ok()?,
            last_file_index: u32::try_from(w(3)?).ok()?,
            first_file_offset: wide(4)?,
            first_file_expanded: wide(6)?,
            first_file_compressed: wide(8)?,
            last_file_offset: wide(10)?,
            last_file_expanded: wide(12)?,
            last_file_compressed: wide(14)?,
        })
    }
}

/// One stored slice of a file: `len` bytes at `offset` of volume `volume`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// The 1-based volume.
    pub volume: u32,
    /// The offset in that volume.
    pub offset: u64,
    /// The bytes it contributes.
    pub len: u64,
}

/// Why a file's parts cannot be laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartError {
    /// Volume `n` is needed and absent.
    MissingVolume(u32),
    /// The volumes' headers account for fewer bytes than the file stores.
    Exhausted {
        /// The volume that ran dry.
        volume: u32,
    },
}

/// The stored bytes of `fd` (compressed size for compressed files, expanded otherwise), as parts across volumes.
/// `vh(n)` answers volume `n`'s header, or `None` when the volume is absent. `start` is the first volume (the
/// descriptor's below major 6 cannot say, so the caller finds it by index range).
///
/// # Errors
/// [`PartError`] when a volume is missing or the headers do not account for the file's size.
pub(crate) fn parts(
    fd: &FileDescriptor,
    major: u32,
    start: u32,
    file_count: u32,
    vh: &dyn Fn(u32) -> Option<VolumeHeader>,
) -> Result<Vec<Part>, PartError> {
    let compressed = fd.flags & FILE_COMPRESSED != 0;
    let total = if compressed { fd.compressed } else { fd.expanded };
    let mut out = Vec::new();
    let mut have = 0u64;
    let mut volume = start;
    loop {
        let h = vh(volume).ok_or(PartError::MissingVolume(volume))?;
        let mut split = fd.flags & FILE_SPLIT != 0;
        if major <= 5 {
            // below major 6 a split is inferred at a volume's edges (unshield, the reference tools' extractor)
            let i = fd.index;
            if (i.saturating_add(1) < file_count && i == h.last_file_index && h.last_file_compressed != fd.compressed)
                || (i > 0 && i == h.first_file_index && h.first_file_compressed != fd.compressed)
            {
                split = true;
            }
        }
        let (off, expanded, compressed_len) = if split {
            if fd.index == h.last_file_index && h.last_file_offset != NO_LAST_FILE {
                (h.last_file_offset, h.last_file_expanded, h.last_file_compressed)
            } else if fd.index == h.first_file_index {
                (h.first_file_offset, h.first_file_expanded, h.first_file_compressed)
            } else {
                (fd.data_offset, fd.expanded, fd.compressed)
            }
        } else {
            (fd.data_offset, fd.expanded, fd.compressed)
        };
        let here = if compressed { compressed_len } else { expanded };
        let take = here.min(total.saturating_sub(have));
        if take == 0 && have < total {
            return Err(PartError::Exhausted { volume });
        }
        if take > 0 {
            out.push(Part {
                volume,
                offset: off,
                len: take,
            });
        }
        have = have.saturating_add(take);
        if have >= total || !split {
            break;
        }
        volume = volume.checked_add(1).ok_or(PartError::Exhausted { volume })?;
    }
    if have < total {
        return Err(PartError::Exhausted { volume });
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::{PartError, VolumeHeader, parts};
    use crate::isc::header::{FILE_COMPRESSED, FILE_SPLIT, FileDescriptor};

    fn fd(index: u32, flags: u16, compressed: u64, off: u64, volume: u16) -> FileDescriptor {
        FileDescriptor {
            index,
            flags,
            expanded: compressed * 2,
            compressed,
            data_offset: off,
            md5: None,
            name_offset: 1,
            name: None,
            dir: 0,
            link_prev: 0,
            link_next: 0,
            link_flags: 0,
            volume,
            file_version: None,
            attributes: None,
            dos_date_time: None,
        }
    }

    #[test]
    fn a_split_file_spans_three_volumes_with_a_middle_slice() {
        let vh = |n: u32| -> Option<VolumeHeader> {
            match n {
                1 => Some(VolumeHeader {
                    first_file_index: 0,
                    last_file_index: 5,
                    last_file_offset: 900,
                    last_file_compressed: 100,
                    ..VolumeHeader::default()
                }),
                2 => Some(VolumeHeader {
                    first_file_index: 5,
                    last_file_index: 5,
                    first_file_offset: 0,
                    last_file_offset: 512,
                    last_file_compressed: 1000,
                    ..VolumeHeader::default()
                }),
                3 => Some(VolumeHeader {
                    first_file_index: 5,
                    last_file_index: 9,
                    first_file_offset: 512,
                    first_file_compressed: 50,
                    ..VolumeHeader::default()
                }),
                _ => None,
            }
        };
        let f = fd(5, FILE_SPLIT | FILE_COMPRESSED, 1150, 900, 1);
        let p = parts(&f, 7, 1, 10, &vh).unwrap();
        let got: alloc::vec::Vec<_> = p.iter().map(|p| (p.volume, p.offset, p.len)).collect();
        assert_eq!(got, [(1, 900, 100), (2, 512, 1000), (3, 512, 50)]);
        let f = fd(5, FILE_SPLIT | FILE_COMPRESSED, 1200, 900, 1);
        assert_eq!(parts(&f, 7, 1, 10, &vh), Err(PartError::MissingVolume(4)));
        let unsplit = fd(2, FILE_COMPRESSED, 10, 600, 1);
        assert_eq!(parts(&unsplit, 7, 1, 10, &vh).unwrap().len(), 1);
        assert_eq!(parts(&unsplit, 7, 9, 10, &vh), Err(PartError::MissingVolume(9)));
    }
}
