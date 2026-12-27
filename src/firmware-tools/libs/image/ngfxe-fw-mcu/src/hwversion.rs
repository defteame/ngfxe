// SPDX-License-Identifier: MPL-2.0

//! Whether a phone has its hardware version, read from the permanent memory on its flash.
//!
//! The version is record 4/9: four characters and a zero \[C:run: the dies of the 6220, the 6610i, the 7250i and the
//! 6230; a 5140, a 3220 and a 6020 a computer gave one\]. The factory line writes it, so a die laid from a package that
//! has no product file may be without. Nothing of the record but its first character is read, and it isn't handed on.
//!
//! The store is found by its pages alone, in a DCT-4 flash or a TIKU one: a page starts at a multiple of 8 KiB with
//! `F0F0 0002 FFFF <status> <generation>`, twelve octets, and holds records of `<status> id sub fraglink FF len total`,
//! sixteen octets, and the payload, up to the first erased status. The words are in the MCU's byte order, which the
//! page's second word tells.

/// The version's record: its id and its sub-index.
const RECORD: (u16, u16) = (4, 9);
/// Pages start at multiples of this.
const GRANULE: usize = 0x2000;
/// The flash's last 16 KiB: no part of the store, and not read.
const NOT_READ: usize = 0x4000;
/// A page's header.
const PAGE_HEADER: usize = 0x0C;
/// A record's header.
const RECORD_HEADER: usize = 0x10;
/// The largest page there is: no record is longer.
const PAGE_MAX: u32 = 0x1_0000;
/// The eight status fields, highest first.
const FIELDS: [u16; 8] = [0xC000, 0x3000, 0x0C00, 0x0300, 0x00C0, 0x0030, 0x000C, 0x0003];

/// A flash from the start of one of the store's pages on, in the store's byte order.
struct Page<'a> {
    bytes: &'a [u8],
    little: bool,
}

