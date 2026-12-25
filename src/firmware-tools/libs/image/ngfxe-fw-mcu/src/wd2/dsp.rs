// SPDX-License-Identifier: MPL-2.0

//! The DSP program a WD2 core carries, read from the decrypted core (flash 0 at its first byte): its head, what the MCU
//! copies to the DSP, the DSP's own reset handler walked through the window the DSP reads the flash by, the vectors
//! classified, and every program byte by what claims it.
//!
//! | Fact | Rule | Evidence |
//! |---|---|---|
//! | the head | flash [`HEAD`]: the vector table's byte count (`0x00FE`, as every DCT-4 image's), then 32 records of 8 bytes, each first byte `0x6A`, then the boot block's byte count and the block | \[C:fw: the cellular software's DSP start reads the head there and copies the table and the block, on 4.0421.4, 7.0642.0 and the China core\] |
//! | the length copied | four bytes at a time while the offset is below the count | \[C:fw: 5.53.0 at `0x5289D624`, 3.42.1 at `0x5289CFB8`, 7.0642.0 at `0x528AFC74`. The vectors' 254 gives 256 bytes, the boot block's 36,247 gives 36,248\] |
//! | the DSP's order | each of the image's halfwords a DSP word, most significant byte first | \[C:fw: the head's counts and records read so; TIKU's programs alike\] |
//! | the window | program byte [`WINDOW_PROGRAM`] + flash, data word [`WINDOW_DATA`] + flash / 2 | \[C:fw: the copy table's sources and the handler's table reads\] |
//! | the boot block's place | the reset target's 256-byte page, held by the copy table's record that continues the block where it ends; where the block is its region's all, by the handler's `main` in it and no record over it | \[D: the handler at the block's start; checked: neither refuses. C:fw: on 5.53.0 no record continues it\] |
//!
//! The walk is the DCT-4 reader's (`crate::dsp::boot`) over this place: the block in the DSP's memory from its reset,
//! the window, and a call into a section the handler copied before it followed as the DSP runs it. Every value here is
//! an address, a length, a count or a class; no firmware byte is kept or returned.

use alloc::vec;
use alloc::vec::Vec;

use crate::dsp::boot::{self, Boot, BootError, Limits, Section};
use crate::dsp::{
    Flash, N_VECTORS, Place, Program, Region, VECTOR_BYTES, Vector, VectorClass, classify, vector_record,
};

/// The program's head: flash `0xA000` \[C:fw\].
pub const HEAD: u32 = 0xA000;
/// The program byte address at which the DSP sees flash 0 \[C:fw\].
pub const WINDOW_PROGRAM: u32 = 0x00C0_0000;
/// The data word address of flash 0 (`WINDOW_PROGRAM / 2`) \[C:fw\].
pub const WINDOW_DATA: u32 = 0x0060_0000;
/// The vector table's byte count: 32 records less 2, as DCT-4's \[C:fw\].
pub const TABLE_BYTES: u16 = 0x00FE;
/// Every record's first byte: the stack-mode byte the reset record carries, in all 32 \[C:fw\].
pub const RECORD_FIRST: u8 = 0x6A;
/// The boot block's page: the reset target's, rounded down \[D\].
const PAGE: u32 = 0x100;
/// The vector table's first record: past the table's byte count.
pub const VECTORS_AT: u32 = HEAD + 2;
/// The vector table's bytes.
const VECTORS_BYTES: u32 = VECTOR_BYTES * N_VECTORS as u32;
/// The boot block's byte count: past the vector table.
const COUNT_AT: u32 = VECTORS_AT + VECTORS_BYTES;
/// The boot block's first byte.
const BLOCK_AT: u32 = COUNT_AT + 2;

/// What claims a span of the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Claim {
    /// A byte count of the head.
    Count,
    /// The vector table (the copy table's first record copies it again).
    Vectors,
    /// The boot block the MCU copies.
    BootBlock,
    /// A copy table record's source (its index).
    Section(u8),
    /// The C runtime's initialisation records.
    Cinit,
    /// The copy and fill tables.
    Tables,
    /// A span between two claims that holds zero bytes alone: padding.
    Zeros,
    /// A span between two claims that nothing the walk reaches claims and that holds a byte other than zero.
    Unclaimed,
}

/// The program as the census reads it: its spans in flash order, `(claim, first flash byte, bytes)`.
pub type Census = Vec<(Claim, u32, u32)>;

