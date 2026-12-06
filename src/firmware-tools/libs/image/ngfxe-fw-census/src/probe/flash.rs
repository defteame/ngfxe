// SPDX-License-Identifier: MPL-2.0

//! The flash parts an image's driver tables list.
//!
//! A flash driver identifies the fitted NOR part by its JEDEC ids and looks them up in a table of the parts the build
//! supports; every family's images carry such tables, in the boot code and in the flash driver, with rows of a
//! constant size that begin with the manufacturer id and the device id as two halfwords \[C:fw: read on UPP2M, UPP8M,
//! TIKU and UPP_WD2 images; the row size differs by table (16, 20, 24, 28, 52 bytes seen)\]. The union of their
//! rows is the set of NOR dies the build can run from.
//!
//! The rule: a strict row starts with a manufacturer id of [`MAKERS`] and a device id whose high byte is one
//! the era's NOR families use (`0x22`, `0x27`, `0x88`, `0x89`) and whose low byte is not zero. A table is three
//! strict rows at one stride of 12 to 64 bytes, extended forward while rows keep a manufacturer byte (1 to 255) and a
//! device id that is neither zero nor all ones; it is taken when it has at least [`MIN_ROWS`] rows and two distinct
//! strict parts, and (because the ids `0x0001`, `0x0004` and `0x0020` are also small integers and a space) parts of
//! a maker other than those three, or of two makers. Pairs repeating every four or eight bytes are a list, not a
//! table, and are passed over. Only strict rows give ids.
//!
//! The PLL pair: TIKU's 20-byte rows carry, at their ninth halfword, the DSP PLL's multiplier (low byte) and
//! divider (high byte) the build programs for that part \[C:fw: the 6230's table and its PLL code\];
//! it is recorded when every strict row of a 20-byte table agrees and the values are in the driver's bounds
//! (multiplier under 32, divider under 4).
//!
//! A TIKU image is read by its start-up's table ([`tiku`]): the table the start-up looks the fitted NOR's ids up in,
//! row by row to its end row (`ngfxe_fw_mcu::tiku::flash`), which decides which NOR the build runs from \[C:fw: 05.50's
//! at `0x75247C`, ten rows and an end row; the start-up reads the NOR's ids in its identity mode, entered by the AMD
//! unlock at words `0x555` and `0x2AA`, at words 0, 1 and 3\]. The scan above finds other tables in a TIKU image, which
//! are not the start-up's (on 05.50 seven pairs, three of maker `0x1F`), so it reads only an image whose start-up table
//! is not found.

use core::ops::Range;

use super::Words;
use crate::push_unique;
use crate::record::FlashIds;

/// The flash parts of the TIKU image `image`: its start-up's table (one table, its parts, and its DSP PLL pair where
/// every row agrees); `None` where the table is not found.
#[must_use]
pub fn tiku(image: &[u8]) -> Option<FlashIds> {
    let t = ngfxe_fw_mcu::tiku::flash::parts(image)?;
    let mut ids: Vec<[u16; 2]> = t.parts.iter().map(|p| [p.maker, p.device]).collect();
    ids.sort_unstable();
    ids.dedup();
    let first = t.parts.first()?.dsp_pll;
    let pll = t.parts.iter().all(|p| p.dsp_pll == first).then_some(first);
    Some(FlashIds { tables: 1, ids, pll })
}

/// JEDEC manufacturer ids (one byte, no continuation) of NOR flash makers of the era: AMD/Spansion, Fujitsu, Atmel,
/// ST, Micron, Sanyo, Intel, Toshiba, Hynix, Sharp, SST, Macronix, Samsung \[C:doc, JEDEC JEP106\].
pub const MAKERS: &[u16] = &[
    0x01, 0x04, 0x1F, 0x20, 0x2C, 0x62, 0x89, 0x98, 0xAD, 0xB0, 0xBF, 0xC2, 0xEC,
];
/// The rows a table needs.
pub const MIN_ROWS: usize = 4;
/// The most rows read of one table.
const MAX_ROWS: usize = 96;

fn strict(w: &Words<'_>, at: usize) -> Option<[u16; 2]> {
    let (m, d) = (w.u16(at)?, w.u16(at.checked_add(2)?)?);
    (MAKERS.contains(&m) && matches!(d >> 8, 0x22 | 0x27 | 0x88 | 0x89) && d & 0xFF != 0).then_some([m, d])
}

fn loose(w: &Words<'_>, at: usize) -> bool {
    matches!(
        (w.u16(at), at.checked_add(2).and_then(|a| w.u16(a))),
        (Some(m), Some(d)) if (1..=0xFF).contains(&m) && d != 0 && d != 0xFFFF
    )
}

