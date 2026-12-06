// SPDX-License-Identifier: MPL-2.0

//! WD2's boot memory map: the physical regions the plaintext boot code maps before it starts the kernel.
//!
//! A UPP_WD2 core's boot code carries tables of rows of four little-endian words, `(physical base, size, attributes,
//! 0)`, one row per region it maps: the NOR banks and their parts, the memory controller's page, SDRAM (the only RAM
//! row, and so the board's RAM size), the on-chip RAM, the register page, device windows, the user drive \[C:fw: read
//! on the 7610's, 3230's, 6600's and 3650's cores\]. An image for boards with two memory fittings carries a table for
//! each.
//!
//! The rule: in the boot code (below the cellular software's window), at every word offset, a row has a base and a
//! size that are whole 4 KiB pages, a size from one page to 256 MiB, attributes whose low byte is in `0x20..=0x4F`
//! and whose top byte is not zero, and a zero fourth word. A table is at least [`MIN_ROWS`] consecutive rows; tables
//! do not overlap; each is recorded with its offset.

use core::ops::Range;

use super::Words;
use crate::record::BootMap;

/// The rows a table needs.
pub const MIN_ROWS: usize = 8;
/// The most rows read of one table.
pub const MAX_ROWS: usize = 48;

fn row(w: &Words<'_>, at: usize) -> Option<[u32; 3]> {
    let (base, size, attr, zero) = (
        w.u32(at)?,
        w.u32(at.checked_add(4)?)?,
        w.u32(at.checked_add(8)?)?,
        w.u32(at.checked_add(12)?)?,
    );
    let ok = base & 0xFFF == 0
        && size & 0xFFF == 0
        && size != 0
        && size <= 0x1000_0000
        && (0x20..=0x4F).contains(&(attr & 0xFF))
        && attr >> 24 != 0
        && zero == 0;
    ok.then_some([base, size, attr])
}

/// The boot memory maps in `range` of the little-endian image `w`.
#[must_use]
pub fn find(w: &Words<'_>, range: Range<usize>) -> Vec<BootMap> {
    let mut out = Vec::new();
    let mut at = range.start & !3;
    while at.saturating_add(16) <= range.end.min(w.len()) {
        let mut rows = Vec::new();
        let mut o = at;
        while rows.len() < MAX_ROWS
            && let Some(r) = row(w, o)
        {
            rows.push(r);
            o = o.saturating_add(16);
        }
        if rows.len() >= MIN_ROWS {
            out.push(BootMap {
                at: u32::try_from(at).unwrap_or(u32::MAX),
                rows,
            });
            at = o;
        } else {
            at = at.saturating_add(4);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use ngfxe_bytes::endian::{Order, Words};

    use super::find;

    fn put(b: &mut [u8], at: usize, rows: &[[u32; 3]]) {
        let mut o = at;
        for r in rows {
            for v in [r[0], r[1], r[2], 0] {
                b[o..o + 4].copy_from_slice(&v.to_le_bytes());
                o += 4;
            }
        }
    }

    const ROWS: [[u32; 3]; 9] = [
        [0x0000_0000, 0x0000_A000, 0x3280_0021],
        [0x0000_A000, 0x000F_6000, 0x3280_0021],
        [0x0010_0000, 0x0020_0000, 0x3280_0021],
        [0x0200_0000, 0x0010_0000, 0x3280_0021],
        [0x0C00_0000, 0x0020_0000, 0xB100_0023],
        [0x0400_0000, 0x0080_0000, 0xB100_0023],
        [0x0800_0000, 0x0000_1000, 0xB000_0023],
        [0x0A00_0000, 0x0100_0000, 0x3200_0022],
        [0x0C12_0000, 0x0000_1000, 0xB020_0023],
    ];

    #[test]
    fn two_tables_are_found_with_their_rows() {
        let mut b = vec![0u8; 0x1000];
        // code-like words around the tables
        for o in (0..0x1000).step_by(4) {
            b[o..o + 4].copy_from_slice(&0xE1A0_0000u32.to_le_bytes());
        }
        put(&mut b, 0x644, &ROWS);
        put(&mut b, 0x800, &ROWS[..8]);
        let t = find(&Words::new(&b, Order::Little), 0x100..0x1000);
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].at, t[0].rows.len()), (0x644, 9));
        assert_eq!(t[0].rows[7], [0x0A00_0000, 0x0100_0000, 0x3200_0022]);
        assert_eq!((t[1].at, t[1].rows.len()), (0x800, 8));
    }

    #[test]
    fn seven_rows_or_rows_of_part_pages_are_no_table() {
        let mut b = vec![0u8; 0x1000];
        put(&mut b, 0x400, &ROWS[..7]);
        b[0x400 + 7 * 16..0x400 + 8 * 16].fill(0xFF);
        assert!(find(&Words::new(&b, Order::Little), 0x100..0x1000).is_empty());
        let mut rows = ROWS;
        rows[3][1] = 0x0010_0800;
        let mut b = vec![0xEEu8; 0x1000];
        put(&mut b, 0x400, &rows[..8]);
        assert!(find(&Words::new(&b, Order::Little), 0x100..0x1000).is_empty());
    }
}
