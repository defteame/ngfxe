// SPDX-License-Identifier: MPL-2.0

//! The MMU section table in a decrypted TIKU image: the megabytes the image maps one to one, and how.
//!
//! A TIKU image builds its first-level page table from a flat table of rows of three little-endian halfwords, `(first
//! megabyte, one past the last megabyte, section descriptor)`, ended by a zero descriptor \[C:fw: read on the 6230's
//! and 6230i's images, with the code that walks it\]. The rows say where flash, the second chip select, the memory
//! controller, SDRAM (and so its size), the on-chip RAM and the register blocks lie, and which are cached.
//!
//! The rule: at every even offset, a first row starting at megabyte 0, each row a section descriptor (low two
//! bits `10`), each range non-empty, ascending and within 4 GiB; at least five rows and at most 32 (`MIN_ROWS`,
//! `MAX_ROWS`) before the zero descriptor. The first table found with the most rows is returned.

use alloc::vec::Vec;

use super::Le;

/// The rows a table needs.
const MIN_ROWS: usize = 5;
/// The most rows a table has.
const MAX_ROWS: usize = 32;

/// One row of the table: megabytes mapped one to one with a section descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Section {
    /// The first megabyte.
    pub start_mb: u16,
    /// One past the last megabyte.
    pub end_mb: u16,
    /// The section descriptor's low 16 bits (type, B, C, domain, AP).
    pub desc: u16,
}

fn table_at(w: Le<'_>, at: usize) -> Option<Vec<Section>> {
    let mut rows = Vec::new();
    let mut prev_end = 0u16;
    for i in 0..=MAX_ROWS {
        let o = at.checked_add(i.checked_mul(6)?)?;
        let (s, e, d) = (w.u16(o)?, w.u16(o.checked_add(2)?)?, w.u16(o.checked_add(4)?)?);
        if d == 0 {
            return (rows.len() >= MIN_ROWS).then_some(rows);
        }
        if d & 3 != 2 || s >= e || s < prev_end || e > 0x1000 || (i == 0 && s != 0) {
            return None;
        }
        prev_end = e;
        rows.push(Section {
            start_mb: s,
            end_mb: e,
            desc: d,
        });
    }
    None
}

/// The MMU section table of the image `img`; empty when it carries none.
#[must_use]
pub fn find(img: &[u8]) -> Vec<Section> {
    let w = Le(img);
    let mut best: Vec<Section> = Vec::new();
    let mut at = 0usize;
    while at.saturating_add(6) <= w.len() {
        // the cheap rejection first: a first row is (0, end, a section descriptor)
        if img.get(at..at.saturating_add(2)) == Some(&[0, 0][..])
            && let Some(rows) = table_at(w, at)
            && rows.len() > best.len()
        {
            best = rows;
        }
        at = at.saturating_add(2);
    }
    best
}