/// One accepted table: its strict parts, its end, and its PLL pair.
struct Table {
    ids: Vec<[u16; 2]>,
    end: usize,
    pll: Option<[u8; 2]>,
}

fn table_at(w: &Words<'_>, at: usize, limit: usize) -> Option<Table> {
    for stride in (12..=64usize).step_by(2) {
        let (a1, a2) = (at.checked_add(stride)?, at.checked_add(stride.checked_mul(2)?)?);
        if a2 >= limit || strict(w, a1).is_none() || strict(w, a2).is_none() {
            continue;
        }
        let mut rows = 0usize;
        let mut ids: Vec<[u16; 2]> = Vec::new();
        let mut plls: Vec<u16> = Vec::new();
        let mut o = at;
        while rows < MAX_ROWS && o < limit && loose(w, o) {
            if let Some(id) = strict(w, o) {
                push_unique(&mut ids, id);
                if let Some(p) = o.checked_add(16).and_then(|a| w.u16(a)) {
                    plls.push(p);
                }
            }
            rows = rows.saturating_add(1);
            o = o.saturating_add(stride);
        }
        let makers: Vec<u16> = {
            let mut m: Vec<u16> = ids.iter().map(|i| i[0]).collect();
            m.sort_unstable();
            m.dedup();
            m
        };
        let small_only = makers.iter().all(|m| matches!(m, 0x01 | 0x04 | 0x20));
        if rows < MIN_ROWS || ids.len() < 2 || (small_only && makers.len() < 2) {
            continue;
        }
        let pll = (stride == 20)
            .then(|| plls.first().copied())
            .flatten()
            .filter(|p| plls.iter().all(|q| q == p))
            .map(|p| [(p & 0xFF) as u8, (p >> 8) as u8])
            .filter(|[mult, div]| (1..32).contains(mult) && (1..4).contains(div));
        return Some(Table { ids, end: o, pll });
    }
    None
}

/// The flash parts the tables in the code `ranges` of `w` list; `None` when no table is found.
#[must_use]
pub fn find(w: &Words<'_>, ranges: &[Range<usize>]) -> Option<FlashIds> {
    let mut out = FlashIds::default();
    for r in ranges {
        let mut at = r.start.saturating_add(1) & !1;
        while at.saturating_add(4) <= r.end {
            if strict(w, at).is_none() {
                at = at.saturating_add(2);
                continue;
            }
            // pairs every four or eight bytes: a list of pairs, not a table of parts
            let listed = [4usize, 8].into_iter().find(|s| {
                strict(w, at.saturating_add(*s)).is_some()
                    && strict(w, at.saturating_add(s.saturating_mul(2))).is_some()
            });
            if let Some(step) = listed {
                while strict(w, at).is_some() {
                    at = at.saturating_add(step);
                }
                continue;
            }
            match table_at(w, at, r.end) {
                Some(t) => {
                    out.tables = out.tables.saturating_add(1);
                    for id in t.ids {
                        push_unique(&mut out.ids, id);
                    }
                    out.pll = out.pll.or(t.pll);
                    at = t.end.max(at.saturating_add(2));
                }
                None => at = at.saturating_add(2),
            }
        }
    }
    out.ids.sort_unstable();
    (out.tables > 0).then_some(out)
}

#[cfg(test)]
mod tests {
    use ngfxe_bytes::endian::{Order, Words};

    use super::find;

    /// Rows of `stride` bytes at `at`: `(maker, device)` first, the rest `fill`, the ninth halfword `pll`.
    fn put(b: &mut [u8], be: bool, at: usize, stride: usize, rows: &[(u16, u16)], pll: u16) {
        for (k, (m, d)) in rows.iter().enumerate() {
            let o = at + k * stride;
            let h = |v: u16| if be { v.to_be_bytes() } else { v.to_le_bytes() };
            b[o..o + 2].copy_from_slice(&h(*m));
            b[o + 2..o + 4].copy_from_slice(&h(*d));
            for x in (4..stride).step_by(2) {
                b[o + x..o + x + 2].copy_from_slice(&h(if x == 16 { pll } else { 0x0006 }));
            }
        }
    }

    #[test]
    fn a_table_of_parts_is_read_at_its_stride_with_its_pll_pair() {
        let mut b = vec![0u8; 0x800];
        put(
            &mut b,
            false,
            0x10C,
            20,
            &[
                (0x0001, 0x007E),
                (0x0089, 0x8876),
                (0x00EC, 0x22F0),
                (0x00EC, 0x22F0),
                (0x00EC, 0x22F8),
            ],
            0x0213,
        );
        let f = find(&Words::new(&b, Order::Little), &[0..b.len()]).unwrap();
        assert_eq!(f.tables, 1);
        assert_eq!(f.ids, vec![[0x0089, 0x8876], [0x00EC, 0x22F0], [0x00EC, 0x22F8]]);
        assert_eq!(f.pll, Some([0x13, 0x02]));
    }

