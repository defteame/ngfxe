// SPDX-License-Identifier: MPL-2.0

//! The linker's region table: the execution regions an image was linked with (`ngfxe_fw_mcu::regions`' reader, its
//! table recorded as the census's [`RegionTable`]).
//!
//! The table's long run of zero-length rows lists the RAM areas an image zeroes, the flash windows it reserves and
//! the bases of the SoC's register blocks: the image's own hardware block address table. The rule that finds it, and
//! what of the run is hardware ([`device_rows`]) or a DCT-4 build's RAM marks ([`ram_marks`]), are that module's
//! \[C:fw\]. WD2's cellular software carries no such run; its map is the boot code's ([`super::bootmap`]).

use ngfxe_bytes::endian::Words;
use ngfxe_fw_mcu::regions;

use crate::record::RegionTable;

/// The hardware rows of a table's empty regions (`ngfxe_fw_mcu::regions::device_rows`): those at or above `floor`,
/// the start of the platform's device space, in the table's order.
#[must_use]
pub fn device_rows(t: &RegionTable, floor: u32) -> Vec<u32> {
    regions::device_rows(&t.empty, floor)
}

/// The RAM marks of a DCT-4 table (`ngfxe_fw_mcu::regions::ram_marks`).
#[must_use]
pub fn ram_marks(t: &RegionTable) -> Vec<u32> {
    regions::ram_marks(&t.empty)
}

/// The region table of the image `w` linked at `base`, when it carries one.
#[must_use]
pub fn find(w: &Words<'_>, base: u32) -> Option<RegionTable> {
    regions::find(w, base).map(|t| RegionTable {
        at: t.at,
        init: t.init,
        empty: t.empty,
    })
}

#[cfg(test)]
mod tests {
    use ngfxe_bytes::endian::{Order, Words};

    use super::{device_rows, find, ram_marks};
    use crate::record::RegionTable;

    #[test]
    fn the_census_records_the_readers_table() {
        let hw: Vec<u32> = (0..14u32).map(|k| 0x0600_0000 + k * 0x1000).collect();
        let mut b = vec![0x5Au8; 0x400];
        for (k, x) in hw.iter().enumerate() {
            let o = 0x100 + 12 * k;
            b[o..o + 4].copy_from_slice(&0x0100_1F00u32.to_be_bytes());
            b[o + 4..o + 8].copy_from_slice(&x.to_be_bytes());
            b[o + 8..o + 12].fill(0);
        }
        let t = find(&Words::new(&b, Order::Big), 0x0100_0000).unwrap();
        assert_eq!((t.at, t.empty.as_slice()), (0x100, hw.as_slice()));
        assert_eq!(device_rows(&t, 0x0400_0000), hw);
        let marks = RegionTable {
            at: 0,
            init: Vec::new(),
            empty: vec![0x000B_FFFC, 0x0320_0000, 0x0303_4B58],
        };
        assert_eq!(ram_marks(&marks), [0x000C_0000, 0x0320_0000]);
    }
}
