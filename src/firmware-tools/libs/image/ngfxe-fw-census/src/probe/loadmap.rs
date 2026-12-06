// SPDX-License-Identifier: MPL-2.0

//! A loader's memory layout table: which named areas a boot loader places where.
//!
//! The application engine's first loaders of a BB5 phone are small plain ARM programs, and some carry the table they
//! load by: rows of a twelve-byte name (the partition or area: `SOS+CORE`, `SOS+LOADER`, `HEAP_START`), a little-endian
//! address and one more word \[C:fw\]. The addresses are the processor's own memory map (where its RAM starts, how far
//! its heap reaches), stated by the software that brings the board up.
//!
//! The rule: a row is twenty bytes at a word boundary: a name that starts with a letter, runs over letters, digits and
//! `+ * _ - &`, is two characters or more, and is padded with NULs to twelve bytes; then two words. A table is
//! [`MIN_ROWS`] rows or more, one after the other; the longest run a loader holds is its table. Shorter runs are names
//! in the loader's code, not a table. A layout's addresses are aligned: half of the rows or more carry an address whose
//! low byte is zero (a table of the same shape whose words are pointers into the program's own data, a name list with
//! its string addresses, is not a layout).
//!
//! A security partition's row (keys, certificates) is kept by its name alone: where such a partition is loaded
//! is not an inventory's to record ([`crate::record::bb5_security_partition`]).

use ngfxe_bytes::endian::le_u32;

use crate::record::{LoadRow, bb5_security_partition};

/// A row's length.
pub const ROW: usize = 20;
/// The name field's length.
pub const NAME: usize = 12;
/// The fewest rows that make a table.
pub const MIN_ROWS: usize = 4;

fn name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'+' | b'*' | b'_' | b'-' | b'&')
}

/// The row at `at` of `b`: its name, address and word.
fn row(b: &[u8], at: usize) -> Option<(String, u32, u32)> {
    let r = b.get(at..at.checked_add(ROW)?)?;
    let name = r.get(..NAME)?;
    let len = name.iter().position(|c| *c == 0).unwrap_or(NAME);
    let text = name.get(..len)?;
    let pad = name.get(len..)?;
    if len < 2
        || len == NAME
        || !text.first()?.is_ascii_alphabetic()
        || !text.iter().all(|c| name_char(*c))
        || pad.iter().any(|c| *c != 0)
    {
        return None;
    }
    Some((
        text.iter().map(|c| char::from(*c)).collect(),
        le_u32(r, NAME)?,
        le_u32(r, NAME + 4)?,
    ))
}

/// The memory layout table of the loader `b`: its longest run of rows, when that is [`MIN_ROWS`] or more.
#[must_use]
pub fn find(b: &[u8]) -> Vec<LoadRow> {
    let mut best: Vec<(String, u32, u32)> = Vec::new();
    let mut at = 0usize;
    while at.saturating_add(ROW) <= b.len() {
        let mut rows = Vec::new();
        let mut o = at;
        while let Some(r) = row(b, o) {
            rows.push(r);
            o = o.saturating_add(ROW);
        }
        if rows.len() > best.len() {
            best = rows;
            // the run's later rows start shorter runs of the same table
            at = o;
        } else {
            at = at.saturating_add(4);
        }
    }
    let aligned = best
        .iter()
        .filter(|(name, at, _)| !bb5_security_partition(name) && *at != 0 && at & 0xFF == 0)
        .count();
    let open = best.iter().filter(|(name, _, _)| !bb5_security_partition(name)).count();
    if best.len() < MIN_ROWS || aligned.saturating_mul(2) < open {
        return Vec::new();
    }
    best.into_iter()
        .map(|(name, at, word)| {
            if bb5_security_partition(&name) {
                LoadRow {
                    name,
                    at: None,
                    word: None,
                }
            } else {
                LoadRow {
                    name,
                    at: Some(at),
                    word: Some(word),
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::find;

    fn row(name: &str, at: u32, word: u32) -> Vec<u8> {
        let mut r = name.as_bytes().to_vec();
        r.resize(12, 0);
        r.extend_from_slice(&at.to_le_bytes());
        r.extend_from_slice(&word.to_le_bytes());
        r
    }

    #[test]
    fn a_table_is_read_and_a_security_row_keeps_its_name_alone() {
        let mut b = vec![0xE1u8; 0x104];
        for r in [
            row("ABC+LOADER", 0x1000_5000, 0x1A),
            row("KEYS", 0x1234_0000, 0x82),
            row("ABC*CORE", 0x100F_FC00, 0x809B),
            row("HEAP_START", 0x11F0_0000, 0),
            row("HEAP_END", 0x11FF_FFFF, 0),
        ] {
            b.extend(r);
        }
        b.extend([0xE1u8; 64]);
        let t = find(&b);
        assert_eq!(t.len(), 5);
        assert_eq!(
            (t[0].name.as_str(), t[0].at, t[0].word),
            ("ABC+LOADER", Some(0x1000_5000), Some(0x1A))
        );
        assert_eq!((t[1].name.as_str(), t[1].at, t[1].word), ("KEYS", None, None));
        assert_eq!((t[4].name.as_str(), t[4].at), ("HEAP_END", Some(0x11FF_FFFF)));
    }

    #[test]
    fn names_in_code_are_not_a_table() {
        // three rows only; names without their padding; a name that fills the field
        let mut b = vec![0u8; 0x40];
        for r in [row("ABC+ONE", 1, 2), row("ABC+TWO", 3, 4), row("ABC+THREE", 5, 6)] {
            b.extend(r);
        }
        assert!(find(&b).is_empty());
        let mut packed = vec![0u8; 0x40];
        for n in [
            "ABC+LOADER\0",
            "ABC+XZIP\0\0\0\0",
            "ABC*UPDAPP\0\0",
            "ABC+UZIP\0\0\0\0",
            "ABC+CORE\0\0\0\0",
        ] {
            packed.extend_from_slice(n.as_bytes());
        }
        assert!(find(&packed).is_empty(), "names back to back carry no addresses");
        // a name list with pointers into the program's data: the shape, not a layout
        let mut pointers = vec![0u8; 0x40];
        for (i, n) in ["ABC-INFO", "ABC*CORE", "ABC+XZIP", "ABC-USER", "ABC+MORE"]
            .iter()
            .enumerate()
        {
            pointers.extend(row(n, 0x1012_0738 + 8 * i as u32, 0x1012_0774));
        }
        assert!(
            find(&pointers).is_empty(),
            "unaligned addresses are pointers, not areas"
        );
        assert!(find(&[]).is_empty());
    }
}