    /// TIKU's start-up table, 20-byte rows to its end row: its parts sorted, its DSP PLL pair where the rows agree.
    #[test]
    fn a_tiku_image_is_read_by_its_start_up_s_table() {
        let row = |b: &mut [u8], at: usize, maker: u16, device: u16, pll: [u8; 2]| {
            b[at..at + 2].copy_from_slice(&maker.to_le_bytes());
            b[at + 2..at + 4].copy_from_slice(&device.to_le_bytes());
            b[at + 4..at + 6].copy_from_slice(&0x001Du16.to_le_bytes());
            b[at + 6..at + 8].copy_from_slice(&6u16.to_le_bytes());
            b[at + 8..at + 12].copy_from_slice(&0x0300u32.to_le_bytes());
            b[at + 12..at + 16].copy_from_slice(&0x0000_1234u32.to_le_bytes());
            b[at + 16..at + 18].copy_from_slice(&pll);
            b[at + 18] = 0x21;
        };
        let mut b = vec![0u8; 0x400];
        row(&mut b, 0x100, 0x00EC, 0x22F8, [19, 2]);
        row(&mut b, 0x114, 0x0089, 0x8876, [19, 2]);
        row(&mut b, 0x128, 0x00EC, 0x22F0, [19, 2]);
        b[0x144..0x148].copy_from_slice(&0x0300u32.to_le_bytes());
        let f = super::tiku(&b).unwrap();
        assert_eq!(f.tables, 1);
        assert_eq!(f.ids, vec![[0x0089, 0x8876], [0x00EC, 0x22F0], [0x00EC, 0x22F8]]);
        assert_eq!(f.pll, Some([19, 2]));
        row(&mut b, 0x128, 0x00EC, 0x22F0, [20, 2]);
        assert_eq!(super::tiku(&b).unwrap().pll, None);
        assert!(super::tiku(&[0u8; 0x400]).is_none());
    }

    #[test]
    fn two_tables_of_other_strides_give_the_union_and_no_pll() {
        let mut b = vec![0u8; 0x1000];
        put(
            &mut b,
            true,
            0x200,
            24,
            &[(0x0020, 0x88C0), (0x0089, 0x8874), (0x00EC, 0x22F2), (0x0001, 0x227E)],
            0x0213,
        );
        put(
            &mut b,
            true,
            0x800,
            16,
            &[(0x00EC, 0x22F0), (0x00EC, 0x22F8), (0x00EC, 0x22FA), (0x0020, 0x88C0)],
            0,
        );
        let f = find(&Words::new(&b, Order::Big), &[0..b.len()]).unwrap();
        assert_eq!(f.tables, 2);
        assert_eq!(f.ids.len(), 7, "the part both tables list counts once");
        assert_eq!(f.pll, None);
    }

    #[test]
    fn lists_of_pairs_small_integer_tables_and_short_tables_are_passed_over() {
        // pairs every four bytes
        let mut b = vec![0u8; 0x400];
        for k in 0..10usize {
            b[0x100 + 4 * k..0x102 + 4 * k].copy_from_slice(&0x0001u16.to_le_bytes());
            b[0x102 + 4 * k..0x104 + 4 * k].copy_from_slice(&(0x2288u16 + k as u16).to_le_bytes());
        }
        assert!(find(&Words::new(&b, Order::Little), &[0..b.len()]).is_none());
        // one small-integer maker only (and a space is a maker's id too)
        for maker in [0x0004u16, 0x0020] {
            let mut b = vec![0u8; 0x400];
            put(
                &mut b,
                false,
                0x100,
                16,
                &[(maker, 0x2204), (maker, 0x220C), (maker, 0x2210), (maker, 0x221C)],
                0,
            );
            assert!(find(&Words::new(&b, Order::Little), &[0..b.len()]).is_none());
        }
        // pairs every eight bytes
        let mut b = vec![0u8; 0x400];
        put(
            &mut b,
            false,
            0x100,
            8,
            &[
                (0x0020, 0x8832),
                (0x00EC, 0x8880),
                (0x0089, 0x8881),
                (0x0020, 0x8882),
                (0x0020, 0x8883),
            ],
            0,
        );
        assert!(find(&Words::new(&b, Order::Little), &[0..b.len()]).is_none());
        // three rows
        let mut b = vec![0u8; 0x400];
        put(
            &mut b,
            false,
            0x100,
            16,
            &[(0x00EC, 0x22F0), (0x0089, 0x8876), (0x0020, 0x88C0)],
            0,
        );
        assert!(find(&Words::new(&b, Order::Little), &[0..b.len()]).is_none());
    }
}