/// A WD2 core's DSP program.
#[derive(Clone, Debug)]
pub struct Wd2Dsp {
    /// The vector table's byte count.
    pub table_bytes: u16,
    /// The 32 vectors, classified.
    pub vectors: Vec<Vector>,
    /// The boot block: its first flash byte, the bytes copied, the program byte it is linked at.
    pub block: (u32, u32, u32),
    /// What the DSP's reset handler does.
    pub boot: Boot,
    /// One past the program's last byte: the last byte a claim covers.
    pub end: u32,
    /// Every byte of `[HEAD, end)` by what claims it.
    pub census: Census,
}

/// Why no WD2 DSP program was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Wd2DspError {
    /// The core ends before the head's records.
    #[error("the core ends before the DSP program's head")]
    Short,
    /// The vector table's byte count is not 32 records'.
    #[error("the vector table's byte count is {0:#06X}, not 32 records")]
    TableBytes(u16),
    /// A record's first byte is not the reset record's.
    #[error("vector record {0}'s first byte is not 0x6A")]
    Record(u8),
    /// The boot block runs past the core.
    #[error("the boot block of {0} bytes runs past the core")]
    Block(u16),
    /// Neither a copy table record that continues the boot block where it ends nor the handler's `main` in the block,
    /// clear of every record, holds its place.
    #[error("the boot block's place, up to 0x{0:06X}, is not confirmed by the copy table or by `main`")]
    Place(u32),
    /// The reset handler could not be read.
    #[error("the reset handler: {0}")]
    Boot(BootError),
}

/// The DSP's order: each halfword's two bytes exchanged.
fn dsp_order(core: &[u8]) -> Vec<u8> {
    core.chunks_exact(2).flat_map(|p| p.iter().rev().copied()).collect()
}

/// The big-endian word at `at` of `b`.
fn be16(b: &[u8], at: u32) -> Option<u16> {
    let s = b.get(at as usize..)?;
    Some(u16::from_be_bytes([*s.first()?, *s.get(1)?]))
}

/// The MCU reads whole pairs of halfwords, even at the end of an odd block (see the module's table).
/// Widen before rounding so a count of 65,535 still gives 65,536 bytes.
fn block_bytes(b: &[u8]) -> Result<u32, Wd2DspError> {
    let count = be16(b, COUNT_AT).ok_or(Wd2DspError::Short)?;
    let bytes = u32::from(count).next_multiple_of(4);
    if b.len().saturating_sub(BLOCK_AT as usize) < bytes as usize {
        return Err(Wd2DspError::Block(count));
    }
    Ok(bytes)
}

/// Reads the DSP program of the decrypted WD2 core `core`.
///
/// # Errors
///
/// [`Wd2DspError`]: the head is not a DSP program's, the block's place is not confirmed, or the handler's walk stops.
pub fn read(core: &[u8]) -> Result<Wd2Dsp, Wd2DspError> {
    let b = dsp_order(core);
    let table_bytes = be16(&b, HEAD).ok_or(Wd2DspError::Short)?;
    if table_bytes != TABLE_BYTES {
        return Err(Wd2DspError::TableBytes(table_bytes));
    }
    let mut vectors: Vec<Vector> = (0..N_VECTORS as u8)
        .map(|i| {
            let r = VECTORS_AT.wrapping_add(VECTOR_BYTES.wrapping_mul(u32::from(i)));
            let at = b.get(r as usize..).unwrap_or_default();
            let rec = vector_record(core::array::from_fn(|k| at.get(k).copied().unwrap_or(0)));
            Vector {
                index: i,
                at: r,
                first: rec.first,
                target: rec.target,
                class: VectorClass::Unmapped,
            }
        })
        .collect();
    if let Some(v) = vectors.iter().find(|v| v.first != RECORD_FIRST) {
        return Err(Wd2DspError::Record(v.index));
    }
    let len = block_bytes(&b)?;
    let from = BLOCK_AT;
    let reset = vectors.first().map_or(0, |v| v.target);
    let link = reset & !(PAGE - 1);
    let place = Place {
        link: 0,
        program: WINDOW_PROGRAM,
        data: WINDOW_DATA,
        copied: Some((link, from, len)),
        follow_copies: true,
    };
    let region = Region {
        start: HEAD,
        end: b.len() as u32,
        table_bytes,
        vectors_at: VECTORS_AT,
        late_list: None,
    };
    let flash = Flash::placed(&b, region, place);
    let walk = boot::read(&flash, reset, &Limits::DEFAULT).map_err(Wd2DspError::Boot)?;
    let after = link.wrapping_add(len);
    if !confirmed((link, after), &walk.sections, walk.main) {
        return Err(Wd2DspError::Place(after));
    }
    classify(&mut vectors, &Program::new(flash, &walk.sections));
    let (end, census) = census(&b, &place, (from, len), &walk);
    Ok(Wd2Dsp {
        table_bytes,
        vectors,
        block: (from, len, link),
        boot: walk,
        end,
        census,
    })
}

