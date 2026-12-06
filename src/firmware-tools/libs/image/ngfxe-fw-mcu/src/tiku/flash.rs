// SPDX-License-Identifier: MPL-2.0

//! The flash-part table of a decrypted TIKU image: the NOR parts the start-up accepts, each with the settings it
//! programs for it.
//!
//! What the start-up does with it \[C:fw: the 6230's 03.14, 04.44 and 05.50; `main()`'s flash identification and the
//! DSPs' start service\]. The NOR's manufacturer, device and extended ids, read in its identity mode, are looked up row
//! by row until a row of manufacturer zero; a row's extended id of `0xFFFF` takes any. On a match the start-up copies
//! the 32 bytes the row points to (the part's command words), hands the memory controller the row's flash word, writes
//! the row's STI byte (its low six bits) to `0x0C305400`, and later programs the DSP PLL with the row's pair; the line
//! up to 04.44 also programs the MCU PLL (`0x0C305100`) with a second pair. No match is a trap and a reset.
//!
//! Two row forms: 24 bytes on the line up to 04.44 (the ids, a halfword, the pointer, the flash word, the MCU PLL's
//! pair, the DSP PLL's pair, the STI byte, three bytes of padding) and 20 bytes on 05.50, without the MCU PLL's pair. A
//! pair is the multiplier, then the divider.
//!
//! Found as the rows before a row of manufacturer and device zero, at least [`MIN_PARTS`] of them, each of a
//! manufacturer under 256 (JEDEC's one-byte ids), a device id neither zero nor all ones, a pointer into the image, a
//! non-zero flash word, and PLL pairs of a multiplier under 32 and a divider of 1 to 4, at the stride whose rows hold;
//! the end row has a pointer into the image too. On the builds read the table follows the pad table's zero row, where
//! the start-up's own address arithmetic puts it.

use alloc::vec::Vec;

use super::Le;

/// The fewest rows a table needs.
pub const MIN_PARTS: usize = 2;

/// A NOR part the start-up accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Part {
    /// The JEDEC manufacturer id.
    pub maker: u16,
    /// The device id.
    pub device: u16,
    /// The extended id (`0xFFFF`: any).
    pub ext: u16,
    /// The halfword after the ids (`6` in every row read; neither routine reads it).
    pub aux: u16,
    /// The image offset of the 32 bytes of command words the start-up copies.
    pub commands: u32,
    /// The word the memory controller is handed.
    pub flash_word: u32,
    /// The MCU PLL's multiplier and divider (the 24-byte rows only).
    pub mcu_pll: Option<[u8; 2]>,
    /// The DSP PLL's multiplier and divider.
    pub dsp_pll: [u8; 2],
    /// The byte whose low six bits go to STI's first register.
    pub sti: u8,
}

/// The flash-part table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartTable {
    /// The image offset of its first row.
    pub at: u32,
    /// Its row size: 20 or 24 bytes.
    pub stride: u8,
    /// Its rows, in order (the end row not among them).
    pub parts: Vec<Part>,
}

fn pll(le: &Le<'_>, at: usize) -> Option<[u8; 2]> {
    let (m, d) = (le.u8(at)?, le.u8(at.checked_add(1)?)?);
    (m > 0 && m < 32 && (1..=4).contains(&d)).then_some([m, d])
}

/// The row at `at` of `stride` bytes, when it has the shape.
fn row(le: &Le<'_>, at: usize, stride: usize) -> Option<Part> {
    let u16_at = |k: usize| le.u16(at.checked_add(k)?);
    let u32_at = |k: usize| le.u32(at.checked_add(k)?);
    let (maker, device, ext, aux) = (u16_at(0)?, u16_at(2)?, u16_at(4)?, u16_at(6)?);
    let (commands, flash_word) = (u32_at(8)?, u32_at(12)?);
    let inside = |p: u32| p & 3 == 0 && (p as usize) < le.len();
    if !(1..=0xFF).contains(&maker) || device == 0 || device == 0xFFFF || !inside(commands) || flash_word == 0 {
        return None;
    }
    let (mcu_pll, dsp_at, sti_at) = match stride {
        24 => (Some(pll(le, at.checked_add(16)?)?), 18usize, 20usize),
        _ => (None, 16usize, 18usize),
    };
    Some(Part {
        maker,
        device,
        ext,
        aux,
        commands,
        flash_word,
        mcu_pll,
        dsp_pll: pll(le, at.checked_add(dsp_at)?)?,
        sti: le.u8(at.checked_add(sti_at)?)?,
    })
}

/// Whether the row at `at` ends a table: a manufacturer and device of zero, a pointer into the image.
fn end_row(le: &Le<'_>, at: usize) -> bool {
    le.u32(at) == Some(0)
        && le
            .u32(at.saturating_add(8))
            .is_some_and(|p| p & 3 == 0 && (p as usize) < le.len())
}

/// The flash-part table.
#[must_use]
pub fn parts(image: &[u8]) -> Option<PartTable> {
    let le = Le(image);
    let mut best: Option<PartTable> = None;
    for stride in [20usize, 24] {
        let mut at = 0usize;
        while at.saturating_add(stride) <= le.len() {
            if row(&le, at, stride).is_none() {
                at = at.saturating_add(4);
                continue;
            }
            let start = at;
            let mut rows = Vec::new();
            while let Some(p) = row(&le, at, stride) {
                rows.push(p);
                at = at.saturating_add(stride);
            }
            if rows.len() >= MIN_PARTS && end_row(&le, at) && best.as_ref().is_none_or(|b| rows.len() > b.parts.len()) {
                best = Some(PartTable {
                    at: u32::try_from(start).ok()?,
                    stride: u8::try_from(stride).ok()?,
                    parts: rows,
                });
            }
            at = start.saturating_add(4);
        }
    }
    best
}
