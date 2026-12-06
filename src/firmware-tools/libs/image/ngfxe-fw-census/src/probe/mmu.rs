// SPDX-License-Identifier: MPL-2.0

//! TIKU's MMU section table: the megabytes the image maps one to one, and how (`ngfxe_fw_mcu::tiku::mmu`'s reader, its
//! rows recorded as the census's [`MmuRow`]s). The rule that finds the table is that module's \[C:fw\].

use ngfxe_fw_mcu::tiku::mmu;

use crate::record::MmuRow;

/// The MMU section table of the TIKU image `img`; empty when it carries none.
#[must_use]
pub fn find(img: &[u8]) -> Vec<MmuRow> {
    mmu::find(img)
        .into_iter()
        .map(|s| MmuRow {
            start_mb: s.start_mb,
            end_mb: s.end_mb,
            desc: s.desc,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::find;
    use crate::record::MmuRow;

    #[test]
    fn the_census_records_the_readers_rows() {
        let rows: [(u16, u16, u16); 6] = [
            (0x000, 0x00B, 0x000E),
            (0x00B, 0x010, 0x0C02),
            (0x020, 0x028, 0x0C02),
            (0x080, 0x081, 0x0C02),
            (0x0A0, 0x0A8, 0x0C0E),
            (0x0C2, 0x100, 0x0C02),
        ];
        let mut b = vec![0x77u8; 0x200];
        for (k, v) in rows
            .iter()
            .flat_map(|&(s, e, d)| [s, e, d])
            .chain([0, 0, 0])
            .enumerate()
        {
            b[0x40 + 2 * k..0x42 + 2 * k].copy_from_slice(&v.to_le_bytes());
        }
        let want: Vec<MmuRow> = rows
            .iter()
            .map(|&(start_mb, end_mb, desc)| MmuRow { start_mb, end_mb, desc })
            .collect();
        assert_eq!(find(&b), want);
        assert!(find(&[0x77; 0x40]).is_empty());
    }
}