/// Whether the walk holds the boot block's place, program bytes `[link, after)`: a record of the copy table continues
/// the block where it ends, or, where none does, the handler's `main` lies in the block and no record's destination over
/// it.
fn confirmed((link, after): (u32, u32), sections: &[Section], main: Option<u32>) -> bool {
    sections.iter().any(|s| s.dst == after)
        || main.is_some_and(|m| (link..after).contains(&m))
            && !sections
                .iter()
                .any(|s| s.dst < after && s.dst.saturating_add(s.len) > link)
}

/// Every byte of the program by what claims it, from the head to the last byte a claim covers: the head's counts, the
/// vector table, the boot block, each section's source, the C runtime's records, the copy and fill tables as the walk
/// reads them; between them, a span of zero bytes alone is padding, any other unclaimed.
fn census(b: &[u8], place: &Place, block: (u32, u32), walk: &Boot) -> (u32, Census) {
    let mut claims: Vec<(Claim, u32, u32)> = vec![
        (Claim::Count, HEAD, 2),
        (Claim::Vectors, VECTORS_AT, VECTORS_BYTES),
        (Claim::Count, COUNT_AT, 2),
        (Claim::BootBlock, block.0, block.1),
    ];
    for (k, s) in walk.sections.iter().enumerate() {
        let src = place.flash_of_program(s.src);
        // a section inside the vector table (its copy) adds no claim
        if src >= VECTORS_AT && src.checked_add(s.len).is_some_and(|e| e <= COUNT_AT) {
            continue;
        }
        claims.push((Claim::Section(k as u8), src, s.len));
    }
    if let Some(c) = &walk.cinit
        && let (Some(first), Some(last)) = (place.flash_of_word(c.table), c.records.last())
        && let Some(end) = place.flash_of_word(last.src.wrapping_add(last.words))
    {
        claims.push((Claim::Cinit, first, end.saturating_sub(first)));
    }
    // the tables: from the copy table to the last fill table's end
    let mut tables: Vec<(u32, u32)> = Vec::new();
    if let Some(ct) = place.flash_of_word(walk.copy_table) {
        // three 32-bit words a record
        tables.push((ct, ct.saturating_add((walk.sections.len() as u32).saturating_mul(12))));
    }
    for f in &walk.fills {
        let n = (f.ranges.len() as u32).saturating_mul(4);
        for t in [f.tables.0, f.tables.1] {
            if let Some(at) = place.flash_of_word(t) {
                tables.push((at, at.saturating_add(n)));
            }
        }
    }
    if let (Some(lo), Some(hi)) = (tables.iter().map(|t| t.0).min(), tables.iter().map(|t| t.1).max()) {
        claims.push((Claim::Tables, lo, hi.saturating_sub(lo)));
    }
    claims.sort_by_key(|c| c.1);
    let end = claims.iter().map(|c| c.1.saturating_add(c.2)).max().unwrap_or(HEAD);
    let mut out: Census = Vec::new();
    let mut at = HEAD;
    for &(c, start, len) in &claims {
        if start > at {
            gaps(b, at, start, &mut out);
        }
        let from = start.max(at);
        let to = start.saturating_add(len);
        if to > from {
            out.push((c, from, to.saturating_sub(from)));
            at = to;
        }
    }
    if end > at {
        gaps(b, at, end, &mut out);
    }
    (end, out)
}

/// The span `[from, to)` between two claims: padding if it holds zero bytes alone, else unclaimed.
fn gaps(b: &[u8], from: u32, to: u32, out: &mut Census) {
    let zeros = b
        .get(from as usize..to as usize)
        .is_some_and(|s| s.iter().all(|&x| x == 0));
    out.push((
        if zeros { Claim::Zeros } else { Claim::Unclaimed },
        from,
        to.saturating_sub(from),
    ));
}