impl Page<'_> {
    /// The page `bytes` start with, where they do.
    fn at(bytes: &[u8]) -> Option<Page<'_>> {
        let little = match bytes.get(..4)? {
            [0xF0, 0xF0, 0, 2] => false,
            [0xF0, 0xF0, 2, 0] => true,
            _ => return None,
        };
        Some(Page { bytes, little })
    }

    fn half(&self, at: usize) -> Option<u16> {
        let b = *self.bytes.get(at..)?.first_chunk()?;
        Some(if self.little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }

    fn word(&self, at: usize) -> Option<u32> {
        let b = *self.bytes.get(at..)?.first_chunk()?;
        Some(if self.little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }

    /// Whether a live copy of the version is among its records.
    fn has_version(&self) -> Option<bool> {
        let mut at = PAGE_HEADER;
        loop {
            let status = self.half(at)?;
            // the page's free end, or the next page behind a full one
            if matches!(status, 0xFFFF | 0xF0F0) {
                return None;
            }
            let id = (self.half(at.checked_add(2)?)?, self.half(at.checked_add(4)?)?);
            let len = self.word(at.checked_add(8)?)?;
            let total = self.word(at.checked_add(12)?)?;
            // cut off in the middle: what follows is no record
            if total > PAGE_MAX || total % 2 != 0 || total < len.checked_add(RECORD_HEADER as u32)? {
                return None;
            }
            if id == RECORD && live(status) {
                let text = self.bytes.get(at.checked_add(RECORD_HEADER)?);
                return Some(len > 0 && text.is_some_and(u8::is_ascii_graphic));
            }
            at = at.checked_add(usize::try_from(total).ok()?)?;
        }
    }
}

/// Whether a record of this status is in use: not half written, not retired. The state is the highest field that reads
/// 00.
fn live(status: u16) -> bool {
    let state = FIELDS.into_iter().find(|f| status & f == 0);
    matches!(state, Some(0x00C0 | 0x0C00))
}

/// Whether the phone on `flash` (the whole flash its MCU starts from) has its hardware version.
#[must_use]
pub fn has_hardware_version(flash: &[u8]) -> bool {
    let store = flash.get(..flash.len().saturating_sub(NOT_READ)).unwrap_or_default();
    (0..store.len())
        .step_by(GRANULE)
        .filter_map(|at| Page::at(store.get(at..)?)?.has_version())
        .any(|has| has)
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// A flash of 64 KiB, erased, with `records` on a page at `at`: each one's status, id, sub-index and payload.
    fn flash(at: usize, little: bool, records: &[(u16, u16, u16, &[u8])]) -> Vec<u8> {
        let half = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let word = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut page = Vec::new();
        page.extend([0xF0F0, 0x0002, 0xFFFF, 0xFFCC, 0, 0].into_iter().flat_map(half));
        for (status, id, sub, payload) in records {
            page.extend([*status, *id, *sub, 0xFFFF].into_iter().flat_map(half));
            let len = payload.len() as u32;
            page.extend([len, 16 + len + (len & 1)].into_iter().flat_map(word));
            page.extend(*payload);
            page.resize(page.len().next_multiple_of(2), 0xFF);
        }
        let mut b = alloc::vec![0xFF; 0x1_0000];
        b[at..at + page.len()].copy_from_slice(&page);
        b
    }

    const OTHER: (u16, u16, u16, &[u8]) = (0xFF30, 4, 4, b"0000000\0");

    /// The record is found behind others, in either byte order; a retired copy, one half written, another record and an
    /// empty text are no version.
    #[test]
    fn a_version_is_a_live_record_with_a_text() {
        let says = |r: (u16, u16, u16, &[u8])| {
            let both = [false, true].map(|little| has_hardware_version(&flash(0x8000, little, &[OTHER, r, OTHER])));
            assert_eq!(both[0], both[1], "in either byte order");
            both[0]
        };
        assert!(says((0xFF30, 4, 9, b"0660\0")));
        for (r, why) in [
            ((0xCC30, 4, 9, &b"0660\0"[..]), "written again elsewhere"),
            ((0xFF3C, 4, 9, b"0660\0"), "in use"),
            ((0xFFFC, 4, 9, b"0660\0"), "half written"),
            ((0xFF30, 4, 8, b"0660\0"), "another sub-index"),
            ((0xFF30, 5, 9, b"0660\0"), "another id"),
            ((0xFF30, 4, 9, b"\0\0\0\0\0"), "no text"),
            ((0xFF30, 4, 9, b""), "nothing in it"),
        ] {
            assert_eq!(says(r), why == "in use", "{why}");
        }
    }

    /// A retired copy on one page and the live one on another: it has one.
    #[test]
    fn the_copy_in_use_counts() {
        let mut b = flash(0x2000, false, &[(0xCC30, 4, 9, b"0660\0")]);
        assert!(!has_hardware_version(&b));
        let new = flash(0x4000, false, &[OTHER, (0xFF30, 4, 9, b"0670\0")]);
        b[0x4000..0x6000].copy_from_slice(&new[0x4000..0x6000]);
        assert!(has_hardware_version(&b));
    }

    /// Hostile and empty flashes have none, the flash's end isn't read, and no length leads out of it.
    #[test]
    fn what_is_no_store_has_none() {
        let version: (u16, u16, u16, &[u8]) = (0xFF30, 4, 9, b"0660\0");
        assert!(!has_hardware_version(&[]));
        assert!(!has_hardware_version(&alloc::vec![0xF0; 0x9000]));
        assert!(!has_hardware_version(&alloc::vec![0xFF; 0x1_0000]));
        assert!(has_hardware_version(&flash(0xA000, false, &[version])));
        assert!(
            !has_hardware_version(&flash(0xC000, false, &[version])),
            "its last 16 KiB"
        );
        assert!(
            !has_hardware_version(&flash(0x8800, false, &[version])),
            "no page starts there"
        );
        // a record before it whose total is too long, odd, or shorter than itself
        for total in [u32::MAX, 0x1_0002, 25, 16, 0] {
            let mut b = flash(0x8000, false, &[OTHER, version]);
            b[0x8018..0x801C].copy_from_slice(&total.to_be_bytes());
            assert!(!has_hardware_version(&b), "{total}");
        }
        // a flash that ends in the middle of the record
        let b = flash(0x8000, false, &[OTHER, version]);
        for end in 0x8000..0x8036 {
            let mut cut = b[..end].to_vec();
            cut.resize(end + NOT_READ, 0xFF);
            let _ = has_hardware_version(&cut);
        }
    }
}
