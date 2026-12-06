// SPDX-License-Identifier: MPL-2.0

//! A UCP's content list: the `FMAN` chunk (id `00.01.00`), one sub-entry per file or folder, in the window's byte order
//! (big-endian on RH-20 and RM-37, little-endian on RH-12).
//!
//! ```text
//! +0x00 u32 id (1)   +0x04 u32 len (the whole entry; next at align4)   +0x08 u32 0   +0x0C u32 0
//! +0x10 u32 name_off   +0x14 u32 name_units    offsets relative to entry + 0x10; units are UTF-16 code units,
//! +0x18 u32 data_off   +0x1C u32 data_len      the NUL (and a second one to an even count) included
//! +0x20 u32 path_off   +0x24 u32 path_units
//! +0x28 u32 crc (low 16 bits; 0x0000FFFF for folders)   +0x2C u32 0
//! +0x30 u16 year, u8 month, day, hour, minute, second, 0
//! +0x38 u32 type (2 folder, 0x10001 info, 0x10005 JAD, 0x20001 JPEG, 0x40002 MIDI, 0x100001 JAR …)
//! +0x3C u8 attrs[4]   +0x40 path, name, data
//! terminator {id 0, len 0x10}
//! ```
//!
//! The per-file CRC is the CCITT table (poly `0x1021`, MSB first) run over a 32-bit accumulator seeded `0xFFFF` and
//! indexed by its top byte, the result its low 16 bits ("not textbook"), measured on 1,698/1,698 RH-20 files, 63/63
//! RM-37 and 97/97 RH-12 \[C\]; operator-tool UCPs store a folder CRC of 0.
//!
//! The names and paths are read as the reference FileManager reader reads them (decoded with lone surrogates replaced,
//! cut at the first NUL, a path's trailing `/` dropped), so a content list can be held against the phone's FileManager
//! file by file (`ngfxe-fmt-pm`'s `compare`).

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_fw_core::Endian;
use ngfxe_fw_core::entry::{OddByte, until_nul, utf16_lossy};

use crate::model::{Chunk, Ppm};

/// The content list's chunk id.
pub const FMAN_ID: &[u8; 8] = b"00.01.00";
/// The folder type.
pub const FOLDER: u32 = 2;

/// The FileManager CRC of `data` (`ngfxe_digest::crc::fman16`): a 32-bit accumulator seeded `0xFFFF`, the CCITT table
/// indexed by `((acc >> 24) ^ byte) & 0xFF`, the low 16 bits; the file CRC the phone's Phonet file system answers.
#[must_use]
pub fn fman_crc(data: &[u8]) -> u16 {
    ngfxe_digest::crc::fman16(data)
}

/// One content-list entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    /// Its offset in the window.
    pub at: usize,
    /// Its length field.
    pub len: u32,
    /// The folder path (`/Gallery/Tones`; empty for the root), its trailing `/` dropped.
    pub path: String,
    /// The name.
    pub name: String,
    /// The path's UTF-16 units, as stored.
    pub path_units: u32,
    /// The name's UTF-16 units, as stored.
    pub name_units: u32,
    /// The data's range in the window (clipped to it).
    pub data: Range<usize>,
    /// The stored data length.
    pub data_len: u32,
    /// The stored CRC field.
    pub crc_field: u32,
    /// The timestamp's eight bytes (`u16 year` in the window's order, then month, day, hour, minute, second, 0).
    pub timestamp: [u8; 8],
    /// The type.
    pub typ: u32,
    /// The attributes.
    pub attrs: [u8; 4],
}

impl Entry {
    /// Whether it is a folder.
    #[must_use]
    pub fn is_folder(&self) -> bool {
        self.typ == FOLDER
    }

    /// The full path: `path/name`, or `/name` at the root.
    #[must_use]
    pub fn full_path(&self) -> String {
        let mut s = if self.path.is_empty() {
            String::from("/")
        } else {
            let mut p = self.path.clone();
            p.push('/');
            p
        };
        s.push_str(&self.name);
        s
    }