/// The census's bytes by claim kind: (counts, vectors, boot block, sections, cinit, tables, zeros, unclaimed).
#[must_use]
pub fn totals(c: &Census) -> [u64; 8] {
    let mut t = [0u64; 8];
    for &(k, _, n) in c {
        let i = match k {
            Claim::Count => 0,
            Claim::Vectors => 1,
            Claim::BootBlock => 2,
            Claim::Section(_) => 3,
            Claim::Cinit => 4,
            Claim::Tables => 5,
            Claim::Zeros => 6,
            Claim::Unclaimed => 7,
        };
        if let Some(x) = t.get_mut(i) {
            *x = x.saturating_add(u64::from(n));
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The transfer includes the last whole word. Both the source bounds and the next section use that length.
    #[test]
    fn the_boot_block_ends_on_a_word_boundary() {
        for (count, bytes) in [
            (19_208u16, 19_208),
            (19_212, 19_212),
            (36_245, 36_248),
            (36_246, 36_248),
            (36_247, 36_248),
            (u16::MAX, 65_536),
        ] {
            let mut b = vec![0; BLOCK_AT as usize + bytes as usize];
            b[COUNT_AT as usize..BLOCK_AT as usize].copy_from_slice(&count.to_be_bytes());
            assert_eq!(block_bytes(&b), Ok(bytes));
            b.pop();
            assert_eq!(block_bytes(&b), Err(Wd2DspError::Block(count)));
        }
    }

    #[test]
    fn two_missing_bytes_of_the_last_word_refuse_the_core() {
        let mut b = vec![0; BLOCK_AT as usize + 6];
        b[HEAD as usize..VECTORS_AT as usize].copy_from_slice(&TABLE_BYTES.to_be_bytes());
        for r in b[VECTORS_AT as usize..COUNT_AT as usize].chunks_exact_mut(VECTOR_BYTES as usize) {
            r[0] = RECORD_FIRST;
        }
        b[COUNT_AT as usize..BLOCK_AT as usize].copy_from_slice(&6u16.to_be_bytes());
        assert_eq!(read(&dsp_order(&b)).err(), Some(Wd2DspError::Block(6)));
    }

    /// A block's place is held by the record that continues it, or by `main` in a block no record lies over; by neither
    /// alone where `main` lies elsewhere, is not known, or a record covers a byte of the block.
    #[test]
    fn the_boot_block_s_place_is_held_by_its_next_record_or_by_main() {
        let block = (0x82_0100, 0x82_4C08);
        let at = |dst, len| Section {
            src: 0,
            dst,
            len,
            padded: false,
            pad: None,
        };
        let main = Some(0x82_028C);
        assert!(confirmed(block, &[at(0x80_0100, 254), at(0x82_4C08, 8)], None));
        let apart = [at(0x82_0000, 0x100), at(0x82_4C0A, 8)];
        assert!(confirmed(block, &apart, main));
        for other in [None, Some(0x82_00FF), Some(0x82_4C08)] {
            assert!(!confirmed(block, &apart, other), "{other:x?}");
        }
        for over in [at(0x82_0000, 0x101), at(0x82_4C07, 8), at(0x82_0200, 2)] {
            assert!(!confirmed(block, &[over], main), "{over:x?}");
        }
    }

    /// The DSP's order exchanges each halfword's bytes; an odd last byte is dropped.
    #[test]
    fn the_dsp_s_order_exchanges_each_halfword() {
        assert_eq!(dsp_order(&[1, 2, 3, 4, 5]), [2, 1, 4, 3]);
    }

    /// A gap of zero bytes alone is padding; one with any other byte is unclaimed, whole.
    #[test]
    fn a_gap_is_padding_or_unclaimed_whole() {
        let mut b = vec![1u8; 64];
        b[8..30].fill(0);
        let mut out = Census::new();
        gaps(&b, 8, 30, &mut out);
        gaps(&b, 4, 50, &mut out);
        assert_eq!(out, [(Claim::Zeros, 8, 22), (Claim::Unclaimed, 4, 46)]);
    }

    /// A core whose head is no DSP program's is refused in words: a short core, a count of another table.
    #[test]
    fn a_core_without_the_head_is_refused() {
        assert_eq!(read(&[0u8; 16]).err(), Some(Wd2DspError::Short));
        let mut core = vec![0u8; 0xB000];
        core[HEAD as usize] = 0x00;
        core[HEAD as usize + 1] = 0x01;
        assert_eq!(read(&core).err(), Some(Wd2DspError::TableBytes(0x0100)));
    }
}
