// SPDX-License-Identifier: MPL-2.0

//! The linker's region table: the execution regions an image was linked with, read here for every ARM family's images
//! (the DCT-4 line's big-endian ones, TIKU's and WD2's little-endian ones), for the library census and for TIKU's
//! chip-table draft alike.
//!
//! Nokia's ARM images carry, in their read-only data, one row of three words per execution region of the linker's
//! scatter description, `(load address, execution address, bytes to copy)`, which the start-up code walks to copy
//! initialised data into RAM \[C:fw: read on UPP2M, UPP8M and TIKU images\]. A region with nothing to copy still has
//! its row, and the scatter description declares every hardware block as an empty region at its bus address; so the
//! table's long run of zero-length rows lists the RAM areas the image zeroes, the flash windows it reserves and the
//! bases of the SoC's register blocks, in the description's order. That run is the image's own hardware block address
//! table. One row of the same table, the RW region's, is scanned for on its own by [`crate::scatter`].
//!
//! The rule: words are read at each of the three row phases. A run is the longest sequence of consecutive rows with one
//! load address, a non-zero execution address and a zero length; it is taken when it has at least [`MIN_RUN`] rows of
//! which at least [`MIN_HW`] are hardware-like (at or above `0x04000000`, a multiple of 32). The longest such run in
//! the image is the empty regions. The initialised regions are the rows immediately before it whose load address lies
//! inside the image, whose execution address is word-aligned and whose length is under 32 MiB (all-zero rows between
//! them are skipped), read backwards until a row that is none of these.
//!
//! WD2's cellular software is linked for the Symbian kernel's virtual addresses and carries no such run (its map is the
//! boot code's); the census reads a core's MCU software part only.
//!
//! What of the run is hardware: the run's first rows are the image's own (where its data ends, where its flash areas
//! end) and move from build to build; the rows in the device space do not. [`device_rows`] is those: the hardware block
//! address table proper, the same for every build made for one arrangement of blocks. [`ram_marks`] is the page-aligned
//! rows of a DCT-4 run outside the flash and the device space: the ends of RAM areas \[C:fw\]. A late build's run may
//! be nothing but unused regions parked at one flash address (the Series 40 builds of 2006 and later): a table, but not
//! of hardware blocks, and [`device_rows`] gives nothing for it.

use alloc::vec::Vec;

use ngfxe_bytes::endian::Words;

/// The rows a run needs.
pub const MIN_RUN: usize = 12;
/// The hardware-like rows a run needs.
pub const MIN_HW: usize = 8;
/// The most rows read before the run.
const MAX_INIT: usize = 24;

/// An image's region table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionTable {
    /// The image offset of the run of empty regions.
    pub at: u32,
    /// The initialised regions before the run: `[execution address, bytes copied]`.
    pub init: Vec<[u32; 2]>,
    /// The empty regions' execution addresses, in table order.
    pub empty: Vec<u32>,
}

fn hw_like(exec: u32) -> bool {
    exec >= 0x0400_0000 && exec & 0x1F == 0
}

/// The hardware rows of a run of empty regions: those at or above `floor`, the start of the
/// platform's device space, in the table's order. Nothing when fewer than [`MIN_RUN`] remain or an address repeats
/// among them.
#[must_use]
pub fn device_rows(empty: &[u32], floor: u32) -> Vec<u32> {
    let rows: Vec<u32> = empty.iter().copied().filter(|a| *a >= floor).collect();
    let mut sorted = rows.clone();
    sorted.sort_unstable();
    sorted.dedup();
    if rows.len() < MIN_RUN || sorted.len() != rows.len() {
        return Vec::new();
    }
    rows
}

/// The RAM marks of a DCT-4 run of empty regions: the rows below the flash (`0x01000000`) or in
/// the window at `0x03000000`, when they lie on a 4 KiB boundary or four bytes under one (a stack's top word, taken as
/// the boundary); sorted, each once. A row elsewhere in those windows is where a build's data ends, not a mark.
#[must_use]
pub fn ram_marks(empty: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = empty
        .iter()
        .copied()
        .filter(|a| *a < 0x0100_0000 || (0x0300_0000..0x0400_0000).contains(a))
        .filter_map(|a| match a & 0xFFF {
            0 => Some(a),
            0xFFC => a.checked_add(4),
            _ => None,
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The region table of the image `w` (its words in its byte order) linked at `base`, when it carries one.
#[must_use]
pub fn find(w: &Words<'_>, base: u32) -> Option<RegionTable> {
    let n = w.len() / 4;
    let word = |i: usize| w.u32(i.saturating_mul(4));
    // (rows, first word index)
    let mut best: Option<(usize, usize)> = None;
    for phase in 0..3usize {
        let mut i = phase;
        while i.saturating_add(2) < n {
            let (Some(load), Some(exec), Some(len)) = (word(i), word(i.saturating_add(1)), word(i.saturating_add(2)))
            else {
                break;
            };
            if len != 0 || exec == 0 {
                i = i.saturating_add(3);
                continue;
            }
            let mut rows = 0usize;
            let mut hw = 0usize;
            let mut j = i;
            while let (Some(l), Some(x), Some(z)) = (word(j), word(j.saturating_add(1)), word(j.saturating_add(2))) {
                if l != load || z != 0 || x == 0 {
                    break;
                }
                rows = rows.saturating_add(1);
                hw = hw.saturating_add(usize::from(hw_like(x)));
                j = j.saturating_add(3);
            }
            if rows >= MIN_RUN && hw >= MIN_HW && best.is_none_or(|(r, _)| rows > r) {
                best = Some((rows, i));
            }
            i = j.max(i.saturating_add(3));
        }
    }
    let (rows, first) = best?;
    let empty: Vec<u32> = (0..rows)
        .filter_map(|k| word(first.saturating_add(k.saturating_mul(3)).saturating_add(1)))
        .collect();
    let end = base.saturating_add(u32::try_from(w.len()).unwrap_or(u32::MAX));
    let mut init: Vec<[u32; 2]> = Vec::new();
    let mut k = first;
    let mut read = 0usize;
    while k >= 3 && read < MAX_INIT {
        k = k.saturating_sub(3);
        read = read.saturating_add(1);
        let (Some(l), Some(x), Some(z)) = (word(k), word(k.saturating_add(1)), word(k.saturating_add(2))) else {
            break;
        };
        if (l, x, z) == (0, 0, 0) {
            continue;
        }
        let plausible = l >= base && l <= end && x >= 0x100 && x & 3 == 0 && z < 0x0200_0000;
        if !plausible {
            break;
        }
        init.push([x, z]);
    }
    init.reverse();
    Some(RegionTable {
        at: u32::try_from(first.saturating_mul(4)).unwrap_or(u32::MAX),
        init,
        empty,
    })
}