    /// The CRC check (`FmanCrc`): `Some(true)` when the stored low 16 bits are the data's CRC, `Some(false)` when
    /// not, `None` for a folder (its field is `0x0000FFFF`, or 0 from operator tools).
    #[must_use]
    pub fn crc_ok(&self, window: &[u8]) -> Option<bool> {
        if self.is_folder() {
            return None;
        }
        let data = window.get(self.data.clone()).unwrap_or_default();
        Some((self.crc_field & 0xFFFF) as u16 == fman_crc(data))
    }
}

/// The window's `FMAN` chunk (tag `FMAN`, id `00.01.00`).
#[must_use]
pub fn fman_chunk(ppm: &Ppm) -> Option<&Chunk> {
    ppm.chunks.iter().find(|c| &c.tag == b"FMAN" && &c.id == FMAN_ID)
}

fn field(order: Endian, w: &[u8], at: usize, k: usize) -> Option<u32> {
    order.u32(w, at.checked_add(k)?)
}

/// The content list of `window` (the bytes `ppm` was parsed from), entry by entry until the terminator or the
/// chunk's end.
#[must_use]
pub fn entries(ppm: &Ppm, window: &[u8]) -> Vec<Entry> {
    let Some(c) = fman_chunk(ppm) else {
        return Vec::new();
    };
    let order = ppm.header.order;
    let end = c.at.saturating_add(c.len as usize).min(window.len());
    let mut out = Vec::new();
    let mut e = c.at.saturating_add(crate::model::CHUNK_HDR);
    while e.checked_add(0x40).is_some_and(|x| x <= end) {
        let (Some(id), Some(len)) = (field(order, window, e, 0), field(order, window, e, 4)) else {
            break;
        };
        if id == 0 && len == 0x10 {
            break;
        }
        let b = e.saturating_add(0x10);
        let get = |k| field(order, window, e, k).unwrap_or(0);
        let (name_off, name_units, data_off, data_len, path_off, path_units) =
            (get(0x10), get(0x14), get(0x18), get(0x1C), get(0x20), get(0x24));
        let span = |off: u32, bytes: u64| -> Range<usize> {
            let s = b.saturating_add(off as usize).min(window.len());
            let t = u64::try_from(s).unwrap_or(u64::MAX).saturating_add(bytes);
            s..usize::try_from(t).unwrap_or(usize::MAX).min(window.len())
        };
        let name_r = span(name_off, u64::from(name_units).saturating_mul(2));
        let path_r = span(path_off, u64::from(path_units).saturating_mul(2));
        let data = span(data_off, u64::from(data_len));
        // UTF-16 in the window's order, each cut at its first NUL
        let text = |r: Range<usize>| until_nul(utf16_lossy(window.get(r).unwrap_or_default(), order, OddByte::Replace));
        let name = text(name_r);
        let path = text(path_r);
        let path = String::from(path.trim_end_matches('/'));
        let timestamp: [u8; 8] = window
            .get(e.saturating_add(0x30)..e.saturating_add(0x38))
            .and_then(|t| t.try_into().ok())
            .unwrap_or([0; 8]);
        let attrs: [u8; 4] = window
            .get(e.saturating_add(0x3C)..e.saturating_add(0x40))
            .and_then(|t| t.try_into().ok())
            .unwrap_or([0; 4]);
        out.push(Entry {
            at: e,
            len,
            path,
            name,
            path_units,
            name_units,
            data,
            data_len,
            crc_field: get(0x28),
            timestamp,
            typ: get(0x38),
            attrs,
        });
        let step = (len as usize).saturating_add(3) & !3;
        if step == 0 {
            break;
        }
        e = e.saturating_add(step);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::fman_crc;

    #[test]
    fn the_crc_is_the_shifted_accumulator() {
        // an empty file keeps the seed's low half
        assert_eq!(fman_crc(b""), 0xFFFF);
        // the first byte flows through the low half first: after one byte the index is 0 ^ b
        let one = fman_crc(&[0x00]);
        assert_eq!(one, 0xFF00, "(0xFFFF << 8) ^ T[0] keeps 0xFF00 in the low half");
        assert_ne!(fman_crc(b"123456789"), 0x29B1, "not CRC-16/CCITT-FALSE");
    }
}
